//! Small helpers for our own windows.
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::SS_BITMAP;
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

/// Puts a window of ours in the corner above the clock and shows it from `top`
/// down. All in pixels.
pub fn place(title: &str, width: i32, height: i32, top: i32, margin: i32, radius: i32) -> bool {
    let Some(h) = find(title) else { return false };
    let mut r = RECT::default();
    unsafe {
        // Windows' own frame would show around the edge.
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);
        let ok = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default()).is_ok()
            && SetWindowPos(h, None, r.right - width - margin, r.bottom - height - margin, width, height, SWP_NOZORDER | SWP_NOACTIVATE).is_ok();
        reveal(title, top, width, height, radius);
        ok
    }
}

/// Shows only the window below `top`, with rounded corners. The rest is not
/// there for the mouse either. Only while something moves: tools that outline
/// windows go by their full size.
pub fn reveal(title: &str, top: i32, width: i32, height: i32, radius: i32) {
    let Some(h) = find(title) else { return };
    unsafe {
        // The region ends one pixel before its right and bottom edges.
        let region = CreateRoundRectRgn(0, top, width + 1, height + 1, 2 * radius, 2 * radius);
        SetWindowRgn(h, Some(region), true); // Windows owns the region now
    }
}

/// A still picture of the lowest part of a window of ours, on top of it until
/// dropped. A window whose size changes shows its old picture stretched until
/// it has drawn a new one, and this hides that. Use it on the window's thread.
pub struct Cover(HWND, HBITMAP);

pub fn cover(title: &str, height: i32, radius: i32) -> Option<Cover> {
    let h = visible(title)?;
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r).ok()?;
        let (x, y, width) = (r.left, r.bottom - height, r.right - r.left);
        let screen = GetDC(None);
        let copy = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(copy, bitmap.into());
        let copied = BitBlt(copy, 0, 0, width, height, Some(screen), x, y, SRCCOPY).is_ok();
        SelectObject(copy, old);
        let _ = DeleteDC(copy);
        ReleaseDC(None, screen);
        let style = WS_POPUP | WINDOW_STYLE(SS_BITMAP.0);
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let window = copied.then(|| CreateWindowExW(ex, w!("STATIC"), None, style, x, y, width, height, None, None, None, None).ok()).flatten();
        let Some(window) = window else {
            let _ = DeleteObject(bitmap.into());
            return None;
        };
        let c = Cover(window, bitmap);
        SendMessageW(window, STM_SETIMAGE, Some(WPARAM(IMAGE_BITMAP.0 as usize)), Some(LPARAM(bitmap.0 as isize)));
        SetWindowRgn(window, Some(CreateRoundRectRgn(0, 0, width + 1, height + 1, 2 * radius, 2 * radius)), false);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(window);
        let _ = DwmFlush(); // on the screen before anything changes below it
        Some(c)
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmFlush(); // the picture below has arrived
            let _ = DestroyWindow(self.0);
            let _ = DeleteObject(self.1.into());
        }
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
