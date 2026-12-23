//! Bluetooth LE transport.
//!
//! Original (`sub_405880`): enumerate GUID_BLUETOOTHLE_DEVICE_INTERFACE
//! (6e3bb679-4372-40c8-9eaa-4509df260cd8), walk every GATT service, pick the
//! characteristic with 16-bit UUID 0xFEE3 and write the whole logical report
//! (e.g. 56 bytes for 0x04, 131 for a macro) inside a reliable-write
//! transaction. Status notifications come from 0xFEE4 as
//! `<device_id> <event> <p1> <p2>` (no report id; X1 also sends ACKs here).
//!
//! Only peripherals the OS already has *connected* are considered, so this
//! never connects to foreign devices. Pair/connect the mouse in the system
//! Bluetooth settings first.

use std::time::Duration;

use btleplug::api::{bleuuid::uuid_from_u16, Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use tokio::runtime::Runtime;
use x6_protocol::packets::Packet;

use crate::hid::{ack_note, new_ack, send_with_ack_retry, Ack};
use crate::{check_writable, Callback, Error, MonitorMsg, Result};

pub const WRITE_CHAR: u16 = 0xFEE3;
pub const NOTIFY_CHAR: u16 = 0xFEE4;

const ACK_TIMEOUT: Duration = Duration::from_millis(500);
const ACK_ATTEMPTS: u32 = 3;
const WRITE_SPACING: Duration = Duration::from_millis(300);

fn ble_err(e: impl std::fmt::Display) -> Error {
    Error::Ble(e.to_string())
}

pub struct BleDevice {
    rt: Runtime,
    peripheral: Peripheral,
    write_char: Characteristic,
    ack: Ack,
    ack_enabled: bool,
    pub name: String,
    pub address: String,
}

/// Look for a connected peripheral exposing 0xFEE3. Blocking.
pub fn discover(on_msg: Callback) -> Result<Option<BleDevice>> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(ble_err)?;
    let found = rt.block_on(async {
        let manager = Manager::new().await.map_err(ble_err)?;
        for adapter in manager.adapters().await.map_err(ble_err)? {
            // A short scan populates the peripheral list on some backends.
            let _ = adapter.start_scan(ScanFilter::default()).await;
            tokio::time::sleep(Duration::from_millis(800)).await;
            let _ = adapter.stop_scan().await;
            for p in adapter.peripherals().await.map_err(ble_err)? {
                if !p.is_connected().await.unwrap_or(false) {
                    continue;
                }
                if p.discover_services().await.is_err() {
                    continue;
                }
                let chars = p.characteristics();
                let w = chars.iter().find(|c| c.uuid == uuid_from_u16(WRITE_CHAR)).cloned();
                let n = chars.iter().find(|c| c.uuid == uuid_from_u16(NOTIFY_CHAR)).cloned();
                if let Some(w) = w {
                    let props = p.properties().await.ok().flatten();
                    let name = props.as_ref().and_then(|p| p.local_name.clone()).unwrap_or_else(|| "Attack Shark (BLE)".into());
                    return Ok::<_, Error>(Some((p, w, n, name)));
                }
            }
        }
        Ok(None)
    })?;

    let Some((peripheral, write_char, notify_char, name)) = found else { return Ok(None) };
    let address = peripheral.address().to_string();
    let ack = new_ack();
    let ack_enabled = match &notify_char {
        Some(n) => rt.block_on(peripheral.subscribe(n)).is_ok(),
        None => false,
    };

    if ack_enabled {
        let n = notify_char.unwrap();
        let p = peripheral.clone();
        let ack_for_notify = ack.clone();
        rt.spawn(async move {
            let Ok(mut stream) = p.notifications().await else {
                on_msg(MonitorMsg::Lost);
                return;
            };
            while let Some(v) = stream.next().await {
                if v.uuid != n.uuid {
                    continue;
                }
                let mut report = vec![x6_protocol::INPUT_REPORT_ID];
                report.extend_from_slice(&v.value);
                report.resize(5, 0);
                let msg = MonitorMsg::from_report(&report);
                ack_note(&ack_for_notify, &msg);
                on_msg(msg);
            }
            on_msg(MonitorMsg::Lost);
        });
    }

    Ok(Some(BleDevice { rt, peripheral, write_char, ack, ack_enabled, name, address }))
}

impl BleDevice {
    pub fn is_connected(&self) -> bool {
        self.rt.block_on(self.peripheral.is_connected()).unwrap_or(false)
    }

    /// Write the full logical report, waiting for the FEE4 ACK when notifications are available.
    pub fn send(&self, pkt: &Packet) -> Result<()> {
        check_writable(&pkt.bytes)?;
        let id = pkt.report_id();
        let write = || {
            log::debug!("BLE write {:02x?}", pkt.bytes);
            self.rt
                .block_on(self.peripheral.write(&self.write_char, &pkt.bytes, WriteType::WithResponse))
                .map_err(ble_err)?;
            Ok(())
        };
        if self.ack_enabled {
            send_with_ack_retry(write, id, &self.ack, ACK_ATTEMPTS, ACK_TIMEOUT)?;
        } else {
            write()?;
        }
        std::thread::sleep(WRITE_SPACING);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{check_writable, Error};

    #[test]
    fn ble_write_guard_matches_shared_allowlist() {
        for id in [0x04, 0x05, 0x08, 0x09, 0x0C] {
            assert!(check_writable(&[id, 0, 0]).is_ok());
        }
        for id in [0x10, 0x0B, 0x13] {
            assert!(matches!(check_writable(&[id]), Err(Error::Forbidden(x)) if x == id));
        }
    }
}
