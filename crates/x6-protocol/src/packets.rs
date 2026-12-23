//! Feature-report builders and decoders. Layouts and checksums follow the
//! original encoder functions byte for byte (addresses refer to the shipped
//! `main.exe`, see technical.md):
//!
//! | id   | logical len | wire len | content | original |
//! |------|-----|----|-----------|----------|
//! | 0x04 | 56  | 52 | DPI + sensor flags | 0x4143a0 |
//! | 0x05 | 15  | 13 | lighting, sleep, debounce | 0x414060 |
//! | 0x06 | 9   | 9  | polling rate | 0x414060 |
//! | 0x08 | 59  | 59 | button map | 0x4149b0 |
//! | 0x09 | 131 | 3 x 64 | macro | 0x414700 / 0x413940 |
//! | 0x0c | 10  | 6  | onboard profile select (current / count) | 0x414060 |
//!
//! Byte 0 is the report id, byte 1 the logical length, byte 2 the onboard
//! profile number (always 1 in the official app; for macros: button number).
//! Checksums are a big-endian 16-bit sum of the bytes starting at offset 3.

use serde::Serialize;

use crate::actions::ButtonAction;
use crate::model::{paw3311_decode_stage, paw3311_encode_stage, DpiEncoding, MouseModel, ProtocolFamily};
use crate::profile::{Macro, MacroEvent, PollingRate, Profile, Rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "slot", rename_all = "snake_case")]
pub enum Section {
    /// 0x0C: select onboard profile 1 of 1. Sent first on a full sync.
    ProfileSelect,
    Dpi,
    Lighting,
    Polling,
    KeyMap,
    /// Macro for button slot (0-based).
    Macro(u8),
    DockClock,
    DockImageHeader,
    DockImageChunk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub section: Section,
    pub bytes: Vec<u8>,
}

impl Packet {
    pub fn report_id(&self) -> u8 {
        self.bytes[0]
    }
}

pub const WRITABLE_REPORTS: [u8; 7] = [0x04, 0x05, 0x06, 0x08, 0x09, 0x0C, READ_REQUEST_ID];
pub const ROYUAN_WRITABLE_COMMANDS: [u8; 6] = [0x04, 0x25, 0x28, 0x53, 0x54, 0xA5];
pub const COMPX_WRITABLE_COMMANDS: [u8; 3] = [0x01, 0x04, 0x05];

pub fn check_writable(bytes: &[u8]) -> Result<(), u8> {
    match bytes {
        [0x00, command, ..] if bytes.len() == 65 => {
            if ROYUAN_WRITABLE_COMMANDS.contains(command) {
                Ok(())
            } else {
                Err(*command)
            }
        }
        [0x05, command, ..] if bytes.len() == 64 => {
            if COMPX_WRITABLE_COMMANDS.contains(command) {
                Ok(())
            } else {
                Err(*command)
            }
        }
        [id, ..] if WRITABLE_REPORTS.contains(id) => Ok(()),
        [] => Err(0),
        [id, ..] => Err(*id),
    }
}
pub const READ_REQUEST_ID: u8 = 0xA0;

pub const fn descriptor_len(report_id: u8) -> Option<usize> {
    Some(match report_id {
        0x00 => 65,
        0x04 => 52,
        0x05 => 13,
        0x06 => 9,
        0x07 => 8,
        0x08 => 59,
        0x09 => 64,
        0x0A => 8,
        0x0B => 8,
        0x0C => 6,
        0xA0 => 8,
        _ => return None,
    })
}

pub const fn read_len(report_id: u8) -> usize {
    if report_id == 0x09 {
        131
    } else {
        match descriptor_len(report_id) {
            Some(n) => n,
            None => 64,
        }
    }
}

pub fn wire_bytes(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return Vec::new();
    }
    if bytes[0] == 0x00 && bytes.len() == 65 {
        return bytes.to_vec();
    }
    if bytes[0] == 0x05 && bytes.len() == 64 {
        return bytes.to_vec();
    }
    let mut v = bytes.to_vec();
    if let Some(n) = descriptor_len(bytes[0]) {
        v.resize(n, 0);
    }
    v
}

fn sum16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |acc, &b| acc.wrapping_add(b as u16))
}

fn put_checksum(buf: &mut [u8], range: std::ops::Range<usize>, at: usize) {
    let s = sum16(&buf[range]);
    buf[at] = (s >> 8) as u8;
    buf[at + 1] = s as u8;
}

fn checksum_ok(buf: &[u8], range: std::ops::Range<usize>, at: usize) -> bool {
    buf.len() > at + 1 && sum16(&buf[range]) == ((buf[at] as u16) << 8 | buf[at + 1] as u16)
}

// ------------------------------------------------------------------ encoders

/// 0x0C. `0c 0a 01 fe 01 fe`: current profile 1 (and its complement),
/// profile count 1 (and its complement). Do NOT send other values unless you
/// know what you are doing: switching to 2 profiles and back resets profile 1.
pub fn profile_select() -> Packet {
    let mut b = vec![0u8; 10];
    b[..6].copy_from_slice(&[0x0C, 0x0A, 0x01, 0xFE, 0x01, 0xFE]);
    Packet { section: Section::ProfileSelect, bytes: b }
}

pub fn dpi(p: &Profile) -> Packet {
    dpi_for(p, MouseModel::X6)
}

