#[cfg(windows)]
mod os {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_HIDE, SW_RESTORE, SW_SHOWNA,
        SetForegroundWindow, SetWindowLongPtrW, ShowWindow, WS_EX_TOOLWINDOW,
    };

    struct Hunt {
        pid: u32,
        found: Vec<(HWND, bool)>,
    }

    unsafe extern "system" fn each(w: HWND, p: LPARAM) -> i32 {
        unsafe {
            let h = &mut *(p as *mut Hunt);
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if pid == h.pid && IsWindowVisible(w) != 0 && GetWindow(w, GW_OWNER).is_null() {
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetWindowRect(w, &mut r);
                h.found.push((w, IsIconic(w) == 0 && r.left < -10000));
            }
        }
        1
    }

    fn windows(pid: u32) -> Vec<(HWND, bool)> {
        let mut h = Hunt { pid, found: vec![] };
        if pid != 0 {
            unsafe { EnumWindows(Some(each), &raw mut h as LPARAM) };
        }
        h.found
    }

    pub fn tidy(pid: u32) {
        for (w, away) in windows(pid) {
            unsafe {
                let s = GetWindowLongPtrW(w, GWL_EXSTYLE);
                let tool = WS_EX_TOOLWINDOW as isize;
                if (s & tool != 0) != away {
                    ShowWindow(w, SW_HIDE);
                    SetWindowLongPtrW(w, GWL_EXSTYLE, s ^ tool);
                    ShowWindow(w, SW_SHOWNA);
                }
            }
        }
    }

    pub fn raise(pid: u32) {
        if std::env::var_os("VELA_TEST_WINDOW").is_some() {
            return;
        }
        if let Some((w, _)) = windows(pid).into_iter().find(|w| !w.1) {
            unsafe {
                if IsIconic(w) != 0 {
                    ShowWindow(w, SW_RESTORE);
                }
                SetForegroundWindow(w);
            }
        }
    }

    pub fn on_screen(left: i32, top: i32, width: i32, height: i32) -> bool {
        let r = RECT { left, top, right: left + width, bottom: top + height };
        unsafe { !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() }
    }
}

#[cfg(windows)]
pub use os::*;

#[cfg(not(windows))]
pub fn tidy(_: u32) {}
#[cfg(not(windows))]
pub fn raise(_: u32) {}
#[cfg(not(windows))]
pub fn on_screen(_: i32, _: i32, _: i32, _: i32) -> bool {
    true
}
