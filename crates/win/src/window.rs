//! Small helpers for our own windows.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::UI::WindowsAndMessaging::*;

fn find(title: &str) -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(title)).ok().filter(|h| !h.is_invalid()) }
}

fn visible(title: &str) -> Option<HWND> {
    find(title).filter(|h| unsafe { IsWindowVisible(*h).as_bool() })
}
pub fn is_open(title: &str) -> bool {
    visible(title).is_some()
}

/// Shows a window of ours that is already open.
pub fn bring_forward(title: &str) -> bool {
    let Some(h) = visible(title) else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    true
}

/// Puts a window of ours in the corner above the clock, in pixels. Position and
/// size change in one step, so the bottom edge holds still while it grows.
pub fn place(title: &str, width: i32, height: i32, margin: i32) -> bool {
    let Some(h) = find(title) else { return false };
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default()).is_ok()
            && SetWindowPos(h, None, r.right - width - margin, r.bottom - height - margin, width, height, SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
    }
}

/// Whether the user lets Windows animate things.
pub fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default());
    }
    on.as_bool()
}

/// Matches the corners of other Windows 11 pop-ups.
pub fn round_corners(title: &str) {
    if let Some(h) = find(title) {
        let v = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &v as *const _ as *const _, size_of_val(&v) as u32);
        }
    }
}
