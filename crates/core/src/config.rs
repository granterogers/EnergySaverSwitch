//! User configuration: profiles, rules and preferences.
use crate::backend::{Backend, BackendError};
use crate::catalog::{is_protected_process, Kind, SettingId};
use crate::rules::Rule;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 1;
pub const NORMAL_ID: &str = "normal";
pub const BALANCED_ID: &str = "balanced";
pub const ENDURANCE_ID: &str = "endurance";

/// What a profile does with a setting. A setting that is absent from the
/// profile is "leave unchanged" and is never read, written or journaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Set(u32),
    /// Use the original value unless it is higher than this.
    AtMost(u32),
    /// Lower the original by this percentage of itself.
    ReduceBy(u32),
}

impl Choice {
    /// Resolved against the original value, never the travelling one, so
    /// repeated switches cannot compound.
    pub fn resolve(self, id: SettingId, original: u32) -> u32 {
        match self {
            Choice::Set(v) => v,
            // Windows stores "never" as zero, which is the longest timeout.
            Choice::AtMost(v) if matches!(id.def().kind, Kind::Seconds(_)) && (original == 0 || v == 0) => original.max(v),
            Choice::AtMost(v) => original.min(v),
            Choice::ReduceBy(p) => original - original * p.min(100) / 100,
        }
    }
    pub fn amount(self) -> u32 {
        match self {
            Choice::Set(v) | Choice::AtMost(v) | Choice::ReduceBy(v) => v,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub settings: BTreeMap<SettingId, Choice>,
    /// Also apply to external power, which is how Windows sees a power bank.
    #[serde(default = "yes")]
    pub external_power: bool,
    /// Executables placed in Windows efficiency mode.
    #[serde(default)]
    pub efficient_apps: Vec<String>,
}
fn yes() -> bool {
    true
}

impl Profile {
    pub fn is_built_in(&self) -> bool {
        self.id == BALANCED_ID || self.id == ENDURANCE_ID
    }

    pub fn balanced() -> Self {
        use Choice::*;
        use SettingId::*;
        Profile {
            id: BALANCED_ID.into(),
            name: "Balanced".into(),
            settings: [(PowerMode, Set(0)), (Brightness, AtMost(60)), (DisplayTimeout, AtMost(180))].into(),
            external_power: true,
            efficient_apps: vec![],
        }
    }

    pub fn endurance() -> Self {
        use Choice::*;
        use SettingId::*;
        Profile {
            id: ENDURANCE_ID.into(),
            name: "Maximum Endurance".into(),
            settings: [
                (PowerMode, Set(0)),
                (Brightness, AtMost(45)), // Energy Saver dims this by a further 30%
                (DisplayTimeout, AtMost(60)),
                (EnergySaverThreshold, Set(100)),
                (ProcessorEpp, Set(85)),
                (ProcessorEppClass1, Set(85)),
            ]
            .into(),
            external_power: true,
            efficient_apps: vec![],
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.chars().count() > 40 {
            return Err("Profile names need 1 to 40 characters.".into());
        }
        if self.id.is_empty() || self.id == NORMAL_ID {
            return Err("That profile identifier is reserved.".into());
        }
        for (id, c) in &self.settings {
            let ok = match c {
                Choice::ReduceBy(v) => *id == SettingId::Brightness && *v <= 90,
                Choice::Set(v) | Choice::AtMost(v) => {
                    // A black screen is a trap, not an energy saving.
                    id.is_valid(*v) && !(*id == SettingId::Brightness && *v < 5)
                }
            };
            if !ok || *id == SettingId::ProcessEfficiency {
                return Err(format!("“{}” has a value outside its allowed range.", id.def().name));
            }
        }
        if let Some(a) = self.efficient_apps.iter().find(|a| is_protected_process(a)) {
            return Err(format!("“{a}” is a protected Windows, security or management process."));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftClick {
    #[default]
    Menu,
    Toggle,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerBank {
    pub name: String,
    pub capacity_wh: f64,
    pub efficiency_percent: u32,
    pub charge_percent: u32,
    pub max_output_w: u32,
}
impl Default for PowerBank {
    fn default() -> Self {
        PowerBank { name: "Power bank".into(), capacity_wh: 99.0, efficiency_percent: 85, charge_percent: 100, max_output_w: 100 }
    }
}
impl PowerBank {
    /// Energy expected to reach the laptop. An assumption, not a measurement.
    pub fn usable_wh(&self) -> f64 {
        self.capacity_wh * f64::from(self.efficiency_percent) / 100.0 * f64::from(self.charge_percent) / 100.0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub profiles: Vec<Profile>,
    /// Used by left-click toggle until a Travel profile has been used.
    pub default_travel: String,
    pub rules: Vec<Rule>,
    pub left_click: LeftClick,
    pub theme: Theme,
    pub notify_on_switch: bool,
    /// Put the original settings back when the app exits.
    pub restore_on_exit: bool,
    /// Seconds between battery samples while on battery.
    pub sample_seconds: u32,
    pub reserve_percent: u32,
    pub rule_cooldown_seconds: u32,
    pub record_csv: bool,
    pub power_banks: Vec<PowerBank>,
    /// Apps offered under "boost until this app closes".
    pub boost_apps: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            profiles: vec![Profile::balanced(), Profile::endurance()],
            default_travel: BALANCED_ID.into(),
            rules: vec![],
            left_click: LeftClick::Menu,
            theme: Theme::System,
            notify_on_switch: true,
            restore_on_exit: true,
            sample_seconds: 30,
            reserve_percent: 5,
            rule_cooldown_seconds: 60,
            record_csv: false,
            power_banks: vec![],
            boost_apps: vec![],
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> io::Result<Config> {
        let Some(raw) = store::load::<serde_json::Value>(path)? else {
            return Ok(Config::default());
        };
        let version = raw.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
        if version > u64::from(CONFIG_VERSION) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "The configuration was written by a newer version of Travel Mode.",
            ));
        }
        // Later schema changes migrate `raw` here, one version at a time.
        let mut c: Config = serde_json::from_value(raw)?;
        c.version = CONFIG_VERSION;
        c.repair();
        Ok(c)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        store::save(path, self)
    }

    /// Keeps hand-edited files from producing an unusable app.
    fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.profiles.retain(|p| p.validate().is_ok() && seen.insert(p.id.clone()));
        for built_in in [Profile::endurance(), Profile::balanced()] {
            if !seen.contains(&built_in.id) {
                self.profiles.insert(0, built_in);
            }
        }
        self.sample_seconds = self.sample_seconds.clamp(10, 600);
        self.reserve_percent = self.reserve_percent.min(50);
        self.rule_cooldown_seconds = self.rule_cooldown_seconds.clamp(10, 3600);
        if self.profile(&self.default_travel).is_none() {
            self.default_travel = BALANCED_ID.into();
        }
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn display_name(&self, id: &str) -> String {
        if id == NORMAL_ID {
            return "Normal Mode".into();
        }
        self.profile(id).map_or_else(
            || "Travel Mode".into(),
            |p| if p.is_built_in() { format!("Travel Mode — {}", p.name) } else { p.name.clone() },
        )
    }

    /// Adds a profile under a fresh identifier and name; returns the identifier.
    pub fn add_profile(&mut self, mut p: Profile) -> Result<String, String> {
        let n = (1..).find(|n| self.profile(&format!("custom-{n}")).is_none()).unwrap();
        p.id = format!("custom-{n}");
        let base = p.name.trim().to_string();
        let mut k = 1;
        while self.profiles.iter().any(|q| q.name == p.name) {
            k += 1;
            p.name = format!("{} {k}", base.chars().take(36).collect::<String>());
        }
        p.validate()?;
        let id = p.id.clone();
        self.profiles.push(p);
        Ok(id)
    }

    pub fn delete_profile(&mut self, id: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.id != id || p.is_built_in());
        let removed = self.profiles.len() < before;
        if removed {
            self.rules.retain(|r| r.profile != id);
            if self.default_travel == id {
                self.default_travel = BALANCED_ID.into();
            }
        }
        removed
    }
}

/// The shareable part of a profile. Holds no machine or personal data beyond
/// the app names the user typed.
#[derive(Serialize, Deserialize)]
struct Exported {
    travel_mode_profile: u32,
    profile: Profile,
}

pub fn export_profile(p: &Profile) -> String {
    serde_json::to_string_pretty(&Exported { travel_mode_profile: CONFIG_VERSION, profile: p.clone() })
        .expect("profiles serialise")
}

pub fn import_profile(text: &str) -> Result<Profile, String> {
    let e: Exported = serde_json::from_str(text).map_err(|_| "This is not a Travel Mode profile.")?;
    if e.travel_mode_profile > CONFIG_VERSION {
        return Err("This profile needs a newer version of Travel Mode.".into());
    }
    let mut p = e.profile;
    p.id = "imported".into();
    p.validate()?;
    Ok(p)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capability {
    Available,
    Unavailable(BackendError),
}

/// Read-only probe of one setting.
pub fn probe(b: &dyn Backend, id: SettingId) -> Capability {
    use crate::backend::{Key, Scope};
    let scope = if id.is_scoped() { Scope::Battery } else { Scope::Device };
    let r = b.targets(id).and_then(|t| {
        let target = t.into_iter().next().ok_or(BackendError::Unsupported)?;
        b.read(&Key { setting: id, scope, target })
    });
    match r {
        Ok(_) => Capability::Available,
        Err(e) => Capability::Unavailable(e),
    }
}

/// Where everything is stored. A `portable.txt` beside the program keeps data
/// in the program folder.
#[derive(Clone, Debug)]
pub struct Paths {
    pub dir: PathBuf,
}
impl Paths {
    pub fn discover() -> Paths {
        if let Some(d) = std::env::var_os("TRAVELMODE_DATA") {
            return Paths { dir: d.into() };
        }
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            if d.join("portable.txt").exists() {
                return Paths { dir: d.join("data") };
            }
        }
        let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
        Paths { dir: base.join("TravelMode").join("data") }
    }
    pub fn config(&self) -> PathBuf {
        self.dir.join("config.json")
    }
    pub fn state(&self) -> PathBuf {
        self.dir.join("state.json")
    }
    pub fn usage(&self) -> PathBuf {
        self.dir.join("usage.json")
    }
    pub fn csv(&self) -> PathBuf {
        self.dir.join("samples.csv")
    }
}
