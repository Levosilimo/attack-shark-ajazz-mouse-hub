# OpenMouse HUB

![OpenMouse HUB showcase](docs/showcase.png)

An open-source replacement for the official **Attack Shark** desktop software on Windows and Linux. Supports **Attack Shark X6**, **X11**, **X1**, **X11 Pro**, and **X11 SE** over USB cable, the 2.4 GHz receiver, and Bluetooth LE.

## Supported Models

| Model | Sensor | DPI Range | Wired USB VID:PID | 2.4 GHz Receiver | BLE VID:PID | Report 0x03 Device ID |
|---|---|---|---|---|---|---|
| **Attack Shark X6** | PAW3395 | 50-26,000 (step 50) | `1D57:FA61` / `1D57:2055` | `1D57:FA60` | `045E:0040` / `045E:0085` | `0x10` / `0x85` |
| **Attack Shark X11** | PAW3311 | 50-22,000 (PAW3311 table) | `1D57:FA55` | `1D57:FA60` | `045E:0055` | `0x55` |
| **Attack Shark X1** | PAW3395 Pro | 50-40,000 (50 / 100 split) | `1D57:2111` | `1D57:FA60` | `045E:00B1` | `0xB1` |
| **Attack Shark X11 Pro** | PAW3311 | 50-24,000 (PAW3311 table) | `1D57:211D` | `1D57:FA60` | `045E:00BE` | `0xBE` |
| **Attack Shark X11 SE** | PAW3311 | 50-24,000 (PAW3311 table) | `1D57:2125` | `1D57:FA60` | `045E:0007` | `0x07` |
| **Ajazz AJ159 / AJ159P** | PAW3395 | 50-26,000 (step 50) | `248A:5C2E` / `5D2E` / `5E2E` / `5B2E` | `248A:5C2F` / `249A:5C2F` / `248A:5B2F` | - | CompX `MI_02` |
| **Ajazz AJ159 PRO** | PAW3395 (8K) | 50-32,000 (step 50, up to 8000 Hz) | `3151:4026` | `3151:5008` | - | Royuan `0xFFFF:0x0002` |
| **Ajazz AJ159 APEX** | PAW3950 (8K) | 50-42,000 (step 50, up to 8000 Hz) | `3151:4026` | `3151:5008` (Dock LCD: `3151:5007`) | - | Royuan `0xFFFF:0x0002` |

Wired USB connections detect the model immediately from the USB PID. Over the shared `1D57:FA60` 2.4 GHz receiver, the app detects the active mouse from the `device_id` byte in Input Report `0x03`, and also provides a manual model selector in the title bar. For models with a TFT charging dock screen (such as **Ajazz AJ159 APEX**), OpenMouse HUB natively connects to the dock screen interface (`3151:5007`) to synchronize system date/time and upload custom `128x128` RGB565 images to slots 1-5.

The X1 support in this tree is verified for wired `1D57:2111`, dongle `1D57:FA60`, and BLE `045E:00B1` (`X1-BT1`). The official v4 installer also lists a newer `3151:5032` X1 configuration (`mouse_pan1080_g16_3395_1k_1k`); that variant is not supported yet.

## Screenshots

![Button configuration and all eight DPI stages](docs/screenshots/buttons-dpi.png)

![Sensor and DPI settings](docs/screenshots/sensor.png)

![Charging dock screen configuration](docs/screenshots/dock-screen.png)

## Windows

Download the x64 `*-setup.exe` installer and run it.

To build from source on 64-bit Windows 10 or 11, install Node.js 22, stable Rust with the `x86_64-pc-windows-msvc` target, Visual Studio Build Tools with the **Desktop development with C++** workload, and Microsoft Edge WebView2 Runtime.

```powershell
rustup default stable-x86_64-pc-windows-msvc
npm ci
npm run tauri build -- --bundles nsis
```

The USB cable and receiver use the Windows HID driver. For BLE, pair and connect the mouse in Windows Settings before opening the app.

