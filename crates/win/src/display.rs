//! Refresh rate of the built-in panel. External displays are never changed.
use tm_core::backend::BackendError;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Gdi::*;

type R<T> = Result<T, BackendError>;

/// GDI name (`\\.\DISPLAY1`) of the active built-in panel.
pub fn internal() -> R<String> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return Err(BackendError::Unsupported);
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return Err(BackendError::Unsupported);
        }
        for p in &paths[..np as usize] {
            if !matches!(
                p.targetInfo.outputTechnology,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
            ) {
                continue;
            }
            let mut n = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            n.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            n.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            n.header.adapterId = p.sourceInfo.adapterId;
            n.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut n.header) == 0 {
                return PCWSTR(n.viewGdiDeviceName.as_ptr()).to_string().map_err(|e| BackendError::Failed(e.to_string()));
            }
        }
    }
    Err(BackendError::Gone)
}

fn mode(device: &str, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe { EnumDisplaySettingsW(&HSTRING::from(device), which, &mut m).as_bool().then_some(m) }
}

/// Rates the driver lists for the resolution in use now.
pub fn rates(device: &str) -> Vec<u32> {
    let Some(now) = mode(device, ENUM_CURRENT_SETTINGS) else { return vec![] };
    let mut v: Vec<u32> = (0..)
        .map_while(|i| mode(device, ENUM_DISPLAY_SETTINGS_MODE(i)))
        .filter(|m| (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel))
        .map(|m| m.dmDisplayFrequency)
        .filter(|f| *f > 1)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

pub fn refresh_rate() -> R<u32> {
    mode(&internal()?, ENUM_CURRENT_SETTINGS).map(|m| m.dmDisplayFrequency).ok_or(BackendError::Gone)
}

pub fn set_refresh_rate(hz: u32) -> R<()> {
    let device = internal()?;
    if !rates(&device).contains(&hz) {
        return Err(BackendError::Unsupported);
    }
    let mut m = mode(&device, ENUM_CURRENT_SETTINGS).ok_or(BackendError::Gone)?;
    m.dmDisplayFrequency = hz;
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
    let name = HSTRING::from(device);
    unsafe {
        for flags in [CDS_TEST, CDS_UPDATEREGISTRY] {
            match ChangeDisplaySettingsExW(&name, Some(&m), None, flags, None) {
                DISP_CHANGE_SUCCESSFUL => {}
                DISP_CHANGE_BADMODE => return Err(BackendError::Unsupported),
                e => return Err(BackendError::Failed(format!("display change {}", e.0))),
            }
        }
    }
    Ok(())
}