pub fn dpi_for(p: &Profile, model: MouseModel) -> Packet {
    let mut b = vec![0u8; 0x38];
    b[0] = 0x04;
    b[1] = 0x38;
    b[2] = 0x01;
    let s = &p.sensor;
    let enabled_mask = p
        .dpi
        .stages
        .iter()
        .enumerate()
        .fold(0u8, |m, (i, st)| if st.enabled { m | (1 << i) } else { m });
    b[5] = enabled_mask;

    match model.dpi_encoding() {
        DpiEncoding::Linear26k => {
            b[3] = (s.lift_off & 0x0F) << 4 | s.angle_snap as u8;
            b[4] = s.ripple_control as u8;
            b[6] = s.angle_snap as u8;
            b[7] = s.motion_sync as u8;
            for (i, st) in p.dpi.stages.iter().enumerate() {
                let w = (st.dpi.min(26_000) / crate::profile::DPI_STEP).saturating_sub(1);
                b[8 + i] = w as u8;
                b[16 + i] = (w >> 8) as u8;
            }
            b[49] = 0x01;
        }
        DpiEncoding::Split40k => {
            b[3] = (s.lift_off & 0x0F) << 4 | s.ripple_control as u8;
            b[4] = (s.angle_snap as u8) << 4 | s.motion_sync as u8;
            let mut over_26k = 0u8;
            for (i, st) in p.dpi.stages.iter().enumerate() {
                let d = st.dpi.clamp(50, 40_000);
                let w = if d > 26_000 {
                    over_26k |= 1 << i;
                    (d / 100).saturating_sub(1)
                } else {
                    (d / 50).saturating_sub(1)
                };
                b[8 + i] = w as u8;
                b[16 + i] = (w >> 8) as u8;
            }
            b[6] = over_26k;
            b[7] = 0;
            b[49] = 0x02;
        }
        DpiEncoding::Paw3311 { max_dpi } => {
            b[3] = s.angle_snap as u8;
            b[4] = s.ripple_control as u8;
            let mut over_12k = 0u8;
            for (i, st) in p.dpi.stages.iter().enumerate() {
                let (lo, hi, is_over) = paw3311_encode_stage(st.dpi, max_dpi);
                if is_over {
                    over_12k |= 1 << i;
                }
                b[8 + i] = lo;
                b[16 + i] = hi;
            }
            b[6] = over_12k;
            b[7] = over_12k;
            b[49] = 0x02;
        }
        DpiEncoding::DirectU16Le { .. } => {
            return royuan_option1(p, model);
        }
    }

    b[24] = p.dpi.current + 1;
    for (i, st) in p.dpi.stages.iter().enumerate() {
        b[25 + 3 * i] = st.color.r;
        b[26 + 3 * i] = st.color.g;
        b[27 + 3 * i] = st.color.b;
    }
    put_checksum(&mut b, 3..50, 50);
    Packet { section: Section::Dpi, bytes: b }
}

pub fn lighting(p: &Profile) -> Packet {
    let l = &p.lighting;
    let deep = p.power.deep_sleep_minutes;
    let mut b = vec![0u8; 0x0F];
    b[0] = 0x05;
    b[1] = 0x0F;
    b[2] = 0x01;
    b[3] = l.mode << 4;
    b[4] = (deep & 0xF0) | (9u8.wrapping_sub(l.speed) & 0x0F);
    let level = if l.mode == 1 || l.mode == 9 { l.brightness } else { 8 };
    b[5] = (deep << 4) | (level & 0x0F);
    b[6] = l.color.r;
    b[7] = l.color.g;
    b[8] = l.color.b;
    b[9] = p.power.sleep_half_minutes;
    b[10] = p.sensor.debounce;
    put_checksum(&mut b, 3..11, 11);
    Packet { section: Section::Lighting, bytes: b }
}

pub fn polling(p: &Profile) -> Packet {
    let v = p.polling.interval_ms();
    let mut b = vec![0u8; 9];
    b[..5].copy_from_slice(&[0x06, 0x09, 0x01, v, !v]);
    Packet { section: Section::Polling, bytes: b }
}

pub fn key_map(p: &Profile) -> Packet {
    let mut b = vec![0u8; 0x3B];
    b[0] = 0x08;
    b[1] = 0x3B;
    b[2] = 0x01;
    for (slot, btn) in p.buttons.iter().take(crate::BUTTON_SLOTS).enumerate() {
        let off = 3 + slot * 3;
        b[off..off + 3].copy_from_slice(&btn.action.firmware_bytes(slot));
    }
    put_checksum(&mut b, 3..0x39, 0x39);
    Packet { section: Section::KeyMap, bytes: b }
}

/// Maximum 2-byte macro entries that fit before the checksum.
pub const MACRO_MAX_ENTRIES: usize = 50;

fn macro_timing(model: MouseModel) -> (u16, u16, u16) {
    match model {
        MouseModel::X1 => (1, 127, 100),
        _ => (10, 1270, 200),
    }
}

fn delay_byte(delay: u16, down: bool, unit_ms: u16) -> u8 {
    let d = f64::from(delay.max(1));
    let units = if unit_ms == 1 {
        d as i64
    } else {
        (d / f64::from(unit_ms) + 0.5) as i64
    };
    (units as u8) | if down { 0x01 } else { 0x81 }
}

pub fn macro_report(slot: u8, m: &Macro) -> Packet {
    macro_report_for(MouseModel::X6, slot, m)
}

/// Encode the 131-byte logical macro report for `slot` (0-based).
pub fn macro_report_for(model: MouseModel, slot: u8, m: &Macro) -> Packet {
    let (unit_ms, threshold_ms, long_ms) = macro_timing(model);
    let mut b = vec![0u8; 0x83];
    b[0] = 0x09;
    b[1] = 0x83;
    b[2] = slot + 1;
    b[3] = m.kind;
    b[4] = m.repeat_mode;
    b[5] = m.repeat_mode;
    b[6] = m.repeat_mode;
    b[7] = if m.loops == 0 { 1 } else { m.loops };

    let mut entries: Vec<[u8; 2]> = Vec::new();
    let mut extra = 0u8;
    for ev in &m.events {
        let d = ev.delay_ms;
        if d <= threshold_ms {
            entries.push([delay_byte(d, ev.down, unit_ms), ev.code]);
            continue;
        }
        let q = d / long_ms;
        let r = d - q * long_ms;
        entries.push([delay_byte(r, ev.down, unit_ms), ev.code]);
        if extra < 10 {
            extra += 1;
            entries.push([q as u8, 0x03]);
        } else {
            entries.push([delay_byte(r, ev.down, unit_ms), ev.code]);
        }
    }
    entries.truncate(MACRO_MAX_ENTRIES);
    b[28] = (m.events.len() as u8).wrapping_add(extra);
    for (i, e) in entries.iter().enumerate() {
        b[29 + 2 * i] = e[0];
        b[30 + 2 * i] = e[1];
    }
    put_checksum(&mut b, 3..0x81, 0x81);
    Packet { section: Section::Macro(slot), bytes: b }
}

/// Split a macro report into the three 64-byte feature reports actually sent
/// over USB. `wireless` sets the length byte of the last chunk to 0x0c, as
/// the original does for the 2.4 GHz path. (Over BLE the 131-byte report is
/// written whole.)
pub fn macro_chunks(report: &Packet, wireless: bool) -> Vec<Vec<u8>> {
    let mut body = [0u8; 180];
    body[..128].copy_from_slice(&report.bytes[3..131]);
    (0..3u8)
        .map(|i| {
            let mut c = vec![0u8; 0x40];
            c[0] = 0x09;
            c[1] = if wireless && i == 2 { 0x0C } else { 0x40 };
            c[2] = report.bytes[2];
            c[3] = i;
            let s = i as usize * 60;
            c[4..64].copy_from_slice(&body[s..s + 60]);
            c
        })
        .collect()
}

fn royuan_bit7_checksum(payload: &mut [u8]) {
    let s: u8 = payload[..7].iter().fold(0u8, |acc, &x| acc.wrapping_add(x));
    payload[7] = 255u8.wrapping_sub(s);
}

