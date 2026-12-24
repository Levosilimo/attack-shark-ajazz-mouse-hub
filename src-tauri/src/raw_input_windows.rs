use crate::report_timing::ReportTiming;

#[cfg(not(windows))]
pub fn capture_report_timing(
    _duration_ms: u32,
    _on_progress: impl FnMut(u64, u64) + Send,
    _filter: Vec<String>,
) -> Result<(ReportTiming, Vec<f64>), String> {
    Err("delivery timing test is only supported on Windows".into())
}

#[cfg(windows)]
pub fn capture_report_timing(
    duration_ms: u32,
    on_progress: impl FnMut(u64, u64) + Send + 'static,
    filter: Vec<String>,
) -> Result<(ReportTiming, Vec<f64>), String> {
    let handle = std::thread::spawn(move || win::capture_report_timing(duration_ms, on_progress, filter));
    match handle.join() {
        Ok(result) => result,
        Err(_) => Err("capture thread panicked".into()),
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::report_timing::Accumulator;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows_sys::Win32::System::Threading::{
        AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, AvSetMmThreadPriority,
        GetCurrentProcessId, GetCurrentThread, SetThreadInformation, SetThreadPriority,
        ThreadPowerThrottling, AVRT_PRIORITY_CRITICAL, THREAD_POWER_THROTTLING_CURRENT_VERSION,
        THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
        THREAD_PRIORITY_TIME_CRITICAL,
    };
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICENAME, RID_INPUT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
        GetWindowLongPtrW, GetWindowThreadProcessId, HWND_MESSAGE, KillTimer,
        MsgWaitForMultipleObjectsEx, PeekMessageW, RegisterClassExW, SetTimer, SetWindowLongPtrW,
        TranslateMessage, UnregisterClassW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
        WNDCLASSEXW, WM_INPUT, WM_QUIT, WM_TIMER,
    };

    const CLASS_NAME: &str = "OpenMouseHubRawInputTiming";
    const WINDOW_TITLE: &str = "OpenMouse HUB report timing";
    const TIMER_ID: usize = 1;
    const TIMER_ELAPSED_MS: u32 = 25;
    const PROGRESS_INTERVAL_MS: u64 = 100;
    const GWLP_USERDATA: i32 = -21;

    struct CaptureContext {
        accumulator: Accumulator,
        frequency: i64,
        started: i64,
        last_report: Option<i64>,
        last_progress: i64,
        reports: u64,
        duration_ticks: i64,
        on_progress: Box<dyn FnMut(u64, u64)>,
        finished: bool,
        foreground_ticks: u64,
        total_ticks: u64,
        filter: Vec<String>,
        device_names: HashMap<usize, Option<String>>,
    }

    impl CaptureContext {
        fn new(
            duration_ms: u32,
            frequency: i64,
            started: i64,
            on_progress: impl FnMut(u64, u64) + 'static,
            filter: Vec<String>,
        ) -> Self {
            let duration_ticks = (duration_ms as f64 * frequency as f64 / 1000.0).round() as i64;
            Self {
                accumulator: Accumulator::new(),
                frequency,
                started,
                last_report: None,
                last_progress: started,
                reports: 0,
                duration_ticks,
                on_progress: Box::new(on_progress),
                finished: false,
                foreground_ticks: 0,
                total_ticks: 0,
                filter,
                device_names: HashMap::new(),
            }
        }

        fn elapsed_ms(&self, now: i64) -> u64 {
            let ticks = (now - self.started).max(0);
            ((ticks as f64) * 1000.0 / self.frequency as f64).round() as u64
        }

        fn record(&mut self, now: i64) {
            if let Some(last) = self.last_report {
                let interval_us = (now - last) as f64 * 1_000_000.0 / self.frequency as f64;
                self.accumulator.push_interval_us(interval_us);
            }
            self.last_report = Some(now);
            self.reports = self.reports.saturating_add(1);
        }

        fn filter_allows(&self, name: Option<&str>) -> bool {
            if self.filter.is_empty() {
                return true;
            }
            match name {
                Some(name) => self.filter.iter().any(|pattern| name.contains(pattern)),
                None => false,
            }
        }

        fn tick(&mut self, now: i64) -> bool {
            self.total_ticks = self.total_ticks.saturating_add(1);
            if is_foreground_process() {
                self.foreground_ticks = self.foreground_ticks.saturating_add(1);
            }
            let elapsed_ticks = now - self.started;
            if elapsed_ticks >= self.duration_ticks {
                if !self.finished {
                    self.finished = true;
                    let elapsed = self.elapsed_ms(now);
                    (self.on_progress)(self.reports, elapsed);
                }
                return true;
            }
            if (now - self.last_progress) as f64 * 1000.0 / self.frequency as f64
                >= PROGRESS_INTERVAL_MS as f64
            {
                self.last_progress = now;
                let elapsed = self.elapsed_ms(now);
                (self.on_progress)(self.reports, elapsed);
            }
            false
        }

        fn emit_progress_now(&mut self) {
            let now = qpc();
            self.last_progress = now;
            let elapsed = self.elapsed_ms(now);
            (self.on_progress)(self.reports, elapsed);
        }

    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn qpc() -> i64 {
        let mut value: i64 = 0;
        unsafe {
            QueryPerformanceCounter(&mut value);
        }
        value
    }

    fn is_foreground_process() -> bool {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            pid == GetCurrentProcessId()
        }
    }

    fn boost_capture_thread() -> HANDLE {
        unsafe {
            let thread = GetCurrentThread();
            SetThreadPriority(thread, THREAD_PRIORITY_TIME_CRITICAL);
            let state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: 0,
            };
            SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                &state as *const _ as *const c_void,
                size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            );
            let mut index: u32 = 0;
            let primary = wide("Pro Audio");
            let mut handle = AvSetMmThreadCharacteristicsW(primary.as_ptr(), &mut index);
            if handle.is_null() {
                let fallback = wide("Games");
                handle = AvSetMmThreadCharacteristicsW(fallback.as_ptr(), &mut index);
            }
            if !handle.is_null() {
                AvSetMmThreadPriority(handle, AVRT_PRIORITY_CRITICAL);
            }
            handle
        }
    }

    unsafe fn raw_device_name(device: HANDLE) -> Option<String> {
        let mut buffer = vec![0u16; 512];
        let mut capacity = buffer.len() as u32;
        let result = GetRawInputDeviceInfoW(
            device,
            RIDI_DEVICENAME,
            buffer.as_mut_ptr() as *mut c_void,
            &mut capacity,
        );
        if result == u32::MAX {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16(&buffer[..len]).ok().filter(|name| !name.is_empty())
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_INPUT {
            let now = qpc();
            let raw_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureContext;
            if !raw_ptr.is_null() && lparam != 0 {
                let mut raw: RAWINPUT = std::mem::zeroed();
                let mut size = size_of::<RAWINPUT>() as u32;
                let result = GetRawInputData(
                    lparam as *mut c_void,
                    RID_INPUT,
                    &mut raw as *mut RAWINPUT as *mut c_void,
                    &mut size,
                    size_of::<RAWINPUTHEADER>() as u32,
                );
                if result != 0 && result != u32::MAX {
                    let ctx = &mut *raw_ptr;
                    let device = raw.header.hDevice;
                    let key = device as usize;
                    let name = ctx
                        .device_names
                        .entry(key)
                        .or_insert_with(|| {
                            if device.is_null() {
                                None
                            } else {
                                unsafe { raw_device_name(device) }
                            }
                        })
                        .clone();
                    if ctx.filter_allows(name.as_deref()) {
                        ctx.accumulator.note_rim_code(wparam);
                        ctx.accumulator.set_device_name(name);
                        ctx.record(now);
                    } else {
                        ctx.accumulator.note_ignored();
                    }
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_TIMER && wparam == TIMER_ID {
            let raw_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureContext;
            if !raw_ptr.is_null() {
                let now = qpc();
                (*raw_ptr).tick(now);
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn capture_report_timing(
        duration_ms: u32,
        on_progress: impl FnMut(u64, u64) + 'static,
        filter: Vec<String>,
    ) -> Result<(ReportTiming, Vec<f64>), String> {
        let mut frequency: i64 = 0;
        unsafe {
            if QueryPerformanceFrequency(&mut frequency) == 0 || frequency <= 0 {
                return Err("QueryPerformanceFrequency failed".into());
            }
        }
        let started = qpc();
        let mmcss = boost_capture_thread();

        let class = wide(CLASS_NAME);
        let title = wide(WINDOW_TITLE);
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc: WNDCLASSEXW = unsafe {
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(wnd_proc);
            wc.hInstance = hinstance;
            wc.lpszClassName = class.as_ptr();
            wc
        };

        let registered = unsafe { RegisterClassExW(&wc) != 0 };
        if !registered {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(1410) {
                if !mmcss.is_null() {
                    unsafe {
                        AvRevertMmThreadCharacteristics(mmcss);
                    }
                }
                return Err(format!("RegisterClassExW failed: {err}"));
            }
        }

        let cleanup_class = |registered: bool| {
            if registered {
                unsafe {
                    UnregisterClassW(class.as_ptr(), hinstance);
                }
            }
        };

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                hinstance,
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            let err = std::io::Error::last_os_error();
            cleanup_class(registered);
            if !mmcss.is_null() {
                unsafe {
                    AvRevertMmThreadCharacteristics(mmcss);
                }
            }
            return Err(format!("CreateWindowExW failed: {err}"));
        }

        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: RIDEV_INPUTSINK | 0x8000,
            hwndTarget: hwnd,
        };
        let mut registered_raw = unsafe {
            RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32)
        };
        if registered_raw == 0 {
            let fallback = RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            registered_raw = unsafe {
                RegisterRawInputDevices(&fallback, 1, size_of::<RAWINPUTDEVICE>() as u32)
            };
        }
        if registered_raw == 0 {
            let err = std::io::Error::last_os_error();
            unsafe {
                DestroyWindow(hwnd);
            }
            cleanup_class(registered);
            if !mmcss.is_null() {
                unsafe {
                    AvRevertMmThreadCharacteristics(mmcss);
                }
            }
            return Err(format!("RegisterRawInputDevices failed: {err}"));
        }

        let context_ptr = Box::into_raw(Box::new(CaptureContext::new(
            duration_ms,
            frequency,
            started,
            on_progress,
            filter,
        )));
        unsafe {
            (*context_ptr).emit_progress_now();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, context_ptr as isize);
        }

        let timer = unsafe { SetTimer(hwnd, TIMER_ID, TIMER_ELAPSED_MS, None) };
        if timer == 0 {
            let err = std::io::Error::last_os_error();
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(context_ptr));
                let remove = RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x02,
                    dwFlags: RIDEV_REMOVE,
                    hwndTarget: ptr::null_mut(),
                };
                RegisterRawInputDevices(&remove, 1, size_of::<RAWINPUTDEVICE>() as u32);
                DestroyWindow(hwnd);
            }
            cleanup_class(registered);
            if !mmcss.is_null() {
                unsafe {
                    AvRevertMmThreadCharacteristics(mmcss);
                }
            }
            return Err(format!("SetTimer failed: {err}"));
        }

        let mut message: MSG = unsafe { std::mem::zeroed() };
        let mut loop_error = None;
        'outer: loop {
            let wait = unsafe {
                MsgWaitForMultipleObjectsEx(
                    0,
                    ptr::null(),
                    u32::MAX,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if wait == u32::MAX {
                loop_error = Some(std::io::Error::last_os_error().to_string());
                break;
            }
            while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if message.message == WM_QUIT {
                    break 'outer;
                }
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                if unsafe { (*context_ptr).finished } {
                    break 'outer;
                }
            }
        }

        unsafe {
            KillTimer(hwnd, TIMER_ID);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let remove = RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: ptr::null_mut(),
            };
            RegisterRawInputDevices(&remove, 1, size_of::<RAWINPUTDEVICE>() as u32);
            DestroyWindow(hwnd);
        }
        cleanup_class(registered);
        if !mmcss.is_null() {
            unsafe {
                AvRevertMmThreadCharacteristics(mmcss);
            }
        }

        let context = unsafe { Box::from_raw(context_ptr) };
        if let Some(error) = loop_error {
            return Err(format!("message loop failed: {error}"));
        }
        let CaptureContext {
            accumulator,
            reports,
            on_progress,
            finished,
            foreground_ticks,
            total_ticks,
            ..
        } = *context;
        if !finished {
            let mut on_progress = on_progress;
            on_progress(reports, duration_ms as u64);
        }
        let foreground_ratio = if total_ticks == 0 {
            1.0
        } else {
            foreground_ticks as f64 / total_ticks as f64
        };
        Ok(accumulator.finish_with_intervals(reports, duration_ms as u64, foreground_ratio))
    }
}
