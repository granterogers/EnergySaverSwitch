//! Battery readings straight from the battery driver interface.
use crate::os::read_battery_status_only;
use std::ffi::c_void;
use std::time::Duration;
use tm_core::battery::{RawBattery, Reading};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::IO::DeviceIoControl;

pub fn read_battery() -> Reading {
    let mut r = Reading::combine(&batteries());
    let (ac, saver) = read_battery_status_only();
    r.on_external_power = ac;
    r.energy_saver = saver;
    r
}

fn batteries() -> Vec<RawBattery> {
    let mut out = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(Some(&GUID_DEVICE_BATTERY), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return out;
        };
        for i in 0..16 {
            let mut d = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVICE_BATTERY, i, &mut d).is_err() {
                break;
            }
            let mut need = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &d, None, 0, Some(&mut need), None);
            if need == 0 {
                continue;
            }
            // u64 storage keeps the variable-length structure aligned.
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &d, Some(detail), need, None, None).is_err() {
                continue;
            }
            let path = PCWSTR(&raw const (*detail).DevicePath as *const u16);
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            if let Ok(h) = CreateFileW(path, (GENERIC_READ | GENERIC_WRITE).0, share, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) {
                out.extend(query(h));
                let _ = CloseHandle(h);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

unsafe fn ioctl<I, O>(h: HANDLE, code: u32, input: &I, output: &mut O) -> windows::core::Result<()> {
    let mut n = 0;
    DeviceIoControl(
        h, code,
        Some(input as *const I as *const c_void), size_of::<I>() as u32,
        Some(output as *mut O as *mut c_void), size_of::<O>() as u32,
        Some(&mut n), None,
    )
}

const RELATIVE: u32 = 0x4000_0000;
const SYSTEM: u32 = 0x8000_0000;
const SHORT_TERM: u32 = 0x2000_0000;

unsafe fn query(h: HANDLE) -> Option<RawBattery> {
    let (wait, mut tag) = (0u32, 0u32);
    ioctl(h, IOCTL_BATTERY_QUERY_TAG, &wait, &mut tag).ok()?;
    if tag == 0 {
        return None; // empty bay
    }
    let q = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryInformation, AtRate: 0 };
    let mut info = BATTERY_INFORMATION::default();
    ioctl(h, IOCTL_BATTERY_QUERY_INFORMATION, &q, &mut info).ok()?;
    // Skip mice, headsets and external UPS units.
    if info.Capabilities & SYSTEM == 0 || info.Capabilities & SHORT_TERM != 0 {
        return None;
    }
    let ask = BATTERY_WAIT_STATUS { BatteryTag: tag, ..Default::default() };
    let mut st = BATTERY_STATUS::default();
    ioctl(h, IOCTL_BATTERY_QUERY_STATUS, &ask, &mut st).ok()?;
    Some(RawBattery {
        relative: info.Capabilities & RELATIVE != 0,
        capacity: st.Capacity,
        full: info.FullChargedCapacity,
        rated: info.DesignedCapacity,
        rate: st.Rate,
        cycles: info.CycleCount,
    })
}

/// The mode Windows is really using, after Energy Saver and other overrides.
pub fn effective_power_mode() -> Option<String> {
    type Tx = std::sync::mpsc::Sender<i32>;
    unsafe extern "system" fn callback(mode: EFFECTIVE_POWER_MODE, ctx: *const c_void) {
        let _ = (*(ctx as *const Tx)).send(mode.0);
    }
    let (tx, rx) = std::sync::mpsc::channel::<i32>();
    let tx: Box<Tx> = Box::new(tx);
    let mut handle = std::ptr::null_mut();
    let mode = unsafe {
        PowerRegisterForEffectivePowerModeNotifications(EFFECTIVE_POWER_MODE_V2, Some(callback), Some(&*tx as *const Tx as *const c_void), &mut handle).ok()?;
        let m = rx.recv_timeout(Duration::from_millis(1500)).ok();
        // Waits for callbacks in flight, so `tx` outlives them.
        let _ = PowerUnregisterFromEffectivePowerModeNotifications(handle);
        m?
    };
    Some(match mode {
        0 => "Energy Saver".into(),
        1 => "Best power efficiency".into(),
        2 => "Balanced".into(),
        3 => "High performance".into(),
        4 => "Best performance".into(),
        5 => "Game Mode".into(),
        6 => "Mixed reality".into(),
        n => format!("Mode {n}"),
    })
}
