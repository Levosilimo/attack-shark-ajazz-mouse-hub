mod raw_input_windows;
mod report_timing;
mod store;

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use x6_hid::{discover, discover_dock, hidapi::HidApi, sync_dock_clock as hid_sync_dock_clock, upload_dock_image as hid_upload_dock_image, Device, Link, MonitorMsg, X6HidDevice};
use x6_protocol::{actions::ACTION_CATALOG, keys, DeviceEvent, ModelSpec, MouseModel, Profile, LIGHT_MODES, MODEL_SPECS};

use store::{ProfileEntry, Store, StoreData};

const UDEV_RULE: &str = include_str!("../../packaging/linux/70-x6-control.rules");

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub connected: bool,
    pub link: Option<Link>,
    pub model: MouseModel,
    pub detected_model: Option<MouseModel>,
    pub product: Option<String>,
    pub device_id: Option<u8>,
    pub battery: Option<u8>,
    pub charging: bool,
    pub dpi_stage: Option<u8>,
    pub busy: bool,
    pub dock_connected: bool,
    pub needs_permission: bool,
    pub error: Option<String>,
}

#[derive(Default)]
struct Inner {
    device: Option<Arc<Device>>,
    status: Status,
    lost: bool,
}

pub struct AppState {
    inner: Arc<Mutex<Inner>>,
    store: Mutex<Store>,
}

fn emit_status(app: &AppHandle, inner: &Inner) {
    let _ = app.emit("device-status", &inner.status);
}

fn on_monitor(app: &AppHandle, inner: &Arc<Mutex<Inner>>, msg: MonitorMsg) {
    let mut g = inner.lock().unwrap();
    match &msg {
        MonitorMsg::Lost => g.lost = true,
        MonitorMsg::Event { device_id, event } => {
            g.status.device_id = Some(*device_id);
            if let Some(m) = MouseModel::from_device_id(*device_id) {
                g.status.detected_model = Some(m);
                g.status.model = m;
            }
            match event {
                DeviceEvent::DpiStage { stage } => g.status.dpi_stage = Some(*stage),
                DeviceEvent::Battery { level } => g.status.battery = Some(level * 10),
                DeviceEvent::Power { level, charging, full, .. } => {
                    g.status.charging = *charging;
                    g.status.battery = battery_percent(g.status.battery, *full, *charging, *level);
                }
                _ => {}
            }
        }
        MonitorMsg::Raw { .. } => {}
    }
    emit_status(app, &g);
    drop(g);
    let _ = app.emit("device-event", &msg);
}

fn battery_percent(prev: Option<u8>, full: bool, charging: bool, level: u8) -> Option<u8> {
    match level {
        _ if full => Some(100),
        1..=9 => Some(level * 10),
        10 if charging => Some(100),
        10 => prev.filter(|&p| p < 100),
        _ => prev,
    }
}

fn callback(app: &AppHandle, inner: &Arc<Mutex<Inner>>) -> x6_hid::Callback {
    let (app, inner) = (app.clone(), inner.clone());
    Box::new(move |m| on_monitor(&app, &inner, m))
}

