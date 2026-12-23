//! Command-line tool to exercise the protocol without the GUI.
//!
//!   x6ctl list                      enumerate USB devices / HID collections
//!   x6ctl ble                       look for the mouse connected over Bluetooth LE
//!   x6ctl packets [profile.json]    print the reports a profile encodes to (offline)
//!   x6ctl default-profile           print the factory profile as JSON
//!   x6ctl catalog                   print button actions / keys / light modes as JSON
//!   x6ctl apply <profile.json>      push a profile to the mouse
//!   x6ctl --dry-run apply <file>    print the reports without opening a device
//!   x6ctl --json <command>          machine-readable output where supported
//!   x6ctl reset                     restore factory settings (0x0C + default profile)
//!   x6ctl read                      EXPERIMENTAL: read settings back (may stall the receiver)
//!   x6ctl monitor                   print status events (Ctrl+C to quit)

use std::process::ExitCode;
use std::time::Duration;

use x6_hid::{discover, hidapi::HidApi, Device, X6HidDevice};
use x6_protocol::{packets, MouseModel, Packet, Profile, MODEL_SPECS};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}

macro_rules! outln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(e) = writeln!(std::io::stdout(), $($arg)*) {
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(e.to_string());
        }
    }};
}

fn load_profile(path: Option<&String>, model: MouseModel) -> Result<Profile, String> {
    match path {
        None => Ok(model.default_profile()),
        Some(p) => {
            let s = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
            let prof: Profile = serde_json::from_str(&s).map_err(|e| format!("{p}: {e}"))?;
            prof.validate_for(model).map_err(|e| e.to_string())?;
            Ok(prof)
        }
    }
}

fn packet_value(pkt: &Packet) -> serde_json::Value {
    serde_json::json!({
        "section": pkt.section,
        "bytes": hex(&pkt.bytes),
        "wire": hex(&packets::wire_bytes(&pkt.bytes)),
    })
}

fn print_packets(pkts: &[Packet], model: MouseModel, json: bool) -> Result<(), String> {
    if json {
        let v = serde_json::json!({
            "model": model,
            "packets": pkts.iter().map(packet_value).collect::<Vec<_>>(),
        });
        outln!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for pkt in pkts {
            outln!("{:?}\n  {}", pkt.section, hex(&packets::wire_bytes(&pkt.bytes)));
        }
    }
    Ok(())
}

fn printer() -> x6_hid::Callback {
    Box::new(|m| eprintln!("{}", serde_json::to_string(&m).unwrap()))
}

fn open() -> Result<Device, String> {
    let api = HidApi::new().map_err(|e| e.to_string())?;
    if let Some(c) = discover(&api).into_iter().next() {
        eprintln!("using {:?} device at {}", c.link, c.path);
        return X6HidDevice::open(&api, &c, printer()).map(Device::Hid).map_err(|e| e.to_string());
    }
    #[cfg(feature = "ble")]
    if let Some(d) = x6_hid::ble::discover(printer()).map_err(|e| e.to_string())? {
        eprintln!("using BLE device {} ({})", d.name, d.address);
        return Ok(Device::Ble(d));
    }
    let usb_hint = if cfg!(target_os = "linux") {
        "check the udev rule"
    } else {
        "reconnect the cable or receiver"
    };
    Err(format!("no Attack Shark mouse found (USB: {usb_hint}; BLE: connect it in system settings)"))
}