## Linux

Install Node.js 22, stable Rust, Tauri's system dependencies, and the udev and D-Bus libraries. On Ubuntu 24.04:

```bash
sudo apt update
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libxdo-dev libudev-dev libdbus-1-dev
npm ci
npm run tauri build -- --no-bundle
./target/release/x6-control
```

To generate packages, run `npm run tauri build -- --bundles deb,rpm,appimage`.

If the app reports a permissions problem with `/dev/hidraw*`, click **Grant access** in the UI and reconnect the device, or install the udev rule manually (covers `1d57:fa60`, `fa61`, `2055`, `fa55`, `2111`, `211d`, and `2125`):

```bash
sudo install -Dm0644 packaging/linux/70-x6-control.rules /etc/udev/rules.d/70-x6-control.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --action=change --subsystem-match=hidraw
```

For BLE, connect the mouse from the system Bluetooth settings. The backend uses BlueZ on Linux and WinRT on Windows.

## Backend Architecture

- `crates/x6-protocol`: Pure protocol implementation without I/O.
  - `model.rs`: `MouseModel`, `ModelSpec`, `MODEL_SPECS`, VID/PID and `device_id` lookup tables, and PAW3311 DPI encoding/decoding tables (`PAW3311_T1`, `PAW3311_T2`, `PAW3311_T3`).
  - `packets.rs`: Model-aware report encoders and decoders (`dpi_for`, `decode_dpi_for`, `lighting`, `polling`, `key_map`, `macro_report`, `macro_chunks`, `full_profile_for`, `diff_for`).
  - `profile.rs`: Profile schema and per-model validation (`validate_for`).
  - `actions.rs`, `events.rs`, `keys.rs`: Firmware action table, status report `0x03` parser, and HID key codes.
- `crates/x6-hid`: Cross-platform HID (`hidapi` / `linux-native` hidraw / Windows HID) and BLE (`btleplug` GATT `0xFEE3`/`0xFEE4`) transport, plus the `x6ctl` CLI (`--model x6|x11|x1|x11pro|x11se`).
- `src-tauri`: Tauri v2 desktop backend, background hotplug thread, profile persistence (`profiles.json`), and IPC commands (`get_catalog`, `get_status`, `set_model`, `apply_profile`, `reset_device`, `read_from_device`, `sync_dock_clock`, `upload_dock_image`, `fix_permissions`, `preview_packets`).
- Reverse engineering records are stored in `research/rae_01_overview.md` through `research/rae_07_dock_screen.md`. See also [technical.md](technical.md) and [ui/README.md](ui/README.md).

## Development and Diagnostics

```sh
npm ci
npm run dev
npm run tauri dev
npm run build
cargo test --workspace --locked
cargo run -p x6-hid --bin x6ctl -- list
cargo run -p x6-hid --bin x6ctl -- --model x11 packets
cargo run -p x6-hid --bin x6ctl -- --model x1 packets
cargo run -p x6-hid --bin x6ctl -- --model x1 --dry-run --json apply profile.json
```

`x6ctl` flags:
- `--dry-run` (with `apply` or `reset`): print the encoded reports without opening a device.
- `--json`: machine-readable output for `list`, `packets`, `apply`, `reset`, `read`, and `ble`; progress and status events stay on stderr.
- `--model x6|x11|x1|x11pro|x11se`: select the model when no device is opened or the model cannot be detected.

## Credits

Attack Shark Mouse Hub is an independent open-source project. Protocol and Linux HID details were verified against the official software using REA and cross-checked with open-source community projects including `grivia0/ATKsoft`, `Abosmra/rust-shark`, `blak0p/attack-shark-linux`, and `HarukaYamamoto0/attack-shark-x11-driver`. Interface effects adapt components by David Haz ([React Bits](https://github.com/DavidHDev/react-bits), [License notice](docs/react-bits-license.md)).
