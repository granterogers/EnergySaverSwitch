//! Wi-Fi, Bluetooth and mobile broadband switches.
use crate::os::map;
use std::sync::OnceLock;
use tm_core::{backend::BackendError, SettingId};
use windows::Devices::Radios::*;

type R<T> = Result<T, BackendError>;

fn all(id: SettingId) -> R<Vec<(String, Radio)>> {
    let kind = match id {
        SettingId::WifiRadio => RadioKind::WiFi,
        SettingId::BluetoothRadio => RadioKind::Bluetooth,
        SettingId::MobileRadio => RadioKind::MobileBroadband,
        _ => return Err(BackendError::Unsupported),
    };
    let list = Radio::GetRadiosAsync().and_then(|a| a.join()).map_err(map)?;
    let mut out = Vec::new();
    for r in list {
        if r.Kind().map_err(map)? == kind {
            out.push((r.Name().map_err(map)?.to_string(), r));
        }
    }
    Ok(out)
}

pub fn names(id: SettingId) -> R<Vec<String>> {
    Ok(all(id)?.into_iter().map(|r| r.0).collect())
}

fn find(id: SettingId, name: &str) -> R<Radio> {
    all(id)?.into_iter().find(|r| r.0 == name).map(|r| r.1).ok_or(BackendError::Gone)
}

pub fn get(id: SettingId, name: &str) -> R<u32> {
    match find(id, name)?.State().map_err(map)? {
        RadioState::On => Ok(1),
        RadioState::Off => Ok(0),
        RadioState::Disabled => Err(BackendError::Denied),
        _ => Err(BackendError::Unsupported),
    }
}

fn allowed(s: RadioAccessStatus) -> R<()> {
    if s == RadioAccessStatus::Allowed { Ok(()) } else { Err(BackendError::Denied) }
}

pub fn set(id: SettingId, name: &str, v: u32) -> R<()> {
    // Windows may ask the user for consent the first time.
    static CONSENT: OnceLock<R<()>> = OnceLock::new();
    CONSENT.get_or_init(|| Radio::RequestAccessAsync().and_then(|a| a.join()).map_err(map).and_then(allowed)).clone()?;
    let state = if v == 1 { RadioState::On } else { RadioState::Off };
    // Windows answers before the radio has switched, and sometimes drops a
    // request that comes too soon after another. Wait, and ask again.
    let mut last = Ok(());
    for _ in 0..4 {
        last = find(id, name).and_then(|r| r.SetStateAsync(state).and_then(|a| a.join()).map_err(map).and_then(allowed));
        for _ in 0..10 {
            if get(id, name) == Ok(v) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }
    last
}
