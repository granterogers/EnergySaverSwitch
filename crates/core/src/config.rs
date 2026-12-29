//! User configuration: profiles, rules and preferences.
use crate::backend::{Backend, BackendError};
use crate::catalog::{is_protected_process, Kind, SettingId};
use crate::rules::Rule;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 5;
pub const NORMAL_ID: &str = "normal";
/// Stored in state files since 0.1, so it keeps its first name.
pub const POWER_SAVING_ID: &str = "endurance";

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

/// Stops on the slider after "Off".
pub const LEVELS: [&str; 4] = ["Light", "Medium", "Strong", "Maximum"];
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

pub fn level_name(level: u8) -> &'static str {
    LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1]
}

/// What each stop changes. Every stop saves at least as much as the one before.
pub fn level_settings(level: u8) -> BTreeMap<SettingId, Choice> {
    use Choice::*;
    use SettingId::*;
    match level {
        0 | 1 => [(PowerMode, Set(0)), (Brightness, AtMost(80)), (DisplayTimeout, AtMost(300))].into(),
        2 => [
            (PowerMode, Set(0)),
            (Brightness, AtMost(60)),
            (DisplayTimeout, AtMost(180)),
            (ProcessorEpp, Set(70)),
            (ProcessorEppClass1, Set(70)),
        ]
        .into(),
        3 => [
            (PowerMode, Set(0)),
            (Brightness, AtMost(45)), // Energy Saver, when Windows starts it, dims this by a further 30%
            (DisplayTimeout, AtMost(60)),
            (EnergySaverThreshold, Set(100)),
            (ProcessorEpp, Set(85)),
            (ProcessorEppClass1, Set(85)),
        ]
        .into(),
        _ => [
            (PowerMode, Set(0)),
            (Brightness, AtMost(30)),
            (DisplayTimeout, AtMost(60)),
            (EnergySaverThreshold, Set(100)),
            (ProcessorEpp, Set(100)),
            (ProcessorEppClass1, Set(100)),
            (ProcessorBoost, Set(0)),
            (PcieLinkPower, Set(2)),
            (WifiPowerSaving, Set(3)),
            (WifiRadio, Set(0)),
            (BluetoothRadio, Set(0)),
            (RefreshRate, AtMost(48)), // an even multiple of film's 24 frames
            (SchedulingPolicy, Set(4)),
            (ShortSchedulingPolicy, Set(4)),
            (ProcessEfficiency, Set(1)),
        ]
        .into(),
    }
}

/// Offered but off by default, because it can interrupt running work.
const SLEEP_WHEN_IDLE: (SettingId, Choice) = (SettingId::SleepTimeout, Choice::AtMost(600));

/// One tick box in the panel. It stands for one or more settings.
pub struct Tick {
    pub label: &'static str,
    /// Shown when pointed at.
    pub hint: &'static str,
    pub ids: &'static [SettingId],
}
pub const TICKS: &[Tick] = {
    use SettingId::*;
    &[
        Tick { label: "Turn Wi-Fi off", hint: "Turns the Wi-Fi radio off. It comes back when you switch power saving off.", ids: &[WifiRadio] },
        Tick { label: "Turn Bluetooth off", hint: "Turns the Bluetooth radio off, and with it a Bluetooth mouse or headset. It comes back afterwards.", ids: &[BluetoothRadio] },
        Tick { label: "Dim the screen", hint: "The screen is one of the biggest users. You can still change the brightness with the keyboard.", ids: &[Brightness] },
        Tick { label: "Turn the screen off when idle", hint: "Turns the screen off when you have not touched anything for a while. Films keep it on.", ids: &[DisplayTimeout] },
        Tick { label: "Sleep when idle", hint: "Puts the laptop to sleep when nobody uses it. This can interrupt downloads.", ids: &[SleepTimeout] },
        Tick { label: "Lower the refresh rate", hint: "Draws the screen less often. 48 times a second suits films, which have 24 pictures a second.", ids: &[RefreshRate] },
        Tick {
            label: "Slow the processor",
            hint: "No short bursts of top speed, and work goes to the small, frugal cores first. Heavy work takes longer. Films and browsing are fine.",
            ids: &[
                PowerMode, ProcessorEpp, ProcessorEppClass1, ProcessorBoost, ProcessorMax, ProcessorMaxClass1, SchedulingPolicy, ShortSchedulingPolicy,
                PcieLinkPower, WifiPowerSaving,
            ],
        },
        Tick { label: "Slow down background apps", hint: "Asks Windows to run apps you are not using gently. The app in front and anything playing sound are left alone.", ids: &[ProcessEfficiency] },
        Tick { label: "Windows Energy Saver", hint: "Windows' own saver. It holds back background activity and some visual effects.", ids: &[EnergySaverThreshold] },
    ]
};

