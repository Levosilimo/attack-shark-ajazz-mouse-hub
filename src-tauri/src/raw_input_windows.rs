use crate::report_timing::ReportTiming;

#[cfg(not(windows))]
pub fn capture_report_timing(
    _duration_ms: u32,
    _on_progress: impl FnMut(u64, u64),
) -> Result<ReportTiming, String> {
    Err("delivery timing test is only supported on Windows".into())
}

#[cfg(windows)]
pub fn capture_report_timing(
    duration_ms: u32,
    on_progress: impl FnMut(u64, u64) + 'static,
) -> Result<ReportTiming, String> {
    win::capture_report_timing(duration_ms, on_progress)
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::report_timing::Accumulator;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICENAME, RID_INPUT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetWindowLongPtrW, KillTimer, PostQuitMessage, RegisterClassExW, SetTimer,
        SetWindowLongPtrW, TranslateMessage, UnregisterClassW, MSG, WNDCLASSEXW, WM_INPUT,
        WM_TIMER, WS_OVERLAPPED,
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
    }

    impl CaptureContext {
        fn new(
            duration_ms: u32,
            frequency: i64,
            started: i64,
            on_progress: impl FnMut(u64, u64) + 'static,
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
            }
        }

        fn now(&self) -> i64 {
            let mut value: i64 = 0;
            unsafe {
                QueryPerformanceCounter(&mut value);
            }
            value
        }

        fn elapsed_ms(&self, now: i64) -> u64 {
            let ticks = (now - self.started).max(0);
            ((ticks as f64) * 1000.0 / self.frequency as f64).round() as u64
        }

        fn record(&mut self, device: HANDLE) {
            let now = self.now();
            if let Some(last) = self.last_report {
                let interval_us = (now - last) as f64 * 1_000_000.0 / self.frequency as f64;
                self.accumulator.push_interval_us(interval_us);
            }
            self.last_report = Some(now);
            self.reports = self.reports.saturating_add(1);
            if !device.is_null() {
                let name = unsafe { raw_device_name(device) };
                self.accumulator.set_device_name(name);
            }
        }

        fn tick(&mut self) -> bool {
            let now = self.now();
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
            let now = self.now();
            self.last_progress = now;
            let elapsed = self.elapsed_ms(now);
            (self.on_progress)(self.reports, elapsed);
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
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
                    (*raw_ptr).record(raw.header.hDevice);
                }
            }
            return 0;
        }
        if msg == WM_TIMER && wparam == TIMER_ID {
            let raw_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureContext;
            if !raw_ptr.is_null() && (*raw_ptr).tick() {
                PostQuitMessage(0);
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn capture_report_timing(
        duration_ms: u32,
        on_progress: impl FnMut(u64, u64) + 'static,
    ) -> Result<ReportTiming, String> {
        let mut frequency: i64 = 0;
        let mut started: i64 = 0;
        unsafe {
            if QueryPerformanceFrequency(&mut frequency) == 0 || frequency <= 0 {
                return Err("QueryPerformanceFrequency failed".into());
            }
            if QueryPerformanceCounter(&mut started) == 0 {
                return Err("QueryPerformanceCounter failed".into());
            }
        }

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
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            let err = std::io::Error::last_os_error();
            cleanup_class(registered);
            return Err(format!("CreateWindowExW failed: {err}"));
        }

        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        let registered_raw = unsafe {
            RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32)
        };
        if registered_raw == 0 {
            let err = std::io::Error::last_os_error();
            unsafe {
                DestroyWindow(hwnd);
            }
            cleanup_class(registered);
            return Err(format!("RegisterRawInputDevices failed: {err}"));
        }

        let context_ptr = Box::into_raw(Box::new(CaptureContext::new(
            duration_ms,
            frequency,
            started,
            on_progress,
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
            return Err(format!("SetTimer failed: {err}"));
        }

        let mut message: MSG = unsafe { std::mem::zeroed() };
        let mut loop_error = None;
        loop {
            let result = unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) };
            if result == 0 {
                break;
            }
            if result < 0 {
                loop_error = Some(std::io::Error::last_os_error().to_string());
                break;
            }
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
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

        let context = unsafe { Box::from_raw(context_ptr) };
        if let Some(error) = loop_error {
            return Err(format!("message loop failed: {error}"));
        }
        let CaptureContext {
            accumulator,
            reports,
            on_progress,
            finished,
            ..
        } = *context;
        if !finished {
            let mut on_progress = on_progress;
            on_progress(reports, duration_ms as u64);
        }
        Ok(accumulator.finish(reports, duration_ms as u64))
    }
}
