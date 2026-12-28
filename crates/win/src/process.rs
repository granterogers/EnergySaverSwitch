//! Finding apps and asking Windows to run them efficiently (EcoQoS).
use crate::os::map;
use tm_core::backend::BackendError;
use tm_core::catalog::is_protected_process;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

type R<T> = Result<T, BackendError>;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn list() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let h = Handle(h);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h.0, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            more = Process32NextW(h.0, &mut e).is_ok();
        }
    }
    out
}

pub fn all_names() -> Vec<String> {
    list().into_iter().map(|p| p.1.to_ascii_lowercase()).collect()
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
        .filter(|(_, n)| n.eq_ignore_ascii_case(exe.trim()))
        .filter_map(|(pid, n)| {
            let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
            Some(format!("{pid}:{}:{n}", created(&h).ok()?))
        })
        .collect()
}

/// Suggestions for the settings window: apps in this session we could manage.
pub fn user_apps() -> Vec<String> {
    let mut v: Vec<String> = list()
        .into_iter()
        .filter(|(pid, n)| *pid > 4 && !is_protected_process(n) && open(*pid, PROCESS_SET_INFORMATION).is_ok())
        .map(|p| p.1)
        .collect();
    v.sort_by_key(|n| n.to_ascii_lowercase());
    v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    v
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
