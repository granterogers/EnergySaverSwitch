//! Power plan values and the Windows 11 power mode.
use std::sync::OnceLock;
use tm_core::backend::{BackendError, Scope};
use windows::core::{s, w, GUID, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Power::*;

type R<T> = Result<T, BackendError>;

fn check(code: u32) -> R<()> {
    match WIN32_ERROR(code) {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED | ERROR_ACCESS_DISABLED_BY_POLICY => Err(BackendError::Denied),
        ERROR_FILE_NOT_FOUND | ERROR_NOT_SUPPORTED => Err(BackendError::Unsupported),
        e => Err(BackendError::Failed(e.to_hresult().message())),
    }
}

fn parse(target: &str) -> R<GUID> {
    u128::from_str_radix(&target.replace('-', ""), 16)
        .map(GUID::from_u128)
        .map_err(|_| BackendError::Failed("unreadable plan identifier".into()))
}

fn active_guid() -> R<GUID> {
    unsafe {
        let mut p = std::ptr::null_mut();
        check(PowerGetActiveScheme(None, &mut p).0)?;
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p as *mut _)));
        Ok(g)
    }
}

pub fn active() -> R<String> {
    let h = format!("{:032x}", active_guid()?.to_u128());
    Ok(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

pub fn active_name() -> Option<String> {
    let g = active_guid().ok()?;
    let mut buf = [0u16; 256];
    let mut len = 512u32;
    unsafe { check(PowerReadFriendlyName(None, Some(&g), None, None, Some(buf.as_mut_ptr() as *mut u8), &mut len).0).ok()? };
    unsafe { PWSTR(buf.as_mut_ptr()).to_string().ok() }
}

pub fn read(scheme: &str, sub: u128, set: u128, scope: Scope) -> R<u32> {
    let (g, sub, set) = (parse(scheme)?, GUID::from_u128(sub), GUID::from_u128(set));
    let mut v = 0;
    unsafe {
        check(match scope {
            Scope::External => PowerReadACValueIndex(None, Some(&g), Some(&sub), Some(&set), &mut v).0,
            _ => PowerReadDCValueIndex(None, Some(&g), Some(&sub), Some(&set), &mut v),
        })?;
    }
    Ok(v)
}

pub fn write(scheme: &str, sub: u128, set: u128, scope: Scope, v: u32) -> R<()> {
    let (g, sub, set) = (parse(scheme)?, GUID::from_u128(sub), GUID::from_u128(set));
    unsafe {
        let access = if scope == Scope::External { ACCESS_AC_POWER_SETTING_INDEX } else { ACCESS_DC_POWER_SETTING_INDEX };
        // Group Policy overrides are reported here rather than by the write.
        if PowerSettingAccessCheck(access, Some(&set)) != ERROR_SUCCESS {
            return Err(BackendError::Denied);
        }
        check(match scope {
            Scope::External => PowerWriteACValueIndex(None, &g, Some(&sub), Some(&set), v).0,
            _ => PowerWriteDCValueIndex(None, &g, Some(&sub), Some(&set), v),
        })
    }
}

/// Windows picks up edited values when the current plan is activated again.
pub fn reapply_active() -> R<()> {
    let g = active_guid()?;
    unsafe { check(PowerSetActiveScheme(None, Some(&g)).0) }
}

type GetMode = unsafe extern "system" fn(*mut GUID) -> u32;
type SetMode = unsafe extern "system" fn(*const GUID) -> u32;
struct ModeApi {
    get_ac: GetMode,
    get_dc: GetMode,
    set_ac: SetMode,
    set_dc: SetMode,
}

/// Looked up at run time because older Windows versions do not export them.
fn mode_api() -> R<&'static ModeApi> {
    static API: OnceLock<Option<ModeApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let lib = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        type Raw = unsafe extern "system" fn() -> isize;
        // SAFETY: signatures follow powrprof.h.
        Some(ModeApi {
            get_ac: std::mem::transmute::<Raw, GetMode>(GetProcAddress(lib, s!("PowerGetUserConfiguredACPowerMode"))?),
            get_dc: std::mem::transmute::<Raw, GetMode>(GetProcAddress(lib, s!("PowerGetUserConfiguredDCPowerMode"))?),
            set_ac: std::mem::transmute::<Raw, SetMode>(GetProcAddress(lib, s!("PowerSetUserConfiguredACPowerMode"))?),
            set_dc: std::mem::transmute::<Raw, SetMode>(GetProcAddress(lib, s!("PowerSetUserConfiguredDCPowerMode"))?),
        })
    })
    .as_ref()
    .ok_or(BackendError::Unsupported)
}

const MODES: [GUID; 3] = [
    GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
    GUID::from_u128(0),
    GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
];

pub fn power_mode_supported() -> R<()> {
    mode_api().map(|_| ())
}

pub fn power_mode(scope: Scope) -> R<u32> {
    let api = mode_api()?;
    let mut g = GUID::zeroed();
    check(unsafe { if scope == Scope::External { (api.get_ac)(&mut g) } else { (api.get_dc)(&mut g) } })?;
    // An unknown mode could not be put back, so do not touch it.
    MODES.iter().position(|m| *m == g).map(|i| i as u32).ok_or_else(|| BackendError::Failed("unrecognised power mode".into()))
}

pub fn set_power_mode(scope: Scope, v: u32) -> R<()> {
    let api = mode_api()?;
    let g = MODES.get(v as usize).ok_or(BackendError::Unsupported)?;
    check(unsafe { if scope == Scope::External { (api.set_ac)(g) } else { (api.set_dc)(g) } })
}
