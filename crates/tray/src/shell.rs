//! Small Win32 helpers.
use tm_core::icon::{self, Mark};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::{ShellExecuteW, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn attach_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Held by whichever process may change settings.
pub struct Lock(HANDLE);
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub fn lock() -> Option<Lock> {
    unsafe {
        let h = CreateMutexW(None, false, w!("Local\\TravelMode.Engine")).ok()?;
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        let l = Lock(h);
        (!existed).then_some(l)
    }
}

pub fn taskbar_is_light() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut n),
        )
        .is_ok()
            && v == 1
    }
}

pub fn make_icon(mark: Mark) -> Option<HICON> {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let line = if taskbar_is_light() { icon::DARK } else { icon::WHITE };
        let mut px = icon::render(size as u32, mark, line);
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
        CreateIcon(None, size, size, 1, 32, mask.as_ptr(), px.as_ptr()).ok()
    }
}

pub fn copy_text(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let max = dst.len() - 1;
    for (d, c) in dst[..max].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
}

pub fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

pub fn message(text: &str, warning: bool) {
    unsafe {
        let icon = if warning { MB_ICONWARNING } else { MB_ICONINFORMATION };
        MessageBoxW(None, &HSTRING::from(text), w!("Travel Mode"), MB_OK | icon | MB_SETFOREGROUND);
    }
}

pub fn open_settings() {
    let Ok(exe) = std::env::current_exe() else { return };
    let path = HSTRING::from(exe.with_file_name("travelmode-settings.exe").as_os_str());
    let r = unsafe { ShellExecuteW(None, w!("open"), &path, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as usize <= 32 {
        message("The window could not be opened. Reinstalling Travel Mode should fix this.", true);
    }
}

const CONFIRM_SECONDS: usize = 15;

/// Ask whether a display change looks right. No answer means no.
pub fn confirm_display() -> bool {
    unsafe extern "system" fn tick(hwnd: HWND, msg: TASKDIALOG_NOTIFICATIONS, wp: WPARAM, _: LPARAM, _: isize) -> windows::core::HRESULT {
        if msg == TDN_CREATED {
            // Nobody asked for this window, so make sure it is seen.
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(hwnd);
        }
        if msg == TDN_TIMER {
            let left = CONFIRM_SECONDS.saturating_sub(wp.0 / 1000);
            let t = HSTRING::from(format!("Its refresh rate is lower now, which saves power.\n\nGoing back in {left} seconds."));
            SendMessageW(hwnd, TDM_SET_ELEMENT_TEXT.0 as u32, Some(WPARAM(TDE_CONTENT.0 as usize)), Some(LPARAM(t.as_ptr() as isize)));
            if left == 0 {
                SendMessageW(hwnd, TDM_CLICK_BUTTON.0 as u32, Some(WPARAM(IDNO.0 as usize)), None);
            }
        }
        S_OK
    }
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_CALLBACK_TIMER | TDF_ALLOW_DIALOG_CANCELLATION,
        dwCommonButtons: TDCBF_YES_BUTTON | TDCBF_NO_BUTTON,
        pszWindowTitle: w!("Travel Mode"),
        pszMainInstruction: w!("Does the screen still look right?"),
        pszContent: w!("Its refresh rate is lower now, which saves power.\n\nGoing back in 15 seconds."),
        nDefaultButton: IDNO.0,
        pfCallback: Some(tick),
        ..Default::default()
    };
    let mut button = 0;
    unsafe { TaskDialogIndirect(&config, Some(&mut button), None, None).is_ok() && button == IDYES.0 }
}
