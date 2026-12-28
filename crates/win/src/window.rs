//! Small helpers for our own windows.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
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

/// Blends the title bar with the window below it.
pub fn color_title_bar(title: &str, [r, g, b]: [u8; 3], dark: bool) {
    let Some(h) = find(title) else { return };
    let (color, dark) = (u32::from_le_bytes([r, g, b, 0]), i32::from(dark));
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &color as *const _ as *const _, 4);
    }
}
