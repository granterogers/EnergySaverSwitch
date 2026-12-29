//! Finding apps and asking Windows to run them efficiently (EcoQoS).
use crate::os::map;
use tm_core::apps::{resting, Process};
use tm_core::backend::BackendError;
use windows::core::{Interface, BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetForegroundWindow, GetWindowThreadProcessId};

type R<T> = Result<T, BackendError>;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn list() -> Vec<Process> {
    let mut out = Vec::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let h = Handle(h);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h.0, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.push(Process { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name: String::from_utf16_lossy(&e.szExeFile[..len]) });
            more = Process32NextW(h.0, &mut e).is_ok();
        }
    }
    out
}

pub fn all_names() -> Vec<String> {
    list().into_iter().map(|p| p.name.to_ascii_lowercase()).collect()
}

fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> R<Handle> {
    unsafe { OpenProcess(rights, false, pid).map(Handle).map_err(map) }
}

fn created(h: &Handle) -> R<u64> {
    let mut t = [FILETIME::default(); 4];
    let [c, e, k, u] = &mut t;
    unsafe { GetProcessTimes(h.0, c, e, k, u).map_err(map)? };
    Ok(u64::from(t[0].dwHighDateTime) << 32 | u64::from(t[0].dwLowDateTime))
}

/// Instances the current user may manage. Others are left alone.
pub fn find(exe: &str) -> Vec<String> {
    list()
        .into_iter()
        .filter(|p| p.name.eq_ignore_ascii_case(exe.trim()))
        .filter_map(|p| target(&p, &open(p.pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?))
        .collect()
}

fn target(p: &Process, h: &Handle) -> Option<String> {
    Some(format!("{}:{}:{}", p.pid, created(h).ok()?, p.name))
}

/// The user's own apps that are neither in front nor using sound. Whatever
/// belongs to Windows stays as it is.
pub fn background() -> Vec<String> {
    let all = list();
    let mut busy = in_front();
    busy.extend(audible().unwrap_or_default());
    let mut windows = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut windows)) } as usize;
    let windows = String::from_utf16_lossy(&windows[..n.min(windows.len())]).to_ascii_lowercase() + "\\";
    let session = |pid| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(pid, &mut s).is_ok().then_some(s) }
    };
    let ours = session(std::process::id());
    resting(&all, &busy)
        .into_iter()
        .filter(|p| p.pid != 0 && session(p.pid) == ours)
        .filter_map(|p| {
            // Fails for anything with more rights than we have.
            let h = open(p.pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION).ok()?;
            let mut path = [0u16; 1024];
            let mut n = path.len() as u32;
            unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()? };
            let path = String::from_utf16_lossy(&path[..n as usize]).to_ascii_lowercase();
            if path.starts_with(&windows) { None } else { target(p, &h) }
        })
        .collect()
}

/// The app in front. Store apps draw inside a window that Windows owns, so the
/// windows within it count too.
fn in_front() -> Vec<u32> {
    unsafe extern "system" fn add(h: HWND, out: LPARAM) -> BOOL {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (*(out.0 as *mut Vec<u32>)).push(pid);
        true.into()
    }
    let mut out: Vec<u32> = Vec::new();
    unsafe {
        let h = GetForegroundWindow();
        if !h.is_invalid() {
            let at = LPARAM(&mut out as *mut _ as isize);
            let _ = add(h, at);
            let _ = EnumChildWindows(Some(h), Some(add), at);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Apps playing or recording sound: films, music and calls.
fn audible() -> windows::core::Result<Vec<u32>> {
    let mut out = Vec::new();
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = all.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let Ok(m) = devices.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
            let Ok(sessions) = m.GetSessionEnumerator() else { continue };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(s) = sessions.GetSession(j).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                if s.GetState() == Ok(AudioSessionStateActive) {
                    out.extend(s.GetProcessId());
                }
            }
        }
    }
    Ok(out)
}

/// The identifier includes the start time because Windows reuses process IDs.
fn resolve(target: &str, rights: PROCESS_ACCESS_RIGHTS) -> R<Handle> {
    let mut parts = target.splitn(3, ':');
    let mut num = || parts.next().and_then(|p| p.parse::<u64>().ok()).ok_or(BackendError::Gone);
    let (pid, start) = (num()? as u32, num()?);
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).map_err(|_| BackendError::Gone)?;
    if created(&h)? != start {
        return Err(BackendError::Gone);
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(h.0, &mut code).map_err(map)? };
    if code != 259 {
        return Err(BackendError::Gone); // ended, but something still holds a handle
    }
    open(pid, rights | PROCESS_QUERY_LIMITED_INFORMATION)
}

const SIZE: u32 = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;

pub fn efficiency(target: &str) -> R<u32> {
    let h = resolve(target, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
    unsafe { GetProcessInformation(h.0, ProcessPowerThrottling, &mut s as *mut _ as *mut _, SIZE).map_err(map)? };
    let speed = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
    Ok(match (s.ControlMask & speed != 0, s.StateMask & speed != 0) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 2,
    })
}

pub fn set_efficiency(target: &str, v: u32) -> R<()> {
    let h = resolve(target, PROCESS_SET_INFORMATION)?;
    let speed = if v == 1 { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: speed, StateMask: speed };
    unsafe { SetProcessInformation(h.0, ProcessPowerThrottling, &s as *const _ as *const _, SIZE).map_err(map) }
}
