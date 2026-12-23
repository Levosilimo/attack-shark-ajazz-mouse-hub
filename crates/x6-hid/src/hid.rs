//! USB HID transport (cable and 2.4 GHz receiver).
//!
//! * config collection: usage page 0x0B / usage 0; status: usage page 0x0A;
//! * wired (0xFA61) preferred over the dongle (0xFA60);
//! * every write is answered with an ACK status event
//!   `03 <dev> 50 <0=ok|1=fail> <report id>`; on the dongle a report is resent
//!   up to 10 times until acknowledged (original behaviour);
//! * macros go out as three 64-byte chunks;
//! * writes are trimmed to the sizes declared by the HID descriptor.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi};
use serde::Serialize;
use x6_protocol::packets::{self, Packet, Section};
use x6_protocol::{
    DeviceEvent, Macro, MouseModel, Profile, PID_DONGLE, PID_ROYUAN_DOCK_SCREEN, USAGE_PAGE_FEATURE,
    USAGE_PAGE_MONITOR, USAGE_PAGE_ROYUAN, USAGE_ROYUAN, VENDOR_ID, VENDOR_ID_COMPX_A, VENDOR_ID_COMPX_B,
    VENDOR_ID_ROYUAN,
};

use crate::{check_writable, Callback, Error, Link, MonitorMsg, Result};

fn classify_usb(vid: u16, pid: u16, product: Option<&str>) -> Option<(Link, Option<MouseModel>)> {
    if vid == VENDOR_ID {
        if pid == PID_DONGLE {
            return Some((Link::Dongle, None));
        }
        return MouseModel::from_wired_pid(pid).map(|m| (Link::Wired, Some(m)));
    }
    MouseModel::from_usb(vid, pid, product).map(|(m, wireless)| (if wireless { Link::Dongle } else { Link::Wired }, Some(m)))
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub link: Link,
    pub product_id: u16,
    pub model: Option<MouseModel>,
    pub product: Option<String>,
    pub serial: Option<String>,
    #[serde(skip)]
    pub feature_path: CString,
    #[serde(skip)]
    pub monitor_path: Option<CString>,
    pub path: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Wired: maximum wait for the ACK after each write.
    pub wired_ack_wait: Duration,
    pub wired_macro_chunk: Duration,
    pub wireless_ack_wait: Duration,
    pub wireless_macro_chunk: Duration,
    pub wireless_attempts: u32,
    pub read_settle: Duration,
}

impl Default for Timing {
    /// Values used by the original application.
    fn default() -> Self {
        Self {
            wired_ack_wait: Duration::from_millis(500),
            wired_macro_chunk: Duration::from_millis(200),
            wireless_ack_wait: Duration::from_millis(500),
            wireless_macro_chunk: Duration::from_millis(1000),
            wireless_attempts: 10,
            read_settle: Duration::from_millis(250),
        }
    }
}

fn is_standard_page(page: u16) -> bool {
    matches!(page, 0x01 | 0x07 | 0x08 | 0x09 | 0x0C)
}

pub fn discover(api: &HidApi) -> Vec<Candidate> {
    let mut by_dev: Vec<((u16, u16), Vec<&DeviceInfo>)> = Vec::new();
    for d in api.device_list().filter(|d| MouseModel::is_supported_vendor(d.vendor_id())) {
        if classify_usb(d.vendor_id(), d.product_id(), d.product_string()).is_none() {
            continue;
        }
        let key = (d.vendor_id(), d.product_id());
        match by_dev.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(d),
            None => by_dev.push((key, vec![d])),
        }
    }

    let mut out = Vec::new();
    for ((vid, pid), ifaces) in by_dev {
        let feature = if vid == VENDOR_ID_ROYUAN {
            ifaces
                .iter()
                .find(|d| d.usage_page() == USAGE_PAGE_ROYUAN && d.usage() == USAGE_ROYUAN)
                .or_else(|| ifaces.iter().find(|d| d.interface_number() == 2 && !is_standard_page(d.usage_page())))
                .or_else(|| ifaces.iter().find(|d| d.usage_page() == USAGE_PAGE_ROYUAN))
        } else if vid == VENDOR_ID_COMPX_A || vid == VENDOR_ID_COMPX_B {
            ifaces
                .iter()
                .find(|d| d.interface_number() == 2 && !is_standard_page(d.usage_page()))
                .or_else(|| ifaces.iter().find(|d| d.usage_page() >= 0xFF00))
                .or_else(|| ifaces.iter().find(|d| d.interface_number() == 2))
        } else {
            ifaces
                .iter()
                .find(|d| d.usage_page() == USAGE_PAGE_FEATURE)
                .or_else(|| ifaces.iter().find(|d| !is_standard_page(d.usage_page()) && d.usage_page() != USAGE_PAGE_MONITOR))
        };
        let Some(feature) = feature else { continue };
        let monitor = if vid == VENDOR_ID {
            ifaces.iter().find(|d| d.usage_page() == USAGE_PAGE_MONITOR)
        } else {
            None
        };
        let product = feature.product_string().map(str::to_owned);
        let Some((link, model)) = classify_usb(vid, pid, product.as_deref()) else { continue };
        out.push(Candidate {
            link,
            product_id: pid,
            model,
            product,
            serial: feature.serial_number().map(str::to_owned),
            path: feature.path().to_string_lossy().into_owned(),
            feature_path: feature.path().to_owned(),
            monitor_path: monitor.map(|m| m.path().to_owned()),
        });
    }
    out.sort_by_key(|c| c.link as u8);
    out
}

