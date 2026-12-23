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
    DeviceEvent, MouseModel, Profile, PID_DONGLE, PID_ROYUAN_DOCK_SCREEN, USAGE_PAGE_FEATURE, USAGE_PAGE_MONITOR,
    USAGE_PAGE_ROYUAN, USAGE_ROYUAN, VENDOR_ID, VENDOR_ID_COMPX_A, VENDOR_ID_COMPX_B, VENDOR_ID_ROYUAN,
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
struct AckState {
    /// (report id, ok) of the last ACK received.
    last: Option<(u8, bool)>,
}

type Ack = Arc<(Mutex<AckState>, Condvar)>;

pub struct HidDevice {
    pub info: Candidate,
    feature: Mutex<hidapi::HidDevice>,
    ack: Ack,
    stop: Arc<AtomicBool>,
    monitor: Option<JoinHandle<()>>,
    pub timing: Timing,
}

impl HidDevice {
    /// Open the configuration interface and start the status listener.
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

        Ok(Self { info: c.clone(), feature: Mutex::new(feature), ack, stop, monitor, timing: Timing::default() })
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        let dev = self.feature.lock().unwrap();
        raw_send(&dev, bytes)
    }

    fn get(&self, report_id: u8, len: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        buf[0] = report_id;
        let dev = self.feature.lock().unwrap();
        let n = retry_stall(|| dev.get_feature_report(&mut buf))?;
        buf.truncate(n);
        log::debug!("GET_FEATURE {:02x?}", buf);
        Ok(buf)
    }

    fn clear_ack(&self) {
        self.ack.0.lock().unwrap().last = None;
    }

    /// Wait for the ACK of `report`. Returns Some(ok) or None on timeout.
    fn wait_ack(&self, report: u8, timeout: Duration) -> Option<bool> {
        let (lock, cv) = &*self.ack;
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

    /// Send one logical report using the strategy for the current link.
    pub fn send(&self, pkt: &Packet) -> Result<()> {
        let id = pkt.report_id();
        let t = self.timing;
        if self.monitor.is_none() {
            self.write_once(pkt, self.info.link == Link::Dongle)?;
            thread::sleep(t.wired_ack_wait);
            return Ok(());
        }
        match self.info.link {
            Link::Wired => {
                let sent = Instant::now();
                self.clear_ack();
                self.write_once(pkt, false)?;
                let res = self.wait_ack(id, t.wired_ack_wait);
                thread::sleep(t.wired_ack_wait.saturating_sub(sent.elapsed()));
                match res {
                    Some(false) => Err(Error::Rejected(id)),
                    _ => Ok(()), // the cable path never retried in the original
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

    /// EXPERIMENTAL read handshake: SET_FEATURE `a0 <id> <len> 00 <param>`,
    /// wait, GET_FEATURE a0 (byte 1 == 1 -> granted), GET_FEATURE <id>.
    pub fn read_report(&self, report_id: u8, param: u8) -> Result<Vec<u8>> {
        self.write(&packets::read_request(report_id, param))?;
        thread::sleep(self.timing.read_settle);
        let grant = self.get(packets::READ_REQUEST_ID, 8)?;
        if grant.get(1) != Some(&1) {
            return Err(Error::ReadDenied(report_id));
        }
        let len = packets::descriptor_len(report_id).unwrap_or(64);
        self.get(report_id, len)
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
                if let MonitorMsg::Event { event: DeviceEvent::Ack { ok, report }, .. } = &msg {
                    let (l, cv) = &*ack;
                    l.lock().unwrap().last = Some((*report, *ok));
                    cv.notify_all();
                }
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

fn raw_send(dev: &hidapi::HidDevice, bytes: &[u8]) -> Result<()> {
    check_writable(bytes)?;
    let bytes = packets::wire_bytes(bytes);
    log::debug!("SET_FEATURE {:02x?}", bytes);
    retry_stall(|| dev.send_feature_report(&bytes))?;
    Ok(())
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
