use crate::{display, process, radio, scheme, wmi};
pub use crate::telemetry::{effective_power_mode, read_battery};
use std::cell::OnceCell;
use tm_core::backend::{Backend, BackendError, Key};
use tm_core::catalog::{Mechanism, SettingId};
use tm_core::command::{Command, AVERAGE_TAG, MESSAGE_TAG, WINDOW_CLASS};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_ACCESSDENIED, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoIncrementMTAUsage, CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) fn map(e: windows::core::Error) -> BackendError {
    if e.code() == E_ACCESSDENIED {
        BackendError::Denied
    } else {
        BackendError::Failed(e.message())
    }
}

struct Windows {
    wmi: OnceCell<Result<wmi::Wmi, BackendError>>,
}

impl Windows {
    /// WMI is loaded only when brightness is actually involved.
    fn wmi(&self) -> Result<&wmi::Wmi, BackendError> {
        self.wmi.get_or_init(wmi::Wmi::connect).as_ref().map_err(Clone::clone)
    }
}

/// Create on a worker thread: this joins the multithreaded COM apartment.
pub fn backend() -> Box<dyn Backend> {
    // Every change runs on a short-lived thread. When the last one that uses COM
    // ends, Windows unloads the libraries behind it, but the `windows` crate
    // keeps pointers into the one for radios and the next use would crash. So
    // hold the apartment open for as long as the program runs.
    static KEEP: std::sync::Once = std::sync::Once::new();
    KEEP.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    Box::new(Windows { wmi: OnceCell::new() })
}

impl Backend for Windows {
    fn targets(&self, id: SettingId) -> Result<Vec<String>, BackendError> {
        match id.def().mechanism {
            Mechanism::Scheme(..) => Ok(vec![scheme::active()?]),
            Mechanism::UserPowerMode => scheme::power_mode_supported().map(|()| vec!["user".into()]),
            Mechanism::MonitorBrightness => self.wmi()?.displays(),
            Mechanism::DisplayMode => display::internal().map(|_| vec!["internal".into()]).map_err(|_| BackendError::Unsupported),
            Mechanism::Radio => radio::names(id),
            Mechanism::ProcessQos => Ok(vec![]),
        }
    }
    fn read(&self, k: &Key) -> Result<u32, BackendError> {
        match k.setting.def().mechanism {
            Mechanism::Scheme(sub, set) => scheme::read(&k.target, sub, set, k.scope),
            Mechanism::UserPowerMode => scheme::power_mode(k.scope),
            Mechanism::MonitorBrightness => self.wmi()?.brightness(&k.target),
            Mechanism::DisplayMode => display::refresh_rate(),
            Mechanism::Radio => radio::get(k.setting, &k.target),
            Mechanism::ProcessQos => process::efficiency(&k.target),
        }
    }
    fn write(&self, k: &Key, v: u32) -> Result<(), BackendError> {
        match k.setting.def().mechanism {
            Mechanism::Scheme(sub, set) => scheme::write(&k.target, sub, set, k.scope, v),
            Mechanism::UserPowerMode => scheme::set_power_mode(k.scope, v),
            Mechanism::MonitorBrightness => self.wmi()?.set_brightness(&k.target, v),
            Mechanism::DisplayMode => display::set_refresh_rate(v),
            Mechanism::Radio => radio::set(k.setting, &k.target, v),
            Mechanism::ProcessQos => process::set_efficiency(&k.target, v),
        }
    }
    fn commit(&self) -> Result<(), BackendError> {
        scheme::reapply_active()
    }
    fn energy_saver_active(&self) -> bool {
        read_battery_status_only().1 == Some(true)
    }
    fn pause(&self) {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    fn wait_for_energy_saver_off(&self) {
        for _ in 0..12 {
            if !self.energy_saver_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    fn processes(&self, exe: &str) -> Vec<String> {
        process::find(exe)
    }
}

/// External power and Energy Saver flags, without touching the battery driver.
pub fn read_battery_status_only() -> (Option<bool>, Option<bool>) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return (None, None);
    }
    let ac = match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    (ac, Some(s.SystemStatusFlag == 1))
}

pub fn refresh_rates() -> Vec<u32> {
    display::internal().map(|d| display::rates(&d)).unwrap_or_default()
}
pub fn active_scheme() -> Option<String> {
    scheme::active_name()
}
/// Lower-case names of every running process.
pub fn running_names() -> Vec<String> {
    process::all_names()
}
pub fn is_simulated() -> bool {
    false
}

/// Only our own fixed links and local files reach this.
pub fn open_uri(uri: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(uri), None, None, SW_SHOWNORMAL);
    }
}

/// Returns false when the tray is not running or did not accept the request.
pub fn send_command(c: &Command) -> bool {
    let Ok(body) = serde_json::to_vec(c) else { return false };
    let data = COPYDATASTRUCT { dwData: MESSAGE_TAG, cbData: body.len() as u32, lpData: body.as_ptr() as *mut _ };
    unsafe {
        let Ok(hwnd) = FindWindowW(&HSTRING::from(WINDOW_CLASS), PCWSTR::null()) else { return false };
        // The tray declines a request that lands in the middle of another one.
        for _ in 0..5 {
            let mut reply = 0usize;
            let sent = SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut reply));
            if sent.0 == 0 {
                return false;
            }
            if reply == 1 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

pub fn tray_running() -> bool {
    unsafe { FindWindowW(&HSTRING::from(WINDOW_CLASS), PCWSTR::null()).is_ok() }
}

/// The tray's smoothed discharge, which takes minutes to build up.
pub fn average_mw() -> Option<u32> {
    let data = COPYDATASTRUCT { dwData: AVERAGE_TAG, ..Default::default() };
    unsafe {
        let hwnd = FindWindowW(&HSTRING::from(WINDOW_CLASS), PCWSTR::null()).ok()?;
        let mut mw = 0usize;
        SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 500, Some(&mut mw));
        (mw > 0).then_some(mw as u32)
    }
}

pub fn start_tray() {
    if let Ok(p) = tray_path() {
        open_uri(&p.to_string_lossy());
    }
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("TravelMode");

fn tray_path() -> std::io::Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("travelmode.exe"))
}

pub fn autostart_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, VALUE, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let r = unsafe {
        if on {
            let cmd = HSTRING::from(format!("\"{}\"", tray_path()?.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, VALUE, REG_SZ.0, Some(cmd.as_ptr() as *const _), (cmd.len() as u32 + 1) * 2)
        } else if autostart_enabled() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, VALUE)
        } else {
            return Ok(());
        }
    };
    r.ok().map_err(|e| std::io::Error::other(e.message()))
}
/// Journal identifiers for running instances of an app.
pub fn process_targets(exe: &str) -> Vec<String> {
    if tm_core::catalog::is_protected_process(exe) { vec![] } else { process::find(exe) }
}