fn spawn_hotplug(app: AppHandle, inner: Arc<Mutex<Inner>>) {
    thread::Builder::new()
        .name("mouse-hotplug".into())
        .spawn(move || {
            let mut api = match HidApi::new() {
                Ok(a) => a,
                Err(e) => {
                    let mut g = inner.lock().unwrap();
                    g.status.error = Some(format!("HID init failed: {e}"));
                    emit_status(&app, &g);
                    return;
                }
            };
            let mut last_ble_probe = Instant::now() - Duration::from_secs(60);
            loop {
                let _ = api.refresh_devices();
                let found = discover(&api);
                let has_dock = discover_dock(&api).is_some();
                let mut g = inner.lock().unwrap();
                if g.status.dock_connected != has_dock {
                    g.status.dock_connected = has_dock;
                    emit_status(&app, &g);
                }
                if !g.status.busy {
                    let current = g.device.as_ref().map(|d| d.info());
                    let still_there = match &current {
                        Some(i) if i.link == Link::Ble => !g.lost,
                        Some(i) => found.iter().any(|c| c.path == i.path),
                        None => false,
                    };
                    let better = match (&current, found.first()) {
                        (Some(i), Some(c)) => (c.link as u8) < (i.link as u8),
                        _ => false,
                    };
                    if g.device.is_some() && (g.lost || !still_there || better) {
                        let prev_model = g.status.model;
                        g.device = None;
                        g.lost = false;
                        g.status = Status { model: prev_model, dock_connected: has_dock, ..Status::default() };
                        emit_status(&app, &g);
                    }
                }
                if g.device.is_none() && !g.status.busy {
                    if let Some(c) = found.first() {
                        let prev_model = g.status.model;
                        match X6HidDevice::open(&api, c, callback(&app, &inner)) {
                            Ok(dev) => {
                                let detected = c.model;
                                g.status = Status {
                                    connected: true,
                                    link: Some(c.link),
                                    model: detected.unwrap_or(prev_model),
                                    detected_model: detected,
                                    product: c.product.clone(),
                                    dock_connected: has_dock,
                                    ..Status::default()
                                };
                                g.device = Some(Arc::new(Device::Hid(dev)));
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                g.status = Status {
                                    model: prev_model,
                                    dock_connected: has_dock,
                                    needs_permission: cfg!(target_os = "linux") && msg.contains("Permission denied"),
                                    error: Some(msg),
                                    ..Status::default()
                                };
                            }
                        }
                        emit_status(&app, &g);
                    } else if last_ble_probe.elapsed() > Duration::from_secs(10) {
                        last_ble_probe = Instant::now();
                        let cb = callback(&app, &inner);
                        drop(g);
                        let ble = probe_ble(cb);
                        g = inner.lock().unwrap();
                        if g.device.is_none() {
                            let prev_model = g.status.model;
                            if let Some(dev) = ble {
                                let info = dev.info();
                                let detected = info.model;
                                g.status = Status {
                                    connected: true,
                                    link: Some(Link::Ble),
                                    model: detected.unwrap_or(prev_model),
                                    detected_model: detected,
                                    product: info.product,
                                    ..Status::default()
                                };
                                g.device = Some(Arc::new(dev));
                                emit_status(&app, &g);
                            } else if g.status.connected || g.status.needs_permission {
                                g.status = Status { model: prev_model, ..Status::default() };
                                emit_status(&app, &g);
                            }
                        }
                    }
                }
                drop(g);
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("spawn hotplug");
}

#[cfg(feature = "ble")]
fn probe_ble(cb: x6_hid::Callback) -> Option<Device> {
    match x6_hid::ble::discover(cb) {
        Ok(d) => d.map(Device::Ble),
        Err(e) => {
            log::debug!("BLE probe: {e}");
            None
        }
    }
}

#[cfg(not(feature = "ble"))]
fn probe_ble(_cb: x6_hid::Callback) -> Option<Device> {
    None
}

#[derive(Serialize)]
struct Catalog {
    actions: &'static [x6_protocol::ActionInfo],
    keys: &'static [keys::KeyInfo],
    mouse_codes: &'static [keys::KeyInfo],
    light_modes: &'static [&'static str],
    physical_buttons: &'static [x6_protocol::PhysicalButton],
    models: &'static [ModelSpec],
    platform: &'static str,
}

#[tauri::command]
fn get_catalog() -> Catalog {
    Catalog {
        actions: ACTION_CATALOG,
        keys: keys::KEYS,
        mouse_codes: keys::MOUSE_CODES,
        light_modes: &LIGHT_MODES,
        physical_buttons: &x6_protocol::PHYSICAL_BUTTONS,
        models: &MODEL_SPECS,
        platform: std::env::consts::OS,
    }
}

#[tauri::command]
fn get_status(state: State<'_, AppState>) -> Status {
    state.inner.lock().unwrap().status.clone()
}

#[tauri::command]
fn set_model(app: AppHandle, state: State<'_, AppState>, model: MouseModel) -> Status {
    let mut g = state.inner.lock().unwrap();
    g.status.model = model;
    emit_status(&app, &g);
    g.status.clone()
}

#[tauri::command]
fn get_store(state: State<'_, AppState>) -> StoreData {
    state.store.lock().unwrap().data.clone()
}

#[tauri::command]
fn save_profile(state: State<'_, AppState>, id: String, profile: Profile) -> Result<(), String> {
    let model = state.inner.lock().unwrap().status.model;
    profile.validate_for(model).map_err(|e| e.to_string())?;
    let mut s = state.store.lock().unwrap();
    let e = s.data.profiles.iter_mut().find(|e| e.id == id).ok_or("unknown profile")?;
    e.profile = profile;
    s.save()
}

#[tauri::command]
fn create_profile(state: State<'_, AppState>, profile: Option<Profile>, name: String) -> Result<String, String> {
    let model = state.inner.lock().unwrap().status.model;
    let mut s = state.store.lock().unwrap();
    let id = s.next_id();
    let mut p = profile.unwrap_or_else(|| model.default_profile());
    p.validate_for(model).map_err(|e| e.to_string())?;
    p.name = name;
    s.data.profiles.push(ProfileEntry { id: id.clone(), profile: p });
    s.save()?;
    Ok(id)
}

#[tauri::command]
fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut s = state.store.lock().unwrap();
    if s.data.profiles.len() <= 1 {
        return Err("at least one profile must remain".into());
    }
    s.data.profiles.retain(|e| e.id != id);
    if s.data.active == id {
        s.data.active = s.data.profiles[0].id.clone();
    }
    s.save()
}

#[tauri::command]
fn set_active(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut s = state.store.lock().unwrap();
    s.get(&id).ok_or("unknown profile")?;
    s.data.active = id;
    s.save()
}

fn current_device(state: &AppState) -> Result<Arc<Device>, String> {
    state.inner.lock().unwrap().device.clone().ok_or_else(|| "no device connected".to_string())
}

fn set_busy(app: &AppHandle, state: &AppState, busy: bool) {
    let mut g = state.inner.lock().unwrap();
    g.status.busy = busy;
    emit_status(app, &g);
}

#[derive(Clone, Serialize)]
struct Progress {
    done: usize,
    total: usize,
}

async fn send_packets(app: &AppHandle, dev: Arc<Device>, pkts: Vec<x6_protocol::Packet>) -> Result<(), String> {
    let state = app.state::<AppState>();
    set_busy(app, &state, true);
    let app2 = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        dev.send_all(&pkts, |done, total| {
            let _ = app2.emit("apply-progress", Progress { done, total });
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    set_busy(app, &state, false);
    res.map_err(|e| e.to_string())
}

#[tauri::command]
async fn apply_profile(app: AppHandle, id: String, full: bool) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let dev = current_device(&state)?;
    let model = state.inner.lock().unwrap().status.model;
    let (profile, last) = {
        let s = state.store.lock().unwrap();
        (s.get(&id).cloned().ok_or("unknown profile")?, s.data.last_applied.clone())
    };
    profile.validate_for(model).map_err(|e| e.to_string())?;
    let pkts = dev.packets_for_model(&profile, model, full, last.as_ref());
    let n = pkts.len();
    send_packets(&app, dev, pkts).await?;
    let mut s = state.store.lock().unwrap();
    s.data.last_applied = Some(profile);
    s.save()?;
    Ok(n)
}

#[tauri::command]
async fn reset_device(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let dev = current_device(&state)?;
    let model = state.inner.lock().unwrap().status.model;
    let defaults = model.default_profile();
    let pkts = dev.packets_for_model(&defaults, model, true, None);
    send_packets(&app, dev, pkts).await?;
    let mut s = state.store.lock().unwrap();
    let active = s.data.active.clone();
    if let Some(e) = s.data.profiles.iter_mut().find(|e| e.id == active) {
        let name = e.profile.name.clone();
        e.profile = Profile { name, ..defaults.clone() };
    }
    s.data.last_applied = Some(defaults);
    s.save()
}

#[tauri::command]
async fn read_from_device(app: AppHandle) -> Result<Profile, String> {
    let state = app.state::<AppState>();
    let dev = current_device(&state)?;
    let model = state.inner.lock().unwrap().status.model;
    let (id, base) = {
        let s = state.store.lock().unwrap();
        (s.data.active.clone(), s.get(&s.data.active).cloned().unwrap_or_else(|| model.default_profile()))
    };
    set_busy(&app, &state, true);
    let res = tauri::async_runtime::spawn_blocking(move || dev.read_profile_for(&base, model))
        .await
        .map_err(|e| e.to_string())?;
    set_busy(&app, &state, false);
    let p = res.map_err(|e| e.to_string())?;
    let mut s = state.store.lock().unwrap();
    if let Some(e) = s.data.profiles.iter_mut().find(|e| e.id == id) {
        e.profile = p.clone();
    }
    s.data.last_applied = Some(p.clone());
    s.save()?;
    Ok(p)
}

#[tauri::command]
async fn fix_permissions(app: AppHandle) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("only needed on Linux".into());
    }
    let tmp = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("70-x6-control.rules");
    std::fs::create_dir_all(tmp.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, UDEV_RULE).map_err(|e| e.to_string())?;
    let script = "install -Dm0644 \"$1\" /etc/udev/rules.d/70-x6-control.rules \
                  && udevadm control --reload-rules \
                  && udevadm trigger --action=change --subsystem-match=hidraw";
    let out = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("pkexec").args(["/bin/sh", "-c", script, "sh"]).arg(&tmp).output()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("could not run pkexec: {e}"))?;
    if !out.status.success() {
        return Err(format!("pkexec failed ({}): {}", out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    thread::sleep(Duration::from_millis(800));
    Ok(())
}

#[tauri::command]
async fn sync_dock_clock(
    app: AppHandle,
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let model = state.inner.lock().unwrap().status.model;
    if !model.spec().has_dock_screen {
        return Err("dock screen not supported on this model".into());
    }
    set_busy(&app, &state, true);
    let res = tauri::async_runtime::spawn_blocking(move || {
        let api = HidApi::new().map_err(|e| e.to_string())?;
        hid_sync_dock_clock(&api, year, month, day, hour, minute, second).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    set_busy(&app, &state, false);
    res
}

#[tauri::command]
async fn upload_dock_image(app: AppHandle, slot: u8, rgba: Vec<u8>) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let spec = state.inner.lock().unwrap().status.model.spec();
    if !spec.has_dock_screen {
        return Err("dock screen not supported on this model".into());
    }
    let width = spec.dock_screen_width;
    let height = spec.dock_screen_height;
    let max_slots = spec.dock_screen_slots.max(1);
    let slot = slot.min(max_slots - 1);
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(format!("expected {expected} RGBA bytes for {width}x{height}, got {}", rgba.len()));
    }
    set_busy(&app, &state, true);
    let app2 = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let api = HidApi::new().map_err(|e| e.to_string())?;
        hid_upload_dock_image(&api, slot, width, height, &rgba, |done, total| {
            let _ = app2.emit("apply-progress", Progress { done, total });
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    set_busy(&app, &state, false);
    res
}

#[derive(Clone, Serialize)]
struct ReportTimingProgress {
    reports: u64,
    elapsed_ms: u64,
}

#[derive(Serialize)]
struct ReportTimingLogEntry<'a> {
    timestamp_ms: u64,
    model: MouseModel,
    link: Option<Link>,
    result: &'a report_timing::ReportTiming,
}

#[derive(Serialize)]
struct ReportTimingDetail<'a> {
    timestamp_ms: u64,
    model: MouseModel,
    link: Option<Link>,
    result: &'a report_timing::ReportTiming,
    intervals_us: &'a [f64],
}

fn timing_device_filter(model: MouseModel) -> Vec<String> {
    let spec = model.spec();
    let mut patterns = Vec::new();
    for &vendor in spec.vendor_ids {
        for pids in [spec.wired_pids, spec.dongle_pids, spec.ble_pids] {
            for &pid in pids {
                patterns.push(format!("VID_{vendor:04X}&PID_{pid:04X}"));
            }
        }
    }
    patterns.sort();
    patterns.dedup();
    patterns
}

#[tauri::command]
async fn measure_report_timing(
    app: AppHandle,
    duration_ms: u32,
) -> Result<report_timing::ReportTiming, String> {
    let state = app.state::<AppState>();
    let duration_ms = duration_ms.clamp(1_000, 30_000);
    let app2 = app.clone();
    let filter = {
        let g = state.inner.lock().unwrap();
        timing_device_filter(g.status.model)
    };
    set_busy(&app, &state, true);
    let joined = tauri::async_runtime::spawn_blocking(move || {
        raw_input_windows::capture_report_timing(
            duration_ms,
            move |reports, elapsed_ms| {
                let _ = app2.emit("report-timing-progress", ReportTimingProgress { reports, elapsed_ms });
            },
            filter,
        )
    })
    .await;
    set_busy(&app, &state, false);
    let (mut timing, intervals) = joined.map_err(|e| e.to_string())??;
    let (model, link) = {
        let g = state.inner.lock().unwrap();
        (g.status.model, g.status.link.clone())
    };
    if let Ok(log_dir) = app.path().app_log_dir() {
        if std::fs::create_dir_all(&log_dir).is_ok() {
            let timestamp_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let log_path = log_dir.join("report-timing.log");
            let latest_path = log_dir.join("report-timing.json");
            let detail_path = log_dir.join(format!("report-timing-detail-{timestamp_ms}.json"));
            timing.log_path = Some(log_path.display().to_string());
            timing.detail_path = Some(detail_path.display().to_string());
            let entry = ReportTimingLogEntry {
                timestamp_ms,
                model,
                link: link.clone(),
                result: &timing,
            };
            if let Ok(line) = serde_json::to_string(&entry) {
                if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
                    let _ = writeln!(file, "{line}");
                }
            }
            if let Ok(text) = serde_json::to_string_pretty(&entry) {
                let _ = std::fs::write(&latest_path, text);
            }
            if let Ok(text) = serde_json::to_string(&ReportTimingDetail {
                timestamp_ms,
                model,
                link,
                result: &timing,
                intervals_us: &intervals,
            }) {
                let _ = std::fs::write(&detail_path, text);
            }
        }
    }
    Ok(timing)
}

#[tauri::command]
fn preview_packets(state: State<'_, AppState>, profile: Profile) -> Vec<(String, String)> {
    let model = state.inner.lock().unwrap().status.model;
    x6_protocol::packets::full_profile_for(&profile, model, true)
        .into_iter()
        .map(|p| {
            let wire = x6_protocol::packets::wire_bytes(&p.bytes);
            (format!("{:?}", p.section), wire.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "))
        })
        .collect()
}

pub fn run() {
    env_logger::init();
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let inner = Arc::new(Mutex::new(Inner::default()));
            app.manage(AppState { inner: inner.clone(), store: Mutex::new(Store::load(dir)) });
            spawn_hotplug(app.handle().clone(), inner);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_catalog,
            get_status,
            set_model,
            get_store,
            save_profile,
            create_profile,
            delete_profile,
            set_active,
            apply_profile,
            reset_device,
            read_from_device,
            sync_dock_clock,
            upload_dock_image,
            fix_permissions,
            measure_report_timing,
            preview_packets
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::battery_percent;

    #[test]
    fn stuck_level_on_battery_is_not_reported_as_full() {
        assert_eq!(battery_percent(None, false, false, 10), None);
        assert_eq!(battery_percent(Some(100), false, false, 10), None);
        assert_eq!(battery_percent(Some(60), false, false, 10), Some(60));
    }

    #[test]
    fn real_levels_pass_through() {
        assert_eq!(battery_percent(None, false, false, 7), Some(70));
        assert_eq!(battery_percent(None, false, true, 4), Some(40));
        assert_eq!(battery_percent(None, false, true, 10), Some(100));
        assert_eq!(battery_percent(Some(30), true, false, 10), Some(100));
        assert_eq!(battery_percent(Some(30), false, false, 0), Some(30));
    }
}