fn run(args: &[String]) -> Result<(), String> {
    let mut model = MouseModel::X6;
    let mut dry_run = false;
    let mut json = false;
    let mut filtered: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--model" => {
                let val = args.get(i + 1).ok_or("missing value for --model")?;
                model = MouseModel::from_cli_str(val)
                    .ok_or_else(|| format!("unknown model '{val}' (use x6, x11, x1, x11pro, x11se)"))?;
                i += 2;
            }
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            _ => {
                filtered.push(args[i].clone());
                i += 1;
            }
        }
    }
    let args = &filtered;
    if dry_run && !matches!(args.first().map(String::as_str), Some("apply" | "reset")) {
        return Err("--dry-run is only supported for apply and reset".into());
    }
    match args.first().map(String::as_str) {
        Some("list") => {
            let api = HidApi::new().map_err(|e| e.to_string())?;
            let entries: Vec<_> = api
                .device_list()
                .filter(|d| MouseModel::is_supported_vendor(d.vendor_id()))
                .collect();
            let candidates = discover(&api);
            if json {
                let hid: Vec<_> = entries
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "vendor_id": d.vendor_id(),
                            "product_id": d.product_id(),
                            "interface": d.interface_number(),
                            "usage_page": d.usage_page(),
                            "usage": d.usage(),
                            "path": d.path().to_string_lossy(),
                        })
                    })
                    .collect();
                let v = serde_json::json!({"devices": hid, "candidates": candidates});
                outln!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else {
                for d in entries {
                    outln!(
                        "{:04x}:{:04x} iface={} usage_page=0x{:04x} usage=0x{:04x} {}",
                        d.vendor_id(),
                        d.product_id(),
                        d.interface_number(),
                        d.usage_page(),
                        d.usage(),
                        d.path().to_string_lossy()
                    );
                }
                for c in candidates {
                    outln!("-> {}", serde_json::to_string(&c).unwrap());
                }
            }
            Ok(())
        }
        #[cfg(feature = "ble")]
        Some("ble") => match x6_hid::ble::discover(printer()).map_err(|e| e.to_string())? {
            Some(d) => {
                if json {
                    let v = serde_json::json!({"found": true, "name": d.name, "address": d.address});
                    outln!("{}", serde_json::to_string_pretty(&v).unwrap());
                } else {
                    outln!("found {} at {}", d.name, d.address);
                }
                Ok(())
            }
            None => {
                if json {
                    outln!("{}", serde_json::json!({"found": false}));
                    Ok(())
                } else {
                    Err("no connected BLE peripheral exposes characteristic 0xFEE3".into())
                }
            }
        },
        Some("default-profile") => {
            outln!("{}", serde_json::to_string_pretty(&model.default_profile()).unwrap());
            Ok(())
        }
        Some("catalog") => {
            let v = serde_json::json!({
                "actions": x6_protocol::ACTION_CATALOG,
                "keys": x6_protocol::keys::KEYS,
                "mouse_codes": x6_protocol::keys::MOUSE_CODES,
                "light_modes": x6_protocol::LIGHT_MODES,
                "physical_buttons": model.spec().physical_buttons,
                "models": MODEL_SPECS,
            });
            outln!("{}", serde_json::to_string_pretty(&v).unwrap());
            Ok(())
        }
        Some("packets") => {
            let p = load_profile(args.get(1), model)?;
            print_packets(&packets::full_profile_for(&p, model, true), model, json)
        }
        Some("apply") => {
            if dry_run {
                let path = args.get(1).ok_or("usage: x6ctl apply <profile.json>")?;
                let p = load_profile(Some(path), model)?;
                return print_packets(&packets::full_profile_for(&p, model, true), model, json);
            }
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let path = args.get(1).ok_or("usage: x6ctl apply <profile.json>")?;
            let p = load_profile(Some(path), effective)?;
            let pkts = dev.packets_for_model(&p, effective, true, None);
            dev.send_all(&pkts, |d, t| eprintln!("[{d}/{t}]")).map_err(|e| e.to_string())?;
            if json {
                let v = serde_json::json!({
                    "ok": true,
                    "model": effective,
                    "device": dev.info(),
                    "sent": pkts.len(),
                });
                outln!("{}", serde_json::to_string_pretty(&v).unwrap());
            }
            Ok(())
        }
        Some("reset") => {
            if dry_run {
                let p = model.default_profile();
                return print_packets(&packets::full_profile_for(&p, model, true), model, json);
            }
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let pkts = dev.packets_for_model(&effective.default_profile(), effective, true, None);
            dev.send_all(&pkts, |d, t| eprintln!("[{d}/{t}]")).map_err(|e| e.to_string())?;
            if json {
                let v = serde_json::json!({
                    "ok": true,
                    "model": effective,
                    "device": dev.info(),
                    "sent": pkts.len(),
                });
                outln!("{}", serde_json::to_string_pretty(&v).unwrap());
            }
            Ok(())
        }
        Some("read") => {
            if dry_run {
                return Err("--dry-run is only supported for apply and reset".into());
            }
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let p = dev.read_profile_for(&effective.default_profile(), effective).map_err(|e| e.to_string())?;
            if json {
                outln!("{}", serde_json::to_string(&p).map_err(|e| e.to_string())?);
            } else {
                outln!("{}", serde_json::to_string_pretty(&p).unwrap());
            }
            Ok(())
        }
        Some("monitor") => {
            let _dev = open()?;
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        _ => Err("usage: x6ctl [--model x6|x11|x1|x11pro|x11se] [--dry-run] [--json] list|ble|packets [file]|default-profile|catalog|apply <file>|reset|read|monitor".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
