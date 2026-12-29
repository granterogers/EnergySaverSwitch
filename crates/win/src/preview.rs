use tm_core::apps::{AppsUse, Closed, Heavy};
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
pub fn apps_use(_: std::time::Duration) -> AppsUse {
    let h = |name: &str, cores, memory| Heavy { path: format!("C:\\Apps\\{name}.exe"), cores, graphics: 0.0, memory };
    let heavy = vec![h("GlobalAutocorrect-AI", 0.04, 3919), h("ChatGPT", 0.31, 115), h("VoiceDictation", 0.02, 633), h("Photo Studio", 0.0, 150), h("WhatsApp.Root", 0.05, 0)];
    AppsUse { chip: "NVIDIA".into(), on_chip: vec![], heavy }
}
pub fn close_apps(_: &[String], _: bool) -> Vec<Closed> {
    vec![]
}
pub fn reopen(_: &Closed) -> bool {
    true
}
pub fn still_running(paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| p.contains("WhatsApp")).cloned().collect()
}
pub fn send_command(_: &Command) -> bool {
    false
}
pub fn refresh_rates() -> Vec<u32> {
    vec![48, 60]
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
pub fn place(_: &str, _: i32, _: i32, _: i32, _: i32, _: i32) -> bool {
    false
}
pub fn animations_enabled() -> bool {
    true
}
pub fn reveal(_: &str, _: i32, _: i32, _: i32, _: i32) {}
pub struct Cover;
pub fn cover(_: &str, _: i32, _: i32) -> Option<Cover> {
    None
}