fn royuan_wrap(payload: [u8; 64], section: Section) -> Packet {
    let mut b = vec![0u8; 65];
    b[0] = 0x00;
    b[1..65].copy_from_slice(&payload);
    Packet { section, bytes: b }
}

pub fn royuan_option1(p: &Profile, model: MouseModel) -> Packet {
    let mut u = [0u8; 64];
    let enabled_count = p.dpi.stages.iter().filter(|s| s.enabled).count().clamp(1, 8) as u8;
    u[0] = 0x54;
    u[1] = 0x00;
    u[2] = p.dpi.current.min(7);
    u[3] = enabled_count;
    let max_dpi = model.spec().dpi_max;
    for (i, st) in p.dpi.stages.iter().enumerate() {
        let d = st.dpi.clamp(50, max_dpi);
        let le = d.to_le_bytes();
        u[8 + 2 * i] = le[0];
        u[8 + 2 * i + 1] = le[1];
        u[40 + 3 * i] = st.color.r;
        u[40 + 3 * i + 1] = st.color.g;
        u[40 + 3 * i + 2] = st.color.b;
    }
    royuan_bit7_checksum(&mut u);
    royuan_wrap(u, Section::Dpi)
}

pub fn royuan_option0(p: &Profile) -> Packet {
    let mut u = [0u8; 64];
    u[0] = 0x53;
    u[8] = 0x00;
    u[9] = p.polling.royuan_code();
    u[10] = p.sensor.debounce.clamp(2, 20);
    let mut flags: u16 = 0;
    if p.lighting.mode == 0 {
        flags |= 1 << 0;
        flags |= 1 << 1;
    }
    if p.sensor.motion_sync {
        flags |= 1 << 2;
    }
    let fl = flags.to_le_bytes();
    u[12] = fl[0];
    u[13] = fl[1];
    u[14] = 1;
    u[15] = 10;
    u[16] = 10;
    u[24] = p.lighting.mode.min(9);
    u[25] = p.lighting.speed.clamp(1, 8);
    u[26] = p.lighting.brightness.clamp(1, 8);
    u[28] = p.lighting.color.r;
    u[29] = p.lighting.color.g;
    u[30] = p.lighting.color.b;
    let sleep_s = (p.power.sleep_half_minutes as u16) * 30;
    let deep_s = (p.power.deep_sleep_minutes as u16) * 60;
    u[40..42].copy_from_slice(&sleep_s.to_le_bytes());
    u[42..44].copy_from_slice(&deep_s.to_le_bytes());
    u[44..46].copy_from_slice(&sleep_s.to_le_bytes());
    u[46..48].copy_from_slice(&deep_s.to_le_bytes());
    u[50] = 100;
    u[51] = 100;
    u[52] = p.sensor.lift_off.min(1);
    u[53] = p.sensor.angle_snap as u8;
    royuan_bit7_checksum(&mut u);
    royuan_wrap(u, Section::Lighting)
}

pub fn royuan_polling(p: &Profile) -> Packet {
    let mut u = [0u8; 64];
    u[0] = 0x04;
    u[1] = 0x00;
    u[2] = p.polling.royuan_code();
    royuan_bit7_checksum(&mut u);
    royuan_wrap(u, Section::Polling)
}

pub fn royuan_dock_clock(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Packet {
    let mut u = [0u8; 64];
    u[0] = 0x28;
    u[8] = (year >> 8) as u8;
    u[9] = (year & 0xFF) as u8;
    u[10] = month.clamp(1, 12);
    u[11] = day.clamp(1, 31);
    u[12] = hour.min(23);
    u[13] = minute.min(59);
    u[14] = second.min(59);
    royuan_bit7_checksum(&mut u);
    royuan_wrap(u, Section::DockClock)
}

pub fn encode_rgb565_column_major(rgba: &[u8], width: u16, height: u16) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut out = Vec::with_capacity(w * h * 2);
    for x in 0..w {
        for y in 0..h {
            let idx = (y * w + x) * 4;
            let (r, g, b) = if idx + 2 < rgba.len() {
                (rgba[idx] as u16, rgba[idx + 1] as u16, rgba[idx + 2] as u16)
            } else {
                (0, 0, 0)
            };
            let rgb565 = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
            out.push((rgb565 >> 8) as u8);
            out.push((rgb565 & 0xFF) as u8);
        }
    }
    out
}

pub fn royuan_dock_image_header(
    slot: u8,
    frame_count: u8,
    frame_delay: u8,
    total_len: u32,
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
) -> Packet {
    let mut u = [0u8; 64];
    let len_le = total_len.to_le_bytes();
    u[0] = 0xA5;
    u[1] = slot;
    u[2] = frame_count;
    u[3] = frame_delay;
    u[4] = len_le[0];
    u[5] = len_le[1];
    u[6] = 0;
    u[8] = (left & 0xFF) as u8;
    u[9] = (top & 0xFF) as u8;
    u[10] = (right & 0xFF) as u8;
    u[11] = (bottom & 0xFF) as u8;
    u[12] = (left >> 8) as u8;
    u[13] = (top >> 8) as u8;
    u[14] = (right >> 8) as u8;
    u[15] = (bottom >> 8) as u8;
    u[16] = len_le[2];
    u[17] = len_le[3];
    royuan_bit7_checksum(&mut u);
    royuan_wrap(u, Section::DockImageHeader)
}

pub fn royuan_dock_image_chunks(slot: u8, frame_count: u8, frame_delay: u8, data: &[u8]) -> Vec<Packet> {
    data.chunks(56)
        .enumerate()
        .map(|(i, chunk)| {
            let mut u = [0u8; 64];
            let idx_le = (i as u16).to_le_bytes();
            u[0] = 0x25;
            u[1] = slot;
            u[2] = frame_count;
            u[3] = frame_delay;
            u[4] = idx_le[0];
            u[5] = idx_le[1];
            u[6] = chunk.len() as u8;
            u[8..8 + chunk.len()].copy_from_slice(chunk);
            royuan_bit7_checksum(&mut u);
            royuan_wrap(u, Section::DockImageChunk)
        })
        .collect()
}

pub fn compx_polling(p: &Profile) -> Packet {
    let mut b = vec![0u8; 64];
    b[0] = 0x05;
    b[1] = 0x01;
    b[2] = 0x00;
    b[3] = 0x01;
    b[4] = p.polling.interval_ms();
    Packet { section: Section::Polling, bytes: b }
}