/// OS error for a STALLed USB control transfer: `ERROR_GEN_FAILURE` on
/// Windows, `EPIPE` on Linux hidraw.
#[cfg(windows)]
const OS_ERROR_STALL: i32 = 31;
#[cfg(not(windows))]
const OS_ERROR_STALL: i32 = 32;
const STALL_ATTEMPTS: u32 = 5;
const STALL_BACKOFF: Duration = Duration::from_millis(50);

fn is_stall(e: &hidapi::HidError) -> bool {
    matches!(e, hidapi::HidError::IoError { error } if error.raw_os_error() == Some(OS_ERROR_STALL))
}

/// The 2.4 GHz receiver transiently STALLs feature requests (observed on
/// Windows: the first SET_FEATURE after a GET_FEATURE fails with os error 31,
/// an immediate retry succeeds). Retry such stalls a few times.
fn retry_stall<T>(mut op: impl FnMut() -> hidapi::HidResult<T>) -> hidapi::HidResult<T> {
    let mut attempt = 1;
    loop {
        match op() {
            Err(e) if is_stall(&e) && attempt < STALL_ATTEMPTS => {
                log::debug!("feature request stalled (attempt {attempt}), retrying");
                attempt += 1;
                thread::sleep(STALL_BACKOFF);
            }
            r => return r,
        }
    }
}

#[derive(Default)]
pub(crate) struct AckState {
    /// (report id, ok) of the last ACK received.
    last: Option<(u8, bool)>,
}

pub(crate) type Ack = Arc<(Mutex<AckState>, Condvar)>;

pub(crate) fn new_ack() -> Ack {
    Arc::new((Mutex::new(AckState::default()), Condvar::new()))
}

pub(crate) fn ack_clear(ack: &Ack) {
    ack.0.lock().unwrap().last = None;
}

pub(crate) fn ack_note(ack: &Ack, msg: &MonitorMsg) {
    if let MonitorMsg::Event { event: DeviceEvent::Ack { ok, report }, .. } = msg {
        let (l, cv) = &**ack;
        l.lock().unwrap().last = Some((*report, *ok));
        cv.notify_all();
    }
}

