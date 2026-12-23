//! Transports for the Attack Shark X6.
//!
//! * [`hid`]: USB HID feature reports (cable PID 0xFA61, 2.4 GHz dongle PID
//!   0xFA60), via hidapi (Linux hidraw / Windows HID). Behaviour mirrors the
//!   original `hiddriver_*.dll` + send routine 0x413940.
//! * [`ble`] (feature `ble`): Bluetooth LE GATT, the 131/56/.. byte logical
//!   report is written to characteristic 0xFEE3, status arrives on 0xFEE4
//!   (original routine 0x405880).
//!
//! [`Device`] hides the difference.

pub mod hid;
#[cfg(feature = "ble")]
pub mod ble;

use serde::Serialize;
use x6_protocol::events::StatusReport;
use x6_protocol::packets::{self, Packet};
use x6_protocol::{MouseModel, Profile};

pub use hid::{discover, discover_dock, sync_dock_clock, upload_dock_image, Candidate, HidDevice as X6HidDevice, Timing};
pub use hidapi;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HID error: {0}")]
    Hid(#[from] hidapi::HidError),
    #[error("no configuration interface found for this device")]
    NoFeatureInterface,
    #[error("the receiver did not acknowledge report 0x{0:02x} (is the mouse awake?)")]
    NoAck(u8),
    #[error("the mouse rejected report 0x{0:02x}")]
    Rejected(u8),
    #[error("refusing to write report 0x{0:02x}: not in the allow-list (0x10 = bootloader, 0x0B = unpair)")]
    Forbidden(u8),
    #[error("read-back of report 0x{0:02x} was not granted by the device")]
    ReadDenied(u8),
    #[error(transparent)]
    Decode(#[from] packets::DecodeError),
    #[error("Bluetooth error: {0}")]
    Ble(String),
    #[error("operation not supported over {0:?}")]
    Unsupported(Link),
    #[error("device disconnected")]
    Disconnected,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Wired,
    Dongle,
    Ble,
}

/// Messages produced by the status listeners.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MonitorMsg {
    Event { device_id: u8, event: x6_protocol::DeviceEvent },
    Raw { bytes: Vec<u8> },
    Lost,
}

impl MonitorMsg {
    pub(crate) fn from_report(report: &[u8]) -> Self {
        match StatusReport::parse(report) {
            Some(r) => Self::Event { device_id: r.device_id, event: r.event },
            None => Self::Raw { bytes: report.to_vec() },
        }
    }
}

pub type Callback = Box<dyn Fn(MonitorMsg) + Send + Sync + 'static>;

pub(crate) fn check_writable(bytes: &[u8]) -> Result<()> {
    packets::check_writable(bytes).map_err(Error::Forbidden)
}

/// A connected mouse, whatever the transport.
pub enum Device {
    Hid(hid::HidDevice),
    #[cfg(feature = "ble")]
    Ble(ble::BleDevice),
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub link: Link,
    pub model: Option<MouseModel>,
    pub product: Option<String>,
    pub path: String,
}

impl Device {
    pub fn info(&self) -> DeviceInfo {
        match self {
            Self::Hid(d) => DeviceInfo {
                link: d.info.link,
                model: d.info.model,
                product: d.info.product.clone(),
                path: d.info.path.clone(),
            },
            #[cfg(feature = "ble")]
            Self::Ble(d) => DeviceInfo {
                link: Link::Ble,
                model: MouseModel::from_ble_name(&d.name),
                product: Some(d.name.clone()),
                path: d.address.clone(),
            },
        }
    }

    pub fn link(&self) -> Link {
        self.info().link
    }

    pub fn send(&self, pkt: &Packet) -> Result<()> {
        match self {
            Self::Hid(d) => d.send(pkt),
            #[cfg(feature = "ble")]
            Self::Ble(d) => d.send(pkt),
        }
    }

    pub fn send_all(&self, pkts: &[Packet], mut progress: impl FnMut(usize, usize)) -> Result<()> {
        for (i, p) in pkts.iter().enumerate() {
            self.send(p)?;
            progress(i + 1, pkts.len());
        }
        Ok(())
    }

    pub fn packets_for(&self, p: &Profile, full: bool, last: Option<&Profile>) -> Vec<Packet> {
        self.packets_for_model(p, self.info().model.unwrap_or(MouseModel::X6), full, last)
    }

    pub fn packets_for_model(&self, p: &Profile, model: MouseModel, full: bool, last: Option<&Profile>) -> Vec<Packet> {
        let mut p = p.clone();
        let mut last = last.cloned();
        if self.link() == Link::Ble {
            p.lighting.mode = p.ble_light_mode.min(5);
            if let Some(l) = last.as_mut() {
                l.lighting.mode = l.ble_light_mode.min(5);
            }
        }
        let mut v = match (&last, full) {
            (Some(old), false) => packets::diff_for(old, &p, model),
            _ => packets::full_profile_for(&p, model, true),
        };
        if self.link() == Link::Ble {
            v.retain(|k| k.report_id() != 0x06);
        }
        v
    }

    pub fn read_profile(&self, base: &Profile) -> Result<Profile> {
        self.read_profile_for(base, self.info().model.unwrap_or(MouseModel::X6))
    }

    pub fn read_profile_for(&self, base: &Profile, model: MouseModel) -> Result<Profile> {
        match self {
            Self::Hid(d) => d.read_profile_for(base, model),
            #[cfg(feature = "ble")]
            Self::Ble(_) => Err(Error::Unsupported(Link::Ble)),
        }
    }
}
