//! Small helpers for our own windows.
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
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

/// Puts a window of ours in the corner above the clock, in pixels.
pub fn place(title: &str, width: i32, height: i32, margin: i32) -> bool {
    let Some(h) = find(title) else { return false };
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default()).is_ok()
            && SetWindowPos(h, None, r.right - width - margin, r.bottom - height - margin, width, height, SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
    }
}

/// Shows only the window below `top`, with rounded corners. The rest is not
/// there for the mouse either. Resizing instead would stretch the picture
/// until the next one is drawn.
pub fn reveal(title: &str, top: i32, width: i32, height: i32, radius: i32) {
    let Some(h) = find(title) else { return };
    unsafe {
        // The region ends one pixel before its right and bottom edges.
        let region = CreateRoundRectRgn(0, top, width + 1, height + 1, 2 * radius, 2 * radius);
        SetWindowRgn(h, Some(region), true); // Windows owns the region now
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