pub(crate) fn ack_wait(ack: &Ack, report: u8, timeout: Duration) -> Option<bool> {
    let (lock, cv) = &**ack;
    let deadline = Instant::now() + timeout;
    let mut st = lock.lock().unwrap();
    loop {
        if let Some((id, ok)) = st.last {
            if id == report {
                return Some(ok);
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        st = cv.wait_timeout(st, deadline - now).unwrap().0;
    }
}

pub(crate) fn send_with_ack_retry(
    mut write: impl FnMut() -> Result<()>,
    report: u8,
    ack: &Ack,
    attempts: u32,
    timeout: Duration,
) -> Result<()> {
    for _ in 0..attempts {
        ack_clear(ack);
        write()?;
        match ack_wait(ack, report, timeout) {
            Some(true) => return Ok(()),
            Some(false) => return Err(Error::Rejected(report)),
            None => {}
        }
    }
    Err(Error::NoAck(report))
}

pub trait HidSink {
    fn send_feature(&self, bytes: &[u8]) -> hidapi::HidResult<()>;
    fn get_feature(&self, report_id: u8, len: usize) -> hidapi::HidResult<Vec<u8>>;
}

impl HidSink for hidapi::HidDevice {
    fn send_feature(&self, bytes: &[u8]) -> hidapi::HidResult<()> {
        self.send_feature_report(bytes)
    }

    fn get_feature(&self, report_id: u8, len: usize) -> hidapi::HidResult<Vec<u8>> {
        #[cfg(windows)]
        let cap = len.max(65);
        #[cfg(not(windows))]
        let cap = len;
        let mut buf = vec![0u8; cap];
        buf[0] = report_id;
        let n = self.get_feature_report(&mut buf)?;
        buf.truncate(n.min(len));
        Ok(buf)
    }
}

struct HidapiSink(Mutex<hidapi::HidDevice>);

impl HidSink for HidapiSink {
    fn send_feature(&self, bytes: &[u8]) -> hidapi::HidResult<()> {
        self.0.lock().unwrap().send_feature(bytes)
    }

    fn get_feature(&self, report_id: u8, len: usize) -> hidapi::HidResult<Vec<u8>> {
        self.0.lock().unwrap().get_feature(report_id, len)
    }
}

struct HidChannel<S: HidSink> {
    sink: S,
    ack: Ack,
    ack_enabled: bool,
    link: Link,
    timing: Timing,
}

impl<S: HidSink> HidChannel<S> {
    fn new(sink: S, link: Link, ack: Ack, ack_enabled: bool, timing: Timing) -> Self {
        Self { sink, ack, ack_enabled, link, timing }
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        raw_send_sink(&self.sink, bytes)
    }

    fn get(&self, report_id: u8, len: usize) -> Result<Vec<u8>> {
        let buf = retry_stall(|| self.sink.get_feature(report_id, len))?;
        log::debug!("GET_FEATURE {:02x?}", buf);
        Ok(buf)
    }

    fn clear_ack(&self) {
        ack_clear(&self.ack);
    }

    fn wait_ack(&self, report: u8, timeout: Duration) -> Option<bool> {
        ack_wait(&self.ack, report, timeout)
    }

    fn write_once(&self, pkt: &Packet, wireless: bool) -> Result<()> {
        if matches!(pkt.section, Section::Macro(_)) {
            let gap = if wireless { self.timing.wireless_macro_chunk } else { self.timing.wired_macro_chunk };
            for c in packets::macro_chunks(pkt, wireless) {
                self.write(&c)?;
                thread::sleep(gap);
            }
            Ok(())
        } else {
            self.write(&pkt.bytes)
        }
    }

    fn send(&self, pkt: &Packet) -> Result<()> {
        let id = pkt.report_id();
        let t = self.timing;
        if !self.ack_enabled {
            self.write_once(pkt, self.link == Link::Dongle)?;
            thread::sleep(t.wired_ack_wait);
            return Ok(());
        }
        match self.link {
            Link::Wired => {
                let sent = Instant::now();
                self.clear_ack();
                self.write_once(pkt, false)?;
                let res = self.wait_ack(id, t.wired_ack_wait);
                thread::sleep(t.wired_ack_wait.saturating_sub(sent.elapsed()));
                match res {
                    Some(false) => Err(Error::Rejected(id)),
                    _ => Ok(()),
                }
            }
            _ => {
                self.clear_ack();
                for attempt in 0..t.wireless_attempts {
                    log::debug!("wireless send 0x{id:02x} attempt {}", attempt + 1);
                    self.write_once(pkt, true)?;
                    match self.wait_ack(id, t.wireless_ack_wait) {
                        Some(true) => return Ok(()),
                        Some(false) => return Err(Error::Rejected(id)),
                        None => {}
                    }
                }
                Err(Error::NoAck(id))
            }
        }
    }

    fn read_report(&self, report_id: u8, param: u8) -> Result<Vec<u8>> {
        self.write(&packets::read_request(report_id, param))?;
        thread::sleep(self.timing.read_settle);
        let grant = self.get(packets::READ_REQUEST_ID, 8)?;
        if grant.get(1) != Some(&1) {
            return Err(Error::ReadDenied(report_id));
        }
        let len = packets::read_len(report_id);
        self.get(report_id, len)
    }
}

pub struct HidDevice {
    pub info: Candidate,
    channel: HidChannel<HidapiSink>,
    stop: Arc<AtomicBool>,
    monitor: Option<JoinHandle<()>>,
}

impl HidDevice {
    pub fn open(api: &HidApi, c: &Candidate, on_msg: Callback) -> Result<Self> {
        let feature = api.open_path(&c.feature_path)?;
        let ack: Ack = Arc::new((Mutex::new(AckState::default()), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let monitor = match &c.monitor_path {
            Some(p) => {
                let dev = api.open_path(p)?;
                let (ack, stop) = (ack.clone(), stop.clone());
                Some(
                    thread::Builder::new()
                        .name("x6-monitor".into())
                        .spawn(move || monitor_loop(dev, ack, stop, on_msg))
                        .expect("spawn monitor"),
                )
            }
            None => {
                log::warn!("no status interface (usage page 0x0A); events and ACKs disabled");
                None
            }
        };
        let channel = HidChannel::new(
            HidapiSink(Mutex::new(feature)),
            c.link,
            ack,
            monitor.is_some(),
            Timing::default(),
        );

        Ok(Self { info: c.clone(), channel, stop, monitor })
    }

    pub fn timing(&self) -> Timing {
        self.channel.timing
    }

    pub fn send(&self, pkt: &Packet) -> Result<()> {
        self.channel.send(pkt)
    }

    pub fn read_report(&self, report_id: u8, param: u8) -> Result<Vec<u8>> {
        self.channel.read_report(report_id, param)
    }

    pub fn read_profile(&self, base: &Profile) -> Result<Profile> {
        self.read_profile_for(base, self.info.model.unwrap_or(MouseModel::X6))
    }

    pub fn read_profile_for(&self, base: &Profile, model: MouseModel) -> Result<Profile> {
        let mut p = base.clone();
        let gap = Duration::from_millis(400);
        packets::decode_dpi_for(&self.read_report(0x04, 1)?, &mut p, model)?;
        thread::sleep(gap);
        packets::decode_lighting(&self.read_report(0x05, 1)?, &mut p)?;
        thread::sleep(gap);
        packets::decode_polling(&self.read_report(0x06, 1)?, &mut p)?;
        thread::sleep(gap);
        packets::decode_key_map(&self.read_report(0x08, 1)?, &mut p)?;
        let macro_slots: Vec<(usize, u8)> = p
            .buttons
            .iter()
            .enumerate()
            .filter(|(_, b)| b.action.func_id() == x6_protocol::actions::FUNC_MACRO)
            .map(|(i, _)| (i, i as u8 + 1))
            .collect();
        for (slot, param) in macro_slots {
            thread::sleep(gap);
            let bytes = self.read_report(0x09, param)?;
            let name = p.buttons[slot].macro_def.as_ref().map(|m| m.name.clone()).unwrap_or_default();
            let mut m = Macro { name, ..Macro::default() };
            packets::decode_macro_for(&bytes, &mut m, model)?;
            p.buttons[slot].macro_def = Some(m);
        }
        Ok(p)
    }
}

impl Drop for HidDevice {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.monitor.take() {
            let _ = h.join();
        }
    }
}

fn monitor_loop(dev: hidapi::HidDevice, ack: Ack, stop: Arc<AtomicBool>, on_msg: Callback) {
    let mut buf = [0u8; 64];
    while !stop.load(Ordering::SeqCst) {
        match dev.read_timeout(&mut buf, 200) {
            Ok(0) => continue,
            Ok(n) => {
                let msg = MonitorMsg::from_report(&buf[..n]);
                ack_note(&ack, &msg);
                on_msg(msg);
            }
            Err(e) => {
                log::warn!("monitor read failed: {e}");
                on_msg(MonitorMsg::Lost);
                return;
            }
        }
    }
}

fn raw_send_sink<S: HidSink>(sink: &S, bytes: &[u8]) -> Result<()> {
    check_writable(bytes)?;
    let bytes = packets::wire_bytes(bytes);
    log::debug!("SET_FEATURE {:02x?}", bytes);
    retry_stall(|| sink.send_feature(&bytes))?;
    Ok(())
}

fn raw_send(dev: &hidapi::HidDevice, bytes: &[u8]) -> Result<()> {
    raw_send_sink(dev, bytes)
}

fn open_dock(api: &HidApi) -> Result<hidapi::HidDevice> {
    let path = discover_dock(api).ok_or(Error::Disconnected)?;
    Ok(api.open_path(&path)?)
}

pub fn discover_dock(api: &HidApi) -> Option<CString> {
    let ifaces: Vec<&DeviceInfo> = api
        .device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID_ROYUAN && d.product_id() == PID_ROYUAN_DOCK_SCREEN)
        .collect();
    ifaces
        .iter()
        .find(|d| d.usage_page() == USAGE_PAGE_ROYUAN && d.usage() == USAGE_ROYUAN)
        .or_else(|| ifaces.iter().find(|d| d.usage_page() == USAGE_PAGE_ROYUAN))
        .or_else(|| ifaces.iter().find(|d| !is_standard_page(d.usage_page())))
        .map(|d| d.path().to_owned())
}

pub fn sync_dock_clock(api: &HidApi, year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Result<()> {
    let dev = open_dock(api)?;
    let pkt = packets::royuan_dock_clock(year, month, day, hour, minute, second);
    raw_send(&dev, &pkt.bytes)
}

pub fn upload_dock_image(
    api: &HidApi,
    slot: u8,
    width: u16,
    height: u16,
    rgba: &[u8],
    mut progress: impl FnMut(usize, usize),
) -> Result<usize> {
    let dev = open_dock(api)?;
    let encoded = packets::encode_rgb565_column_major(rgba, width, height);
    let hdr = packets::royuan_dock_image_header(slot, 1, 0, encoded.len() as u32, 0, 0, width, height);
    let mut ready = false;
    for _ in 0..10 {
        raw_send(&dev, &hdr.bytes)?;
        let mut resp = vec![0u8; 65];
        resp[0] = 0x00;
        let _ = retry_stall(|| dev.get_feature_report(&mut resp));
        if resp.get(1) == Some(&1) || resp.get(2) == Some(&1) {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if !ready {
        return Err(Error::NoAck(0xA5));
    }
    thread::sleep(Duration::from_millis(100));
    let chunks = packets::royuan_dock_image_chunks(slot, 1, 0, &encoded);
    let total = chunks.len();
    for (i, pkt) in chunks.iter().enumerate() {
        thread::sleep(Duration::from_millis(3));
        raw_send(&dev, &pkt.bytes)?;
        progress(i + 1, total);
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use x6_protocol::{Macro, MacroEvent};

    struct FakeState {
        writes: Vec<(Instant, Vec<u8>)>,
        gets: Vec<(u8, usize)>,
        responses: VecDeque<Option<bool>>,
        get_responses: VecDeque<Vec<u8>>,
        stalls: u32,
    }

    struct FakeSink {
        state: Mutex<FakeState>,
        ack: Ack,
    }

    impl HidSink for FakeSink {
        fn send_feature(&self, bytes: &[u8]) -> hidapi::HidResult<()> {
            let response;
            {
                let mut state = self.state.lock().unwrap();
                state.writes.push((Instant::now(), bytes.to_vec()));
                if state.stalls > 0 {
                    state.stalls -= 1;
                    return Err(hidapi::HidError::IoError {
                        error: std::io::Error::from_raw_os_error(OS_ERROR_STALL),
                    });
                }
                response = state.responses.pop_front();
            }
            if let Some(Some(ok)) = response {
                let (lock, cv) = &*self.ack;
                lock.lock().unwrap().last = Some((bytes[0], ok));
                cv.notify_all();
            }
            Ok(())
        }

        fn get_feature(&self, report_id: u8, len: usize) -> hidapi::HidResult<Vec<u8>> {
            let mut state = self.state.lock().unwrap();
            state.gets.push((report_id, len));
            Ok(state.get_responses.pop_front().unwrap_or_else(|| vec![report_id; len]))
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn test_channel(link: Link, timing: Timing, responses: Vec<Option<bool>>) -> HidChannel<FakeSink> {
        let ack: Ack = Arc::new((Mutex::new(AckState::default()), Condvar::new()));
        let sink = FakeSink {
            state: Mutex::new(FakeState {
                writes: Vec::new(),
                gets: Vec::new(),
                responses: responses.into(),
                get_responses: VecDeque::new(),
                stalls: 0,
            }),
            ack: ack.clone(),
        };
        HidChannel::new(sink, link, ack, true, timing)
    }

    fn keymap_packet() -> Packet {
        packets::key_map(&MouseModel::X1.default_profile())
    }

    #[test]
    fn wired_send_waits_ack_window() {
        let timing = Timing { wired_ack_wait: ms(40), ..Timing::default() };
        let channel = test_channel(Link::Wired, timing, vec![Some(true)]);
        let start = Instant::now();
        channel.send(&keymap_packet()).unwrap();
        assert!(start.elapsed() >= ms(30));
        let state = channel.sink.state.lock().unwrap();
        assert_eq!(state.writes.len(), 1);
        assert_eq!(state.writes[0].1.len(), packets::descriptor_len(0x08).unwrap());
        assert_eq!(state.writes[0].1[0], 0x08);
    }

    #[test]
    fn wired_rejects_and_never_retries() {
        let timing = Timing { wired_ack_wait: ms(5), ..Timing::default() };
        let channel = test_channel(Link::Wired, timing, vec![Some(false)]);
        assert!(matches!(channel.send(&keymap_packet()), Err(Error::Rejected(0x08))));
        assert_eq!(channel.sink.state.lock().unwrap().writes.len(), 1);
    }

    #[test]
    fn wireless_retry_outcomes() {
        enum Outcome {
            Ok,
            Rejected(u8),
            NoAck(u8),
        }
        let cases = [
            (vec![None, Some(true)], 2, Outcome::Ok),
            (vec![Some(false)], 1, Outcome::Rejected(0x08)),
            (vec![None, None, None], 3, Outcome::NoAck(0x08)),
        ];
        for (responses, writes, outcome) in cases {
            let timing = Timing {
                wireless_ack_wait: ms(5),
                wireless_attempts: 3,
                ..Timing::default()
            };
            let channel = test_channel(Link::Dongle, timing, responses.clone());
            let result = channel.send(&keymap_packet());
            assert_eq!(channel.sink.state.lock().unwrap().writes.len(), writes);
            match outcome {
                Outcome::Ok => assert!(result.is_ok()),
                Outcome::Rejected(id) => assert!(matches!(result, Err(Error::Rejected(report)) if report == id)),
                Outcome::NoAck(id) => assert!(matches!(result, Err(Error::NoAck(report)) if report == id)),
            }
        }
    }

    #[test]
    fn macro_chunk_framing_and_spacing_per_link() {
        let macro_def = Macro {
            name: "m".into(),
            loops: 1,
            repeat_mode: 0,
            kind: 2,
            events: vec![
                MacroEvent { code: 4, down: true, delay_ms: 10 },
                MacroEvent { code: 4, down: false, delay_ms: 10 },
            ],
        };
        let packet = packets::macro_report(2, &macro_def);
        let cases = [
            (Link::Wired, Timing { wired_macro_chunk: ms(15), wired_ack_wait: ms(20), ..Timing::default() }, [0x40, 0x40, 0x40]),
            (Link::Dongle, Timing { wireless_macro_chunk: ms(15), wireless_ack_wait: ms(20), ..Timing::default() }, [0x40, 0x40, 0x0c]),
        ];
        for (link, timing, length_bytes) in cases {
            let channel = test_channel(link, timing, vec![Some(true)]);
            channel.send(&packet).unwrap();
            let state = channel.sink.state.lock().unwrap();
            assert_eq!(state.writes.len(), 3);
            for (i, (_, bytes)) in state.writes.iter().enumerate() {
                assert_eq!(bytes.len(), 64);
                assert_eq!(&bytes[..4], &[0x09, length_bytes[i], 0x03, i as u8]);
            }
            for pair in state.writes.windows(2) {
                assert!(pair[1].0.duration_since(pair[0].0) >= ms(12));
            }
        }
    }

    #[test]
    fn guard_blocks_before_sink() {
        for id in [0x10, 0x0b, 0x99] {
            let channel = test_channel(Link::Wired, Timing::default(), vec![Some(true)]);
            let packet = Packet { section: Section::KeyMap, bytes: vec![id, 0, 0] };
            assert!(matches!(channel.send(&packet), Err(Error::Forbidden(report)) if report == id));
            assert!(channel.sink.state.lock().unwrap().writes.is_empty());
        }
    }

    #[test]
    fn stall_is_retried_before_sink_error() {
        let timing = Timing { wired_ack_wait: ms(1), ..Timing::default() };
        let channel = test_channel(Link::Wired, timing, vec![Some(true)]);
        channel.sink.state.lock().unwrap().stalls = 1;
        channel.send(&keymap_packet()).unwrap();
        assert_eq!(channel.sink.state.lock().unwrap().writes.len(), 2);
    }

    #[test]
    fn read_report_reads_full_macro() {
        let channel = test_channel(Link::Wired, Timing { read_settle: Duration::ZERO, ..Timing::default() }, Vec::new());
        let macro_bytes = packets::macro_report(5, &Macro::default()).bytes;
        {
            let mut state = channel.sink.state.lock().unwrap();
            state.get_responses.push_back(vec![0xA0, 1, 0, 0, 0, 0, 0, 0]);
            state.get_responses.push_back(macro_bytes.clone());
        }
        let result = channel.read_report(0x09, 6).unwrap();
        let state = channel.sink.state.lock().unwrap();
        assert_eq!(state.gets, vec![(0xA0, 8), (0x09, 131)]);
        assert_eq!(result, macro_bytes);
    }

    #[test]
    fn ack_retry_is_table_driven() {
        enum Want {
            Ok,
            Rejected(u8),
            NoAck(u8),
        }
        let cases = [
            ("success_after_retry", 2, 3, Some((0x09, true)), Want::Ok),
            ("rejected", 1, 3, Some((0x09, false)), Want::Rejected(0x09)),
            ("no_ack", 2, 2, None, Want::NoAck(0x09)),
            ("wrong_report_ignored", 1, 1, Some((0x08, true)), Want::NoAck(0x09)),
        ];
        for (name, expected_writes, attempts, response, want) in cases {
            let ack = new_ack();
            let writes = Arc::new(Mutex::new(0u32));
            let writes_for_write = writes.clone();
            let ack_for_ack = ack.clone();
            let result = send_with_ack_retry(
                move || {
                    let mut w = writes_for_write.lock().unwrap();
                    *w += 1;
                    if *w >= expected_writes {
                        if let Some((report, ok)) = response {
                            let ack = ack_for_ack.clone();
                            thread::spawn(move || {
                                thread::sleep(Duration::from_millis(5));
                                ack_note(
                                    &ack,
                                    &MonitorMsg::Event { device_id: 0, event: DeviceEvent::Ack { ok, report } },
                                );
                            });
                        }
                    }
                    Ok(())
                },
                0x09,
                &ack,
                attempts,
                Duration::from_millis(20),
            );
            let passed = match (result, &want) {
                (Ok(()), Want::Ok) => true,
                (Err(Error::Rejected(r)), Want::Rejected(expected)) => r == *expected,
                (Err(Error::NoAck(r)), Want::NoAck(expected)) => r == *expected,
                _ => false,
            };
            assert!(passed, "{name}");
            if matches!(want, Want::Ok | Want::NoAck(_)) {
                assert_eq!(*writes.lock().unwrap(), expected_writes.min(attempts), "{name}");
            }
        }
    }

    #[test]
    fn read_report_handshake() {
        let cases = [(vec![0xa0, 1, 0, 0, 0, 0, 0, 0], true), (vec![0xa0, 0, 0, 0, 0, 0, 0, 0], false)];
        for (grant, granted) in cases {
            let channel = test_channel(Link::Wired, Timing { read_settle: Duration::ZERO, ..Timing::default() }, Vec::new());
            {
                let mut state = channel.sink.state.lock().unwrap();
                state.get_responses.push_back(grant);
                state.get_responses.push_back(vec![0x08; 59]);
            }
            let result = channel.read_report(0x08, 1);
            let state = channel.sink.state.lock().unwrap();
            assert_eq!(state.writes.len(), 1);
            assert_eq!(state.writes[0].1[0], 0xa0);
            if granted {
                assert_eq!(state.gets, vec![(0xa0, 8), (0x08, 59)]);
                assert_eq!(result.unwrap()[0], 0x08);
            } else {
                assert!(matches!(result, Err(Error::ReadDenied(0x08))));
            }
        }
    }
}