pub fn compx_dpi(p: &Profile) -> Packet {
    let mut b = vec![0u8; 64];
    b[0] = 0x05;
    b[1] = 0x04;
    b[2] = p.dpi.current.min(5);
    let enabled_count = p.dpi.stages.iter().take(6).filter(|s| s.enabled).count().clamp(1, 6) as u8;
    b[3] = enabled_count;
    for (i, st) in p.dpi.stages.iter().take(6).enumerate() {
        let d = st.dpi.clamp(50, 26_000).to_le_bytes();
        b[4 + 5 * i] = d[0];
        b[5 + 5 * i] = d[1];
        b[6 + 5 * i] = st.color.r;
        b[7 + 5 * i] = st.color.g;
        b[8 + 5 * i] = st.color.b;
    }
    Packet { section: Section::Dpi, bytes: b }
}

pub fn compx_lighting(p: &Profile) -> Packet {
    let mut b = vec![0u8; 64];
    b[0] = 0x05;
    b[1] = 0x05;
    b[2] = p.lighting.mode.min(5);
    b[3] = 0x06;
    b[4] = p.lighting.brightness.clamp(1, 8);
    b[5] = p.lighting.speed.clamp(1, 8);
    b[6] = p.lighting.color.r;
    b[7] = p.lighting.color.g;
    b[8] = p.lighting.color.b;
    b[9] = p.sensor.debounce.clamp(2, 25);
    Packet { section: Section::Lighting, bytes: b }
}

pub fn full_profile(p: &Profile, with_profile_select: bool) -> Vec<Packet> {
    full_profile_for(p, MouseModel::X6, with_profile_select)
}

pub fn full_profile_for(p: &Profile, model: MouseModel, with_profile_select: bool) -> Vec<Packet> {
    match model.protocol() {
        ProtocolFamily::AttackShark => {
            let mut v = Vec::new();
            if with_profile_select {
                v.push(profile_select());
            }
            v.push(dpi_for(p, model));
            v.push(lighting(p));
            v.push(polling(p));
            v.push(key_map(p));
            v.extend(macros_for(p, model));
            v
        }
        ProtocolFamily::RoyuanPan1080 => {
            vec![royuan_option1(p, model), royuan_option0(p), royuan_polling(p)]
        }
        ProtocolFamily::CompxAjazz => {
            vec![compx_dpi(p), compx_polling(p), compx_lighting(p)]
        }
    }
}

pub fn macros(p: &Profile) -> Vec<Packet> {
    macros_for(p, MouseModel::X6)
}

pub fn macros_for(p: &Profile, model: MouseModel) -> Vec<Packet> {
    p.buttons
        .iter()
        .enumerate()
        .filter(|(_, b)| b.action.func_id() == crate::actions::FUNC_MACRO)
        .filter_map(|(i, b)| b.macro_def.as_ref().map(|m| macro_report_for(model, i as u8, m)))
        .collect()
}

pub fn diff(old: &Profile, new: &Profile) -> Vec<Packet> {
    diff_for(old, new, MouseModel::X6)
}

pub fn diff_for(old: &Profile, new: &Profile, model: MouseModel) -> Vec<Packet> {
    match model.protocol() {
        ProtocolFamily::AttackShark => {
            let mut v = Vec::new();
            if dpi_for(old, model).bytes != dpi_for(new, model).bytes {
                v.push(dpi_for(new, model));
            }
            if lighting(old).bytes != lighting(new).bytes {
                v.push(lighting(new));
            }
            if old.polling != new.polling {
                v.push(polling(new));
            }
            if key_map(old).bytes != key_map(new).bytes {
                v.push(key_map(new));
            }
            for m in macros_for(new, model) {
                let Section::Macro(slot) = m.section else { continue };
                if old.buttons.get(slot as usize) != new.buttons.get(slot as usize) {
                    v.push(m);
                }
            }
            v
        }
        ProtocolFamily::RoyuanPan1080 => {
            let mut v = Vec::new();
            if royuan_option1(old, model).bytes != royuan_option1(new, model).bytes {
                v.push(royuan_option1(new, model));
            }
            if royuan_option0(old).bytes != royuan_option0(new).bytes {
                v.push(royuan_option0(new));
            }
            if old.polling != new.polling {
                v.push(royuan_polling(new));
            }
            v
        }
        ProtocolFamily::CompxAjazz => {
            let mut v = Vec::new();
            if compx_dpi(old).bytes != compx_dpi(new).bytes {
                v.push(compx_dpi(new));
            }
            if old.polling != new.polling {
                v.push(compx_polling(new));
            }
            if compx_lighting(old).bytes != compx_lighting(new).bytes {
                v.push(compx_lighting(new));
            }
            v
        }
    }
}

// ------------------------------------------------------------------ read-back (experimental)

/// SET_FEATURE that asks the device to prepare report `report_id` for a
/// following GET_FEATURE (community-documented handshake; not used by the
/// official app). `param` is the profile (1) or the macro id; 0 for 0x0C.
pub fn read_request(report_id: u8, param: u8) -> Vec<u8> {
    let len = match report_id {
        0x04 => 0x38,
        0x05 => 0x0F,
        0x06 => 0x09,
        0x08 => 0x3B,
        0x09 => 0x83,
        0x0C => 0x0A,
        _ => descriptor_len(report_id).unwrap_or(8) as u8,
    };
    vec![READ_REQUEST_ID, report_id, len, 0, param, 0, 0, 0]
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("report 0x{0:02x}: wrong id or too short")]
    Shape(u8),
    #[error("report 0x{0:02x}: checksum mismatch")]
    Checksum(u8),
}

pub fn decode_dpi(b: &[u8], p: &mut Profile) -> Result<(), DecodeError> {
    decode_dpi_for(b, p, MouseModel::X6)
}

