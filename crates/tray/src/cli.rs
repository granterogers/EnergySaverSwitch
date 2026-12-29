//! Command line, including recovery that works without any window.
use std::process::ExitCode;
use tm_core::catalog::CATALOG;
use tm_core::command::Command;
use tm_core::config::{probe, Capability, Config, Paths, POWER_SAVING_ID};
use tm_core::engine::{Engine, Intent, Line, Outcome, Report};
use tm_core::SettingId;

const HELP: &str = "Travel Mode

  travelmode                 Start the tray icon
  travelmode --on            Switch Power Saving on
  travelmode --restore       Switch it off and put the original settings back
  travelmode --status        Show what this computer supports. Changes nothing.
  travelmode --apps        Watch for ten seconds which apps cost the most
  travelmode --update        Look for a new version now
  travelmode --quit          Restore and stop the tray icon
  travelmode --uninstall     Restore, stop the tray icon and remove the sign-in entry

The commands that change settings return 0 on success and 2 if a change
failed. Settings this computer does not support are skipped, not failures.";

pub fn describe(r: &Report) -> String {
    let mut lines: Vec<String> = Vec::new();
    let app = |l: &&Line| l.key.setting == SettingId::ProcessEfficiency;
    for l in r.0.iter().filter(|l| !app(l)) {
        let s = l.key.setting;
        let text = match &l.outcome {
            Outcome::Applied(v) => format!("set to {}", s.describe(*v)),
            Outcome::AlreadySet(v) => format!("already {}", s.describe(*v)),
            Outcome::Restored(v) => format!("restored to {}", s.describe(*v)),
            Outcome::KeptYourChange(v) => format!("kept at {}, which you chose", s.describe(*v)),
            Outcome::Skipped(e) => format!("skipped. {e}"),
            Outcome::Failed(e) => format!("not changed. {e}"),
            Outcome::Unresolved(e) => format!("NOT RESTORED. {e}"),
        };
        let scope = match l.key.scope {
            tm_core::Scope::External => " (plugged in)",
            tm_core::Scope::Battery => " (on battery)",
            tm_core::Scope::Device => "",
        };
        lines.push(format!("{}{scope}: {text}", s.def().name));
    }
    // One line per app would bury the rest.
    let count = |f: fn(&Outcome) -> bool| r.0.iter().filter(app).filter(|l| f(&l.outcome)).count();
    for (n, text) in [
        (count(|o| matches!(o, Outcome::Applied(_))), "slowed down"),
        (count(|o| matches!(o, Outcome::Restored(_))), "back to normal"),
        (count(|o| matches!(o, Outcome::Unresolved(_))), "NOT RESTORED"),
    ] {
        if n > 0 {
            lines.push(format!("Background apps: {n} {text}"));
        }
    }
    lines.join("\n")
}

/// Works directly on the settings. The caller holds the single-instance lock.
fn direct(id: &str) -> std::io::Result<Report> {
    let paths = Paths::discover();
    let config = Config::load(&paths.config()).unwrap_or_default();
    let mut engine = Engine::open(paths.state())?;
    let mut profile = (id != "normal").then(|| config.saving().clone());
    if let Some(p) = &mut profile {
        // Without the tray nobody can ask about a new refresh rate, and nobody
        // notices when another app comes to the front.
        if engine.state.confirmed_hz != p.settings.get(&SettingId::RefreshRate).map_or(0, |c| c.amount()) {
            p.settings.remove(&SettingId::RefreshRate);
        }
        p.settings.remove(&SettingId::ProcessEfficiency);
    }
    engine.state.boost = None;
    engine.activate(&*tm_win::backend(), profile.as_ref(), Intent::Explicit)
}

fn finish(r: std::io::Result<Report>) -> ExitCode {
    match r {
        Ok(r) if r.0.is_empty() => {
            println!("Nothing to change. Your original settings are in place.");
            ExitCode::SUCCESS
        }
        Ok(r) => {
            println!("{}", describe(&r));
            ExitCode::from(if r.problems() == 0 { 0 } else { 2 })
        }
        Err(e) => {
            eprintln!("Travel Mode could not finish: {e}");
            ExitCode::from(2)
        }
    }
}

/// Hand the request to the tray if it runs, otherwise do the work here.
fn switch(id: &str, command: Command) -> ExitCode {
    #[cfg(windows)]
    let _lock = match crate::shell::lock() {
        Some(l) => l,
        None if tm_win::send_command(&command) => {
            println!("The running tray icon is making the change.");
            return ExitCode::SUCCESS;
        }
        None => {
            eprintln!("Travel Mode is running but not responding. End travelmode.exe in Task Manager and try again.");
            return ExitCode::from(2);
        }
    };
    #[cfg(not(windows))]
    let _ = command;
    finish(direct(id))
}

