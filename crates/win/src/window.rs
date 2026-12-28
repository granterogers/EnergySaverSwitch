//! Small helpers for our own windows.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::UI::WindowsAndMessaging::*;

fn find(title: &str) -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(title)).ok().filter(|h| !h.is_invalid()) }
}

/// Shows a window of ours that is already open.
pub fn bring_forward(title: &str) -> bool {
    let Some(h) = find(title) else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    true
}

/// Main screen without the taskbar, in pixels: left, top, right, bottom.
pub fn work_area() -> Option<[i32; 4]> {
    let mut r = RECT::default();
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default()).ok()? };
    Some([r.left, r.top, r.right, r.bottom])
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
