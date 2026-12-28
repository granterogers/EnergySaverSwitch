//! Access to Windows. Only documented interfaces are used, and nothing here
//! needs administrator rights. On other systems a simulated laptop stands in
//! so the interface can be previewed and tested.
use tm_core::battery::Reading;
use tm_core::command::Command;
use tm_core::Backend;

#[derive(Clone, Debug, Default)]
pub struct GpuReport {
    pub adapters: Vec<Adapter>,
    pub note: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Adapter {
    pub name: String,
    pub dedicated_mb: u64,
    pub busy_percent: f64,
    /// Process name and dedicated graphics memory in MB.
    pub apps: Vec<(String, u64)>,
}

#[cfg(windows)]
mod display;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod os;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod radio;
#[cfg(windows)]
mod scheme;
#[cfg(windows)]
mod telemetry;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod window;
#[cfg(windows)]
mod wmi;

#[cfg(windows)]
pub use {os::*, update::*, window::*};

#[cfg(not(windows))]
mod preview;
#[cfg(not(windows))]
pub use preview::*;

#[allow(dead_code)]
fn _facade_is_complete() {
    let _: fn() -> Box<dyn Backend> = backend;
    let _: fn() -> Reading = read_battery;
    let _: fn(&Command) -> bool = send_command;
    let _: fn() -> Vec<u32> = refresh_rates;
    let _: fn() -> GpuReport = gpu_report;
    let _: fn() -> Option<String> = effective_power_mode;
    let _: fn() -> Option<String> = active_scheme;
    let _: fn(&str) = open_uri;
    let _: fn() -> bool = autostart_enabled;
    let _: fn(bool) -> std::io::Result<()> = set_autostart;
    let _: fn() -> Vec<String> = running_apps;
    let _: fn() -> bool = is_simulated;
    let _: fn() -> bool = tray_running;
    let _: fn() -> Option<u32> = average_mw;
    let _: fn() = start_tray;
    let _: fn(&str) -> bool = bring_forward;
    let _: fn() -> Option<[i32; 4]> = work_area;
    let _: fn(&str) = round_corners;
    let _: fn(&str, [u8; 3], bool) = color_title_bar;
}