fn quit() -> ExitCode {
    #[cfg(windows)]
    {
        if crate::shell::lock().is_none() && tm_win::send_command(&Command::RestoreAndQuit) {
            for _ in 0..200 {
                if crate::shell::lock().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    // Repeats harmlessly if the tray already restored everything.
    switch("normal", Command::Restore)
}

fn uninstall() -> ExitCode {
    let code = quit();
    if let Err(e) = tm_win::set_autostart(false) {
        eprintln!("The sign-in entry could not be removed: {e}");
    }
    code
}

/// Helper for the tray, which reads the file. Other people get the names too.
fn apps() -> ExitCode {
    let found = tm_win::apps_use(std::time::Duration::from_secs(10));
    let saved = found.save(&Paths::discover().apps());
    match (found.chip.as_str(), found.on_chip.as_slice()) {
        ("", _) => println!("This computer has no second graphics chip, or Windows does not say what uses it."),
        (chip, []) => println!("No app is using the {chip} chip."),
        (chip, on) => println!("Using the {chip} chip: {}", on.join(", ")),
    }
    let heavy: Vec<String> = found.heavy.iter().map(|h| format!("{} ({})", h.name(), h.why(&found.chip))).collect();
    println!("Working hardest: {}", if heavy.is_empty() { "nothing much".into() } else { heavy.join(", ") });
    ExitCode::from(if saved.is_ok() { 0 } else { 2 })
}

fn status() -> ExitCode {
    let b = tm_win::backend();
    println!("Travel Mode {}", env!("CARGO_PKG_VERSION"));
    if tm_win::is_simulated() {
        println!("SIMULATED LAPTOP: this is not Windows.");
    }
    println!("Power plan: {}", tm_win::active_scheme().unwrap_or("unavailable".into()));
    println!("Power mode in effect: {}\n", tm_win::effective_power_mode().unwrap_or("unavailable".into()));
    for d in CATALOG.iter().filter(|d| d.id != tm_core::SettingId::ProcessEfficiency) {
        let text = match probe(&*b, d.id) {
            Capability::Available => {
                let scopes: &[_] = if d.id.is_scoped() {
                    &[(tm_core::Scope::Battery, "battery "), (tm_core::Scope::External, "plugged in ")]
                } else {
                    &[(tm_core::Scope::Device, "")]
                };
                let mut parts = Vec::new();
                for t in b.targets(d.id).unwrap_or_default() {
                    for (scope, label) in scopes {
                        let key = tm_core::Key { setting: d.id, scope: *scope, target: t.clone() };
                        let v = b.read(&key).map_or_else(|e| e.to_string(), |v| d.id.describe(v));
                        parts.push(format!("{label}{v}"));
                    }
                }
                parts.join(", ")
            }
            Capability::Unavailable(e) => format!("- {e}"),
        };
        println!("{:<42} {text}", d.name);
    }
    let rates: Vec<String> = tm_win::refresh_rates().iter().map(|r| format!("{r} Hz")).collect();
    println!("{:<42} {}", "Refresh rates offered", rates.join(", "));
    let r = tm_win::read_battery();
    let wh = |v: Option<u64>| v.map_or("unknown".into(), |v| format!("{:.1} Wh", v as f64 / 1000.0));
    println!("\nBattery level: {}", r.percent.map_or("unknown".into(), |p| format!("{p}%")));
    println!("Battery charge: {} of {}, {} when new", wh(r.remaining_mwh), wh(r.full_mwh), wh(r.rated_mwh));
    println!("Charge cycles: {}", r.cycles.map_or("unknown".into(), |c| c.to_string()));
    println!("Power now: {}", r.rate_mw.map_or("unknown".into(), |m| format!("{:+.1} W (minus means discharging)", m as f64 / 1000.0)));
    let yes = |v: Option<bool>| v.map_or("unknown", |v| if v { "yes" } else { "no" });
    println!("External power: {}. Energy Saver on: {}.", yes(r.on_external_power), yes(r.energy_saver));
    ExitCode::SUCCESS
}

pub fn run(args: &[String]) -> ExitCode {
    #[cfg(windows)]
    crate::shell::attach_console();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a[..] {
        ["--restore"] => switch("normal", Command::Restore),
        ["--on"] => switch(POWER_SAVING_ID, Command::Activate(POWER_SAVING_ID.into())),
        ["--status"] => status(),
        ["--update"] => {
            let sent = tm_win::send_command(&Command::Update);
            println!("{}", if sent { "Checking. The answer appears as a notification." } else { "Start Travel Mode first." });
            ExitCode::from(if sent { 0 } else { 2 })
        }
        ["--apps"] | ["--graphics"] => apps(),
        ["--quit"] => quit(),
        ["--uninstall"] => uninstall(),
        _ => {
            println!("{HELP}");
            ExitCode::from(u8::from(a != ["--help"]))
        }
    }
}