pub fn decode_dpi_for(b: &[u8], p: &mut Profile, model: MouseModel) -> Result<(), DecodeError> {
    if b.len() < 52 || b[0] != 0x04 {
        return Err(DecodeError::Shape(0x04));
    }
    if !checksum_ok(b, 3..50, 50) {
        return Err(DecodeError::Checksum(0x04));
    }
    match model.dpi_encoding() {
        DpiEncoding::Linear26k => {
            p.sensor.lift_off = (b[3] >> 4).min(1);
            p.sensor.angle_snap = b[3] & 1 != 0;
            p.sensor.ripple_control = b[4] & 1 != 0;
            p.sensor.motion_sync = b[7] & 1 != 0;
            for (i, st) in p.dpi.stages.iter_mut().enumerate() {
                st.enabled = b[5] & (1 << i) != 0;
                let w = b[8 + i] as u16 | (b[16 + i] as u16) << 8;
                st.dpi = ((w + 1) * crate::profile::DPI_STEP).clamp(crate::profile::DPI_MIN, crate::profile::DPI_MAX);
                st.color = Rgb::new(b[25 + 3 * i], b[26 + 3 * i], b[27 + 3 * i]);
            }
        }
        DpiEncoding::Split40k => {
            p.sensor.lift_off = (b[3] >> 4).min(1);
            p.sensor.ripple_control = b[3] & 1 != 0;
            p.sensor.angle_snap = (b[4] >> 4) & 1 != 0;
            p.sensor.motion_sync = b[4] & 1 != 0;
            for (i, st) in p.dpi.stages.iter_mut().enumerate() {
                st.enabled = b[5] & (1 << i) != 0;
                let w = b[8 + i] as u16 | (b[16 + i] as u16) << 8;
                let over = b[6] & (1 << i) != 0;
                let raw = if over { (w + 1) * 100 } else { (w + 1) * 50 };
                st.dpi = raw.clamp(50, 40_000);
                st.color = Rgb::new(b[25 + 3 * i], b[26 + 3 * i], b[27 + 3 * i]);
            }
        }
        DpiEncoding::Paw3311 { max_dpi } => {
            p.sensor.angle_snap = b[3] & 1 != 0;
            p.sensor.ripple_control = b[4] & 1 != 0;
            for (i, st) in p.dpi.stages.iter_mut().enumerate() {
                st.enabled = b[5] & (1 << i) != 0;
                let over = b[6] & (1 << i) != 0;
                st.dpi = paw3311_decode_stage(b[8 + i], b[16 + i], over, max_dpi);
                st.color = Rgb::new(b[25 + 3 * i], b[26 + 3 * i], b[27 + 3 * i]);
            }
        }
        DpiEncoding::DirectU16Le { .. } => {
            return Err(DecodeError::Shape(0x04));
        }
    }
    p.dpi.current = b[24].saturating_sub(1).min(7);
    Ok(())
}

/// Apply a lighting report (0x05) read from the device onto `p`.
pub fn decode_lighting(b: &[u8], p: &mut Profile) -> Result<(), DecodeError> {
    if b.len() < 13 || b[0] != 0x05 {
        return Err(DecodeError::Shape(0x05));
    }
    if !checksum_ok(b, 3..11, 11) {
        return Err(DecodeError::Checksum(0x05));
    }
    let l = &mut p.lighting;
    l.mode = (b[3] >> 4).min(11);
    l.speed = 9u8.saturating_sub(b[4] & 0x0F).clamp(1, 8);
    if l.mode == 1 || l.mode == 9 {
        l.brightness = (b[5] & 0x0F).clamp(1, 8);
    }
    l.color = Rgb::new(b[6], b[7], b[8]);
    p.power.deep_sleep_minutes = ((b[4] & 0xF0) | (b[5] >> 4)).clamp(1, 60);
    p.power.sleep_half_minutes = b[9].clamp(1, 60);
    p.sensor.debounce = b[10].clamp(0, 25);
    Ok(())
}

pub fn decode_polling(b: &[u8], p: &mut Profile) -> Result<(), DecodeError> {
    if b.len() < 5 || b[0] != 0x06 || b[3] != !b[4] {
        return Err(DecodeError::Shape(0x06));
    }
    p.polling = PollingRate::from_interval_ms(b[3] as u16).ok_or(DecodeError::Shape(0x06))?;
    Ok(())
}

pub fn decode_macro_for(b: &[u8], m: &mut Macro, model: MouseModel) -> Result<(), DecodeError> {
    if b.len() < 0x83 || b[0] != 0x09 || b[1] != 0x83 {
        return Err(DecodeError::Shape(0x09));
    }
    let sum = sum16(&b[3..0x81]);
    let stored_be = (u16::from(b[0x81]) << 8) | u16::from(b[0x82]);
    let stored_le = (u16::from(b[0x82]) << 8) | u16::from(b[0x81]);
    if sum != stored_be && sum != stored_le {
        return Err(DecodeError::Checksum(0x09));
    }
    let (unit_ms, _threshold, long_ms) = macro_timing(model);
    m.kind = b[3];
    m.repeat_mode = b[4];
    m.loops = b[7].max(1);
    let mut events: Vec<MacroEvent> = Vec::new();
    let total = usize::from(b[28]).min(MACRO_MAX_ENTRIES);
    for i in 0..total {
        let delay = b[29 + 2 * i];
        let code = b[30 + 2 * i];
        if code == 0x03 {
            if let Some(last) = events.last_mut() {
                let extra = u16::from(delay).saturating_mul(long_ms);
                last.delay_ms = last.delay_ms.saturating_add(extra);
            }
            continue;
        }
        let delay_ms = if unit_ms == 1 {
            u16::from(delay & 0x7E)
        } else {
            u16::from(delay & 0x7F).saturating_mul(unit_ms)
        };
        events.push(MacroEvent { code, down: delay & 0x80 == 0, delay_ms });
    }
    m.events = events;
    Ok(())
}

pub fn decode_macro(b: &[u8], m: &mut Macro) -> Result<(), DecodeError> {
    decode_macro_for(b, m, MouseModel::X6)
}

