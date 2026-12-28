use crate::{Adapter, GpuReport};
use tm_core::battery::{RawBattery, Reading};
use tm_core::{command::Command, mock::Mock, Backend};

pub fn backend() -> Box<dyn Backend> {
    Box::new(Mock::laptop())
}
pub fn read_battery() -> Reading {
    let mut r = Reading::combine(&[RawBattery { relative: false, capacity: 69_153, full: 90_991, rated: 96_000, rate: -18_400, cycles: 41 }]);
    r.on_external_power = Some(false);
    r.energy_saver = Some(false);
    r
}
pub fn send_command(_: &Command) -> bool {
    false
}
pub fn refresh_rates() -> Vec<u32> {
    vec![48, 60]
}
pub fn gpu_report() -> GpuReport {
    GpuReport {
        adapters: vec![
            Adapter { name: "Integrated graphics".into(), dedicated_mb: 128, busy_percent: 4.0, apps: vec![] },
            Adapter { name: "Dedicated graphics".into(), dedicated_mb: 8192, busy_percent: 0.0, apps: vec![("example-ai.exe".into(), 4460)] },
        ],
        note: None,
    }
}
pub fn effective_power_mode() -> Option<String> {
    Some("Balanced".into())
}
pub fn active_scheme() -> Option<String> {
    Some("Balanced".into())
}
pub fn open_uri(_: &str) {}
pub fn autostart_enabled() -> bool {
    false
}
pub fn set_autostart(_: bool) -> std::io::Result<()> {
    Ok(())
}
pub fn running_apps() -> Vec<String> {
    vec!["example-sync.exe".into(), "example-launcher.exe".into()]
}
pub fn is_simulated() -> bool {
    true
}
pub fn tray_running() -> bool {
    true
}
pub fn average_mw() -> Option<u32> {
    Some(17_600)
}
pub fn start_tray() {}
pub fn bring_forward(_: &str) -> bool {
    false
}
pub fn work_area() -> Option<[i32; 4]> {
    None
}
pub fn round_corners(_: &str) {}
pub fn color_title_bar(_: &str, _: [u8; 3], _: bool) {}
