//! Access to Windows. Only documented interfaces are used, and nothing here
//! needs administrator rights. On other systems a simulated laptop stands in
//! so the interface can be previewed and tested.
use tm_core::battery::Reading;
use tm_core::command::Command;
use tm_core::Backend;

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
pub use {gpu::apps_use, os::*, process::{close_apps, reopen, still_running}, update::*, window::*};

#[cfg(not(windows))]
mod preview;
#[cfg(not(windows))]
pub use preview::*;

#[allow(dead_code)]
fn _facade_is_complete() {
    let _: fn() -> Box<dyn Backend> = backend;
    let _: fn() -> Reading = read_battery;
    let _: fn(std::time::Duration) -> tm_core::apps::AppsUse = apps_use;
    let _: fn(&[String], bool) -> Vec<tm_core::apps::Closed> = close_apps;
    let _: fn(&tm_core::apps::Closed) -> bool = reopen;
    let _: fn(&[String]) -> Vec<String> = still_running;
    let _: fn(&Command) -> bool = send_command;
    let _: fn() -> Vec<u32> = refresh_rates;
    let _: fn() -> Option<String> = effective_power_mode;
    let _: fn() -> Option<String> = active_scheme;
    let _: fn(&str) = open_uri;
    let _: fn() -> bool = autostart_enabled;
    let _: fn(bool) -> std::io::Result<()> = set_autostart;
    let _: fn() -> bool = is_simulated;
    let _: fn() -> bool = tray_running;
    let _: fn() -> Option<u32> = average_mw;
    let _: fn() = start_tray;
    let _: fn(&str) -> bool = bring_forward;
    let _: fn(&str, i32, i32, i32, i32, i32) -> bool = place;
    let _: fn() -> bool = animations_enabled;
    let _: fn(&str, i32, i32, i32, i32) = reveal;
}