pub fn decode_key_map(b: &[u8], p: &mut Profile) -> Result<(), DecodeError> {
    if b.len() < 59 || b[0] != 0x08 {
        return Err(DecodeError::Shape(0x08));
    }
    if !checksum_ok(b, 3..0x39, 0x39) {
        return Err(DecodeError::Checksum(0x08));
    }
    for (slot, btn) in p.buttons.iter_mut().enumerate().take(crate::BUTTON_SLOTS) {
        let o = 3 + 3 * slot;
        let fw = [b[o], b[o + 1], b[o + 2]];
        btn.action = ButtonAction::from_firmware(fw);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{MacroEvent, Profile};

    #[test]
    fn writable_guard_by_family() {
        let with_head = |len: usize, head: &[u8]| {
            let mut v = vec![0u8; len];
            v[..head.len()].copy_from_slice(head);
            v
        };
        let mut allowed: Vec<Vec<u8>> = full_profile(&Profile::default(), true).into_iter().map(|p| p.bytes).collect();
        allowed.push(read_request(0x04, 1));
        allowed.push(macro_chunks(&macro_report(0, &Macro::default()), true)[0].clone());
        allowed.extend(
            full_profile_for(&MouseModel::Aj159Apex.default_profile(), MouseModel::Aj159Apex, true)
                .into_iter()
                .map(|p| p.bytes),
        );
        allowed.push(royuan_dock_clock(2026, 1, 1, 0, 0, 0).bytes);
        allowed.push(royuan_dock_image_header(0, 1, 0, 8, 0, 0, 128, 128).bytes);
        allowed.extend(royuan_dock_image_chunks(0, 1, 0, &[0u8; 8]).into_iter().map(|p| p.bytes));
        allowed.extend(
            full_profile_for(&MouseModel::Aj159.default_profile(), MouseModel::Aj159, true)
                .into_iter()
                .map(|p| p.bytes),
        );
        for bytes in &allowed {
            assert_eq!(check_writable(bytes), Ok(()), "{bytes:02x?}");
        }
        let denied: Vec<(Vec<u8>, u8)> = vec![
            (with_head(8, &[0x10]), 0x10),
            (with_head(8, &[0x0B]), 0x0B),
            (with_head(8, &[0x07]), 0x07),
            (with_head(65, &[0x00, 0x10]), 0x10),
            (with_head(65, &[0x00, 0x0B]), 0x0B),
            (with_head(65, &[0x00, 0xFF]), 0xFF),
            (with_head(64, &[0x05, 0x06]), 0x06),
            (vec![], 0),
            (vec![0x10], 0x10),
        ];
        for (bytes, command) in denied {
            assert_eq!(check_writable(&bytes), Err(command), "{bytes:02x?}");
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn default_dpi_packet_matches_hardware_capture() {
        // Factory 0x04 payload captured from the official app by
        // blak0p/attack-shark-linux (docs/protocol-captures.md).
        let captured = "04380100003f00010f171f3f6f070000000000000002000002ff000000ff000000ffffff0000ffffff00ffff4000ffffff010e72";
        let p = Profile::default();
        let w: String = wire_bytes(&dpi(&p).bytes).iter().map(|x| format!("{x:02x}")).collect();
        assert_eq!(w, captured);
    }

    #[test]
    fn default_lighting_packet_matches_hardware_capture() {
        // Same source: reset template "050f015003a800ff00010401ff".
        let w = wire_bytes(&lighting(&Profile::default()).bytes);
        assert_eq!(hex(&w), "05 0f 01 50 03 a8 00 ff 00 01 04 01 ff");
    }

    #[test]
    fn polling_packet() {
        assert_eq!(hex(&polling(&Profile::default()).bytes), "06 09 01 01 fe 00 00 00 00");
    }

    #[test]
    fn profile_select_packet() {
        assert_eq!(hex(&wire_bytes(&profile_select().bytes)), "0c 0a 01 fe 01 fe");
    }

    #[test]
    fn wire_sizes_keep_all_payload() {
        let p = Profile::default();
        for pkt in full_profile(&p, true) {
            let w = wire_bytes(&pkt.bytes);
            assert!(pkt.bytes[w.len().min(pkt.bytes.len())..].iter().all(|&b| b == 0), "{:?}", pkt.section);
        }
    }

    #[test]
    fn default_keymap() {
        let b = key_map(&Profile::default()).bytes;
        assert_eq!(b.len(), 59);
        assert_eq!(&b[3..12], &[0x02, 0, 0, 0x03, 0, 0, 0x04, 0, 0]);
    }

    #[test]
    fn lift_off_goes_to_high_nibble() {
        let mut p = Profile::default();
        p.sensor.lift_off = 1;
        p.sensor.angle_snap = true;
        let b = dpi(&p).bytes;
        assert_eq!(b[3], 0x11);
        assert_eq!(b[6], 0x01);
    }

    #[test]
    fn decoders_roundtrip() {
        let mut p = Profile::default();
        p.dpi.stages[2].dpi = 4550;
        p.dpi.current = 4;
        p.lighting.mode = 1;
        p.lighting.brightness = 3;
        p.lighting.speed = 5;
        p.power.deep_sleep_minutes = 37;
        p.power.sleep_half_minutes = 9;
        p.sensor.debounce = 11;
        p.polling = PollingRate::Hz500;
        p.buttons[3].action = ButtonAction::Shortcut { modifiers: 1, key: 0x07 };
        p.buttons[4].action = ButtonAction::Function { id: 0x45 };

        let mut q = Profile::default();
        decode_dpi(&wire_bytes(&dpi(&p).bytes), &mut q).unwrap();
        decode_lighting(&wire_bytes(&lighting(&p).bytes), &mut q).unwrap();
        decode_polling(&polling(&p).bytes, &mut q).unwrap();
        decode_key_map(&key_map(&p).bytes, &mut q).unwrap();
        assert_eq!(q.dpi, p.dpi);
        assert_eq!(q.lighting, p.lighting);
        assert_eq!(q.power, p.power);
        assert_eq!(q.sensor, p.sensor);
        assert_eq!(q.polling, p.polling);
        assert_eq!(q.buttons[3].action, p.buttons[3].action);
        assert_eq!(q.buttons[4].action, p.buttons[4].action);
    }

    #[test]
    fn debounce_options_roundtrip() {
        for n in [0, 1, 2, 4, 25] {
            let mut p = MouseModel::X1.default_profile();
            p.sensor.debounce = n;
            assert!(p.validate_for(MouseModel::X1).is_ok(), "validate {n}");
            let pkt = lighting(&p);
            assert_eq!(pkt.bytes[10], n);
            let mut q = Profile::default();
            decode_lighting(&wire_bytes(&pkt.bytes), &mut q).unwrap();
            assert_eq!(q.sensor.debounce, n);
        }
        let mut p = MouseModel::X1.default_profile();
        p.sensor.debounce = 26;
        assert!(p.validate_for(MouseModel::X1).is_err());
    }

    #[test]
    fn macro_encoding_and_chunks() {
        let m = Macro {
            name: "t".into(),
            loops: 1,
            repeat_mode: 0,
            kind: 2,
            events: vec![
                MacroEvent { code: 0x04, down: true, delay_ms: 50 },
                MacroEvent { code: 0x04, down: false, delay_ms: 1500 },
            ],
        };
        let r = macro_report(2, &m);
        assert_eq!(r.bytes.len(), 131);
        assert_eq!(r.bytes[2], 3);
        assert_eq!(r.bytes[3], 2);
        assert_eq!(r.bytes[28], 3); // 2 events + 1 long-delay entry
        assert_eq!(&r.bytes[29..31], &[5 | 0x01, 0x04]);
        // 1500 = 7*200 + 100 -> event with 100ms, then (7, 0x03)
        assert_eq!(&r.bytes[31..35], &[10 | 0x81, 0x04, 7, 0x03]);
        let c = macro_chunks(&r, true);
        assert_eq!(c.len(), 3);
        assert_eq!(&c[0][..4], &[0x09, 0x40, 3, 0]);
        assert_eq!(c[2][1], 0x0C);
        assert_eq!(c[0][4..], r.bytes[3..63]);
    }

    #[test]
    fn x1_macro_timing_matches_hardware() {
        let m = Macro {
            name: "x1".into(),
            loops: 1,
            repeat_mode: 0,
            kind: 2,
            events: vec![
                MacroEvent { code: 0x08, down: true, delay_ms: 300 },
                MacroEvent { code: 0x08, down: false, delay_ms: 50 },
            ],
        };
        let r = macro_report_for(MouseModel::X1, 5, &m);
        assert_eq!(r.bytes[2], 6);
        assert_eq!(r.bytes[28], 3);
        assert_eq!(&r.bytes[29..33], &[0x01, 0x08, 3, 0x03]);
        assert_eq!(&r.bytes[33..35], &[50 | 0x81, 0x08]);
        let short = Macro {
            events: vec![
                MacroEvent { code: 0x04, down: true, delay_ms: 127 },
                MacroEvent { code: 0x04, down: false, delay_ms: 20 },
            ],
            ..m
        };
        let s = macro_report_for(MouseModel::X1, 0, &short);
        assert_eq!(s.bytes[28], 2);
        assert_eq!(&s.bytes[29..33], &[127 | 0x01, 0x04, 20 | 0x81, 0x04]);
    }

    #[test]
    fn macro_decode_round_trip() {
        let m = Macro {
            name: "t".into(),
            loops: 1,
            repeat_mode: 0,
            kind: 2,
            events: vec![
                MacroEvent { code: 0x04, down: true, delay_ms: 50 },
                MacroEvent { code: 0x04, down: false, delay_ms: 1350 },
            ],
        };
        let r = macro_report_for(MouseModel::X6, 2, &m);
        let mut q = Macro::default();
        decode_macro_for(&r.bytes, &mut q, MouseModel::X6).unwrap();
        assert_eq!(q.events, m.events);
        let x1 = Macro {
            events: vec![
                MacroEvent { code: 0x08, down: true, delay_ms: 300 },
                MacroEvent { code: 0x08, down: false, delay_ms: 20 },
                MacroEvent { code: 0x04, down: true, delay_ms: 50 },
            ],
            ..m
        };
        let r = macro_report_for(MouseModel::X1, 5, &x1);
        let mut q = Macro::default();
        decode_macro_for(&r.bytes, &mut q, MouseModel::X1).unwrap();
        assert_eq!(q.events, x1.events);
        let mut swapped = r.bytes.clone();
        swapped.swap(0x81, 0x82);
        let mut q = Macro::default();
        decode_macro_for(&swapped, &mut q, MouseModel::X1).unwrap();
        assert_eq!(q.events, x1.events);
    }

    #[test]
    fn macro_read_length_is_logical() {
        assert_eq!(read_len(0x09), 131);
        assert_eq!(read_len(0x08), 59);
        assert_eq!(read_len(0xA0), 8);
    }

    #[test]
    fn read_request_shape() {
        assert_eq!(read_request(0x04, 1), vec![0xA0, 0x04, 0x38, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn x1_dpi_matches_hardware_capture() {
        let captured = "04 38 01 01 01 3f 20 00 17 2f 3f 6f 9f 8f 00 00 00 00 00 00 00 01 00 00 02 ff 00 00 00 ff 00 00 00 ff ff ff 00 00 ff ff ff 00 ff ff 40 00 ff ff ff 02 0f bb";
        let p = MouseModel::X1.default_profile();
        assert_eq!(hex(&wire_bytes(&dpi_for(&p, MouseModel::X1).bytes)), captured);
    }

    #[test]
    fn x1_lighting_matches_hardware_capture() {
        let captured = "05 0f 01 00 03 a8 00 ff 00 01 04 01 af";
        let p = MouseModel::X1.default_profile();
        assert_eq!(hex(&wire_bytes(&lighting(&p).bytes)), captured);
    }

    #[test]
    fn x1_polling_matches_hardware_capture() {
        let captured = "06 09 01 01 fe 00 00 00 00";
        let p = MouseModel::X1.default_profile();
        assert_eq!(hex(&wire_bytes(&polling(&p).bytes)), captured);
    }

    #[test]
    fn x1_default_keymap_matches_hardware_capture() {
        let captured = "08 3b 01 02 00 00 03 00 00 04 00 00 0d 00 00 05 00 00 06 00 00 3c 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 0a 00 00 09 00 00 00 70";
        let p = MouseModel::X1.default_profile();
        assert_eq!(hex(&wire_bytes(&key_map(&p).bytes)), captured);
    }

    #[test]
    fn x1_dpi_split_40k_roundtrip() {
        let mut p = MouseModel::X1.default_profile();
        p.dpi.stages[0].dpi = 800;
        p.dpi.stages[1].dpi = 26_000;
        p.dpi.stages[2].dpi = 26_100;
        p.dpi.stages[3].dpi = 40_000;
        p.sensor.lift_off = 1;
        p.sensor.ripple_control = true;
        p.sensor.angle_snap = true;
        p.sensor.motion_sync = true;

        let pkt = dpi_for(&p, MouseModel::X1);
        assert_eq!(pkt.bytes[3], 0x11);
        assert_eq!(pkt.bytes[4], 0x11);
        assert_eq!(pkt.bytes[6], 0b0010_1100);
        assert_eq!(pkt.bytes[7], 0x00);
        assert_eq!(pkt.bytes[49], 0x02);
        assert_eq!(pkt.bytes[8] as u16 | ((pkt.bytes[16] as u16) << 8), 15);
        assert_eq!(pkt.bytes[9] as u16 | ((pkt.bytes[17] as u16) << 8), 519);
        assert_eq!(pkt.bytes[10] as u16 | ((pkt.bytes[18] as u16) << 8), 260);
        assert_eq!(pkt.bytes[11] as u16 | ((pkt.bytes[19] as u16) << 8), 399);

        let mut q = MouseModel::X1.default_profile();
        decode_dpi_for(&wire_bytes(&pkt.bytes), &mut q, MouseModel::X1).unwrap();
        assert_eq!(q.dpi.stages[0].dpi, 800);
        assert_eq!(q.dpi.stages[1].dpi, 26_000);
        assert_eq!(q.dpi.stages[2].dpi, 26_100);
        assert_eq!(q.dpi.stages[3].dpi, 40_000);
        assert_eq!(q.sensor.lift_off, 1);
        assert!(q.sensor.ripple_control);
        assert!(q.sensor.angle_snap);
        assert!(q.sensor.motion_sync);
    }

    #[test]
    fn x11_paw3311_dpi_roundtrip() {
        let mut p = MouseModel::X11.default_profile();
        p.dpi.stages[0].dpi = 800;
        p.dpi.stages[1].dpi = 10_000;
        p.dpi.stages[2].dpi = 11_000;
        p.dpi.stages[3].dpi = 15_000;
        p.dpi.stages[4].dpi = 22_000;
        p.sensor.angle_snap = true;
        p.sensor.ripple_control = true;

        let pkt = dpi_for(&p, MouseModel::X11);
        assert_eq!(pkt.bytes[3], 1);
        assert_eq!(pkt.bytes[4], 1);
        assert_eq!(pkt.bytes[6], 0b0011_1000);
        assert_eq!(pkt.bytes[7], 0b0011_1000);
        assert_eq!(pkt.bytes[49], 0x02);
        assert_eq!(pkt.bytes[8], 18);
        assert_eq!(pkt.bytes[16], 0);
        assert_eq!(pkt.bytes[10], 129);
        assert_eq!(pkt.bytes[18], 1);

        let mut q = MouseModel::X11.default_profile();
        decode_dpi_for(&wire_bytes(&pkt.bytes), &mut q, MouseModel::X11).unwrap();
        assert_eq!(q.dpi.stages[0].dpi, 800);
        assert_eq!(q.dpi.stages[1].dpi, 10_000);
        assert_eq!(q.dpi.stages[2].dpi, 11_000);
        assert_eq!(q.dpi.stages[3].dpi, 15_000);
        assert_eq!(q.dpi.stages[4].dpi, 22_000);
        assert!(q.sensor.angle_snap);
        assert!(q.sensor.ripple_control);
    }

    #[test]
    fn model_identification_matches_observed_ids() {
        assert_eq!(MouseModel::from_wired_pid(0xFA55), Some(MouseModel::X11));
        assert_eq!(MouseModel::from_wired_pid(0x2111), Some(MouseModel::X1));
        assert_eq!(MouseModel::from_wired_pid(0x211D), Some(MouseModel::X11Pro));
        assert_eq!(MouseModel::from_wired_pid(0x2125), Some(MouseModel::X11Se));
        assert_eq!(MouseModel::from_wired_pid(0xFA61), Some(MouseModel::X6));
        assert_eq!(MouseModel::from_wired_pid(0x2055), Some(MouseModel::X6));
        assert_eq!(MouseModel::from_device_id(0x55), Some(MouseModel::X11));
        assert_eq!(MouseModel::from_device_id(0xB1), Some(MouseModel::X1));
        assert_eq!(MouseModel::from_device_id(0xBE), Some(MouseModel::X11Pro));
        assert_eq!(MouseModel::from_device_id(0x07), Some(MouseModel::X11Se));
        assert_eq!(MouseModel::from_device_id(0x85), Some(MouseModel::X6));
        assert_eq!(MouseModel::from_device_id(0x10), Some(MouseModel::X6));
        assert_eq!(MouseModel::from_usb(0x3151, 0x4026, Some("AJ159 APEX")), Some((MouseModel::Aj159Apex, false)));
        assert_eq!(MouseModel::from_usb(0x3151, 0x5008, Some("AJ159 PRO")), Some((MouseModel::Aj159Pro, true)));
        assert_eq!(MouseModel::from_usb(0x248A, 0x5C2E, None), Some((MouseModel::Aj159, false)));
        assert_eq!(MouseModel::from_usb(0x249A, 0x5C2F, None), Some((MouseModel::Aj159, true)));
    }

    #[test]
    fn aj159_apex_royuan_packets() {
        let mut p = MouseModel::Aj159Apex.default_profile();
        p.dpi.stages[0].dpi = 800;
        p.dpi.stages[1].dpi = 42_000;
        p.polling = PollingRate::Hz8000;
        p.sensor.lift_off = 1;
        p.sensor.angle_snap = true;
        p.sensor.motion_sync = true;
        p.validate_for(MouseModel::Aj159Apex).unwrap();

        let pkts = full_profile_for(&p, MouseModel::Aj159Apex, true);
        assert_eq!(pkts.len(), 3);
        let opt1 = &pkts[0].bytes;
        assert_eq!(opt1.len(), 65);
        assert_eq!(opt1[0], 0x00);
        assert_eq!(opt1[1], 0x54);
        assert_eq!(u16::from_le_bytes([opt1[9], opt1[10]]), 800);
        assert_eq!(u16::from_le_bytes([opt1[11], opt1[12]]), 42_000);
        let sum1: u8 = opt1[1..8].iter().fold(0u8, |a, &x| a.wrapping_add(x));
        assert_eq!(opt1[8], 255u8.wrapping_sub(sum1));

        let opt0 = &pkts[1].bytes;
        assert_eq!(opt0.len(), 65);
        assert_eq!(opt0[1], 0x53);
        assert_eq!(opt0[10], 0x81);
        assert_eq!(opt0[53], 1);
        assert_eq!(opt0[54], 1);

        let poll = &pkts[2].bytes;
        assert_eq!(poll[1], 0x04);
        assert_eq!(poll[3], 0x81);
        assert_eq!(wire_bytes(poll).len(), 65);
    }

    #[test]
    fn royuan_dock_clock_and_image_packets() {
        let clk = royuan_dock_clock(2026, 11, 30, 21, 45, 12);
        assert_eq!(clk.bytes.len(), 65);
        assert_eq!(clk.bytes[0], 0x00);
        assert_eq!(clk.bytes[1], 0x28);
        assert_eq!(clk.bytes[8], 255u8.wrapping_sub(0x28));
        assert_eq!(clk.bytes[9], 0x07);
        assert_eq!(clk.bytes[10], 0xEA);
        assert_eq!(clk.bytes[11], 11);
        assert_eq!(clk.bytes[12], 30);
        assert_eq!(clk.bytes[13], 21);
        assert_eq!(clk.bytes[14], 45);
        assert_eq!(clk.bytes[15], 12);

        let rgba = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let enc = encode_rgb565_column_major(&rgba, 2, 2);
        assert_eq!(enc, vec![0xF8, 0x00, 0x00, 0x1F, 0x07, 0xE0, 0xFF, 0xFF]);

        let full_rgba = vec![0u8; 128 * 128 * 4];
        let full_enc = encode_rgb565_column_major(&full_rgba, 128, 128);
        assert_eq!(full_enc.len(), 32_768);
        let hdr = royuan_dock_image_header(0, 1, 0, full_enc.len() as u32, 0, 0, 128, 128);
        assert_eq!(hdr.bytes[1], 0xA5);
        assert_eq!(hdr.bytes[2], 0);
        assert_eq!(hdr.bytes[3], 1);
        assert_eq!(u16::from_le_bytes([hdr.bytes[5], hdr.bytes[6]]), 32_768);
        assert_eq!(hdr.bytes[11], 128);
        assert_eq!(hdr.bytes[12], 128);

        let chunks = royuan_dock_image_chunks(0, 1, 0, &full_enc);
        assert_eq!(chunks.len(), 586);
        assert_eq!(chunks[0].bytes[1], 0x25);
        assert_eq!(chunks[0].bytes[7], 56);
        assert_eq!(chunks[585].bytes[7], 8);
    }
}
