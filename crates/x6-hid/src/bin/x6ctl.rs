//! Command-line tool to exercise the protocol without the GUI.
//!
//!   x6ctl list                      enumerate USB devices / HID collections
//!   x6ctl ble                       look for the mouse connected over Bluetooth LE
//!   x6ctl packets [profile.json]    print the reports a profile encodes to (offline)
//!   x6ctl default-profile           print the factory profile as JSON
//!   x6ctl catalog                   print button actions / keys / light modes as JSON
//!   x6ctl apply <profile.json>      push a profile to the mouse
//!   x6ctl reset                     restore factory settings (0x0C + default profile)
//!   x6ctl read                      EXPERIMENTAL: read settings back (may stall the receiver)
//!   x6ctl monitor                   print status events (Ctrl+C to quit)

use std::process::ExitCode;
use std::time::Duration;

use x6_hid::{discover, hidapi::HidApi, Device, X6HidDevice};
use x6_protocol::{packets, MouseModel, Profile, MODEL_SPECS};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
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
    let mut filtered: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--model" {
            let val = args.get(i + 1).ok_or("missing value for --model")?;
            model = MouseModel::from_cli_str(val)
                .ok_or_else(|| format!("unknown model '{val}' (use x6, x11, x1, x11pro, x11se)"))?;
            i += 2;
        } else {
            filtered.push(args[i].clone());
            i += 1;
        }
    }
    let args = &filtered;
    match args.first().map(String::as_str) {
        Some("list") => {
            let api = HidApi::new().map_err(|e| e.to_string())?;
            for d in api.device_list().filter(|d| MouseModel::is_supported_vendor(d.vendor_id())) {
                println!(
                    "{:04x}:{:04x} iface={} usage_page=0x{:04x} usage=0x{:04x} {}",
                    d.vendor_id(),
                    d.product_id(),
                    d.interface_number(),
                    d.usage_page(),
                    d.usage(),
                    d.path().to_string_lossy()
                );
            }
            for c in discover(&api) {
                println!("-> {}", serde_json::to_string(&c).unwrap());
            }
            Ok(())
        }
        #[cfg(feature = "ble")]
        Some("ble") => match x6_hid::ble::discover(printer()).map_err(|e| e.to_string())? {
            Some(d) => {
                println!("found {} at {}", d.name, d.address);
                Ok(())
            }
            None => Err("no connected BLE peripheral exposes characteristic 0xFEE3".into()),
        },
        Some("default-profile") => {
            println!("{}", serde_json::to_string_pretty(&model.default_profile()).unwrap());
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
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            Ok(())
        }
        Some("packets") => {
            let p = load_profile(args.get(1), model)?;
            for pkt in packets::full_profile_for(&p, model, true) {
                println!("{:?}\n  {}", pkt.section, hex(&packets::wire_bytes(&pkt.bytes)));
            }
            Ok(())
        }
        Some("apply") => {
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let p = load_profile(Some(args.get(1).ok_or("usage: x6ctl apply <profile.json>")?), effective)?;
            let pkts = dev.packets_for_model(&p, effective, true, None);
            dev.send_all(&pkts, |d, t| eprintln!("[{d}/{t}]")).map_err(|e| e.to_string())
        }
        Some("reset") => {
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let pkts = dev.packets_for_model(&effective.default_profile(), effective, true, None);
            dev.send_all(&pkts, |d, t| eprintln!("[{d}/{t}]")).map_err(|e| e.to_string())
        }
        Some("read") => {
            let dev = open()?;
            let effective = dev.info().model.unwrap_or(model);
            let p = dev.read_profile_for(&effective.default_profile(), effective).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&p).unwrap());
            Ok(())
        }
        Some("monitor") => {
            let _dev = open()?;
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        _ => Err("usage: x6ctl [--model x6|x11|x1|x11pro|x11se] list|ble|packets [file]|default-profile|catalog|apply <file>|reset|read|monitor".into()),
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