impl Profile {
    /// The one mode people switch on. Everything in it can be edited.
    pub fn power_saving() -> Self {
        Profile {
            id: POWER_SAVING_ID.into(),
            name: "Power Saving".into(),
            settings: level_settings(MAX_LEVEL),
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
            if !ok || *id == SettingId::ProcessEfficiency && *c != Choice::Set(1) {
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
    Menu,
    Toggle,
    /// Opens the slider.
    #[default]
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
    /// Last slider stop, from 1 to `MAX_LEVEL`.
    pub level: u8,
    /// Stops that were changed. The current one lives in the profile.
    pub edited_levels: BTreeMap<u8, BTreeMap<SettingId, Choice>>,
    pub rules: Vec<Rule>,
    pub left_click: LeftClick,
    pub theme: Theme,
    pub notify_on_switch: bool,
    /// Install new versions while Travel Mode is switched off.
    pub auto_update: bool,
    /// Put the original settings back when the app exits.
    pub restore_on_exit: bool,
    /// Seconds between battery samples while on battery.
    pub sample_seconds: u32,
    pub reserve_percent: u32,
    pub rule_cooldown_seconds: u32,
    pub record_csv: bool,
    pub power_banks: Vec<PowerBank>,
    /// Programs the user chose to close before, ticked next time.
    pub close_apps: Vec<String>,
    /// Apps offered under "boost until this app closes".
    pub boost_apps: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            profiles: vec![Profile::power_saving()],
            level: MAX_LEVEL,
            edited_levels: BTreeMap::new(),
            rules: vec![],
            left_click: LeftClick::Settings,
            theme: Theme::System,
            notify_on_switch: true,
            auto_update: true,
            restore_on_exit: true,
            sample_seconds: 30,
            reserve_percent: 5,
            rule_cooldown_seconds: 60,
            record_csv: false,
            power_banks: vec![],
            close_apps: vec![],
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
        let has_profiles = raw.get("profiles").is_some();
        let mut c: Config = serde_json::from_value(raw)?;
        if !has_profiles {
            c.profiles.clear(); // filled in for the stored stop below
        }
        c.version = CONFIG_VERSION;
        c.repair();
        if version < 2 {
            // The slider arrived with version 2. Untouched settings move to the
            // strongest profile; edited ones stay.
            c.level = 3;
            if c.is_edited(3) {
                c.edited_levels.insert(MAX_LEVEL, c.saving().settings.clone());
            }
        } else if version == 2 && (c.level == MAX_LEVEL || c.edited_levels.contains_key(&MAX_LEVEL)) {
            // Maximum now switches these off unless told otherwise.
            for id in [SettingId::WifiRadio, SettingId::BluetoothRadio] {
                c.choose(MAX_LEVEL, id, Some(Choice::Set(0)));
            }
        }
        if version < 4 {
            // The slider gave way to one switch, which does what Maximum did.
            // Whatever the window can no longer show must not act unseen.
            c.set_level(MAX_LEVEL);
            c.edited_levels.clear();
            let shown = |id: &SettingId| TICKS.iter().any(|t| t.ids.contains(id));
            c.saving_mut().settings.retain(|id, _| shown(id));
            c.saving_mut().efficient_apps.clear();
            c.rules.iter_mut().for_each(|r| r.enabled = false);
            c.boost_apps.clear();
            c.left_click = LeftClick::Settings;
        }
        if version < 5 && c.level == MAX_LEVEL {
            // New savings start ticked. The core choice is part of "Slow the processor"
            // and follows its box.
            use SettingId::*;
            let slower = TICKS.iter().find(|t| t.ids.contains(&PowerMode)).is_some_and(|t| c.is_ticked(MAX_LEVEL, t));
            for (id, choice) in level_settings(MAX_LEVEL) {
                let new = matches!(id, RefreshRate | ProcessEfficiency) || slower && matches!(id, SchedulingPolicy | ShortSchedulingPolicy);
                if new {
                    c.saving_mut().settings.insert(id, choice);
                }
            }
        }
        Ok(c)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        store::save(path, self)
    }

    /// Keeps hand-edited files from producing an unusable app.
    fn repair(&mut self) {
        // Version 0.1 had several profiles. Power Saving is the one that stays,
        // with any edits made to it.
        self.profiles.retain(|p| p.id == POWER_SAVING_ID && p.validate().is_ok());
        self.profiles.truncate(1);
        self.level = self.level.clamp(1, MAX_LEVEL);
        if self.profiles.is_empty() {
            self.profiles.push(Profile { settings: level_settings(self.level), ..Profile::power_saving() });
        }
        self.profiles[0].name = Profile::power_saving().name;
        for r in self.rules.iter_mut().filter(|r| r.profile != NORMAL_ID) {
            r.profile = POWER_SAVING_ID.into();
        }
        self.edited_levels.retain(|l, s| {
            (1..=MAX_LEVEL).contains(l) && Profile { settings: s.clone(), ..Profile::power_saving() }.validate().is_ok()
        });
        self.sample_seconds = self.sample_seconds.clamp(10, 600);
        self.reserve_percent = self.reserve_percent.min(50);
        self.rule_cooldown_seconds = self.rule_cooldown_seconds.clamp(10, 3600);
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// The settings of the Power Saving mode.
    pub fn saving(&self) -> &Profile {
        self.profile(POWER_SAVING_ID).unwrap_or(&self.profiles[0])
    }
    pub fn saving_mut(&mut self) -> &mut Profile {
        let i = self.profiles.iter().position(|p| p.id == POWER_SAVING_ID).unwrap_or(0);
        &mut self.profiles[i]
    }

    /// Moves the slider. Each stop is a profile and keeps the changes made to it.
    pub fn set_level(&mut self, level: u8) {
        let level = level.clamp(1, MAX_LEVEL);
        let (old, current) = (self.level, self.saving().settings.clone());
        let new = self.level_profile(level);
        self.level = level;
        self.saving_mut().settings = new;
        if old != level {
            self.set_level_profile(old, current);
        }
    }

    /// What a stop changes, whether or not it is the current one.
    pub fn level_profile(&self, level: u8) -> BTreeMap<SettingId, Choice> {
        if level == self.level {
            return self.saving().settings.clone();
        }
        self.edited_levels.get(&level).cloned().unwrap_or_else(|| level_settings(level))
    }

    fn set_level_profile(&mut self, level: u8, settings: BTreeMap<SettingId, Choice>) {
        if level == self.level {
            self.edited_levels.remove(&level);
            self.saving_mut().settings = settings;
        } else if settings == level_settings(level) {
            self.edited_levels.remove(&level);
        } else {
            self.edited_levels.insert(level, settings);
        }
    }

    /// Changes one setting of a stop. `None` leaves that setting alone.
    pub fn choose(&mut self, level: u8, id: SettingId, choice: Option<Choice>) {
        let mut s = self.level_profile(level);
        match choice {
            Some(c) => s.insert(id, c),
            None => s.remove(&id),
        };
        self.set_level_profile(level, s);
    }

    pub fn is_ticked(&self, level: u8, tick: &Tick) -> bool {
        let s = self.level_profile(level);
        tick.ids.iter().any(|id| match id {
            SettingId::WifiRadio | SettingId::BluetoothRadio => s.get(id) == Some(&Choice::Set(0)),
            _ => s.contains_key(id),
        })
    }

    /// Ticking brings in the stop's usual values, or Maximum's where it has none.
    pub fn set_tick(&mut self, level: u8, tick: &Tick, on: bool) {
        if self.is_ticked(level, tick) == on {
            return; // keeps values chosen in the advanced settings
        }
        let mut s = self.level_profile(level);
        s.retain(|id, _| !tick.ids.contains(id));
        if on {
            let pick = |l| level_settings(l).into_iter().filter(|(id, _)| tick.ids.contains(id)).collect::<Vec<_>>();
            let own = pick(level);
            s.extend(if own.is_empty() { pick(MAX_LEVEL) } else { own });
            s.extend(Some(SLEEP_WHEN_IDLE).filter(|x| tick.ids.contains(&x.0)));
        }
        self.set_level_profile(level, s);
    }

    /// Whether a stop differs from what it does by default.
    pub fn is_edited(&self, level: u8) -> bool {
        self.level_profile(level) != level_settings(level)
    }

    pub fn reset_level(&mut self, level: u8) {
        self.set_level_profile(level, level_settings(level));
    }

    pub fn level_name(&self) -> &'static str {
        level_name(self.level)
    }

    pub fn display_name(&self, id: &str) -> String {
        if id == NORMAL_ID {
            return "Normal".into();
        }
        self.profile(id).map_or_else(|| "Travel Mode".into(), |p| p.name.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capability {
    Available,
    Unavailable(BackendError),
}

/// Read-only probe of one setting.
pub fn probe(b: &dyn Backend, id: SettingId) -> Capability {
    use crate::backend::{Key, Scope};
    if id == SettingId::ProcessEfficiency {
        return Capability::Available; // whichever apps happen to run
    }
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
    /// Which apps cost the most, while saving is on.
    pub fn apps(&self) -> PathBuf {
        self.dir.join("apps.json")
    }
    /// Apps that were closed and not started again yet.
    pub fn closed(&self) -> PathBuf {
        self.dir.join("closed.json")
    }
    pub fn csv(&self) -> PathBuf {
        self.dir.join("samples.csv")
    }
}
