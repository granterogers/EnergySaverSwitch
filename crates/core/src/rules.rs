//! Optional automatic switching.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    OnBattery,
    OnExternalPower,
    BatteryBelow(u32),
    /// Minutes after midnight, local time. May wrap past midnight.
    Between(u32, u32),
    AppRunning(String),
    AppNotRunning(String),
    PortablePower,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub enabled: bool,
    pub trigger: Trigger,
    /// Profile identifier, or "normal".
    pub profile: String,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub now: u64,
    pub minute_of_day: u32,
    pub on_external_power: Option<bool>,
    pub percent: Option<u32>,
    pub portable: bool,
    /// Lower-case names of running apps that rules mention.
    pub running: Vec<String>,
}

const BATTERY_HYSTERESIS: u32 = 5;

/// First matching rule wins. Decisions change only when the winning rule
/// changes, so a manual choice stays put until circumstances really differ.
#[derive(Default)]
pub struct Automation {
    winner: Option<usize>,
    /// Profile in use before automation took over.
    before: Option<String>,
    last_switch: Option<u64>,
}

impl Automation {
    fn matches(&self, i: usize, r: &Rule, f: &Facts) -> bool {
        match &r.trigger {
            Trigger::OnBattery => f.on_external_power == Some(false),
            Trigger::OnExternalPower => f.on_external_power == Some(true) && !f.portable,
            Trigger::BatteryBelow(p) => {
                let margin = if self.winner == Some(i) { BATTERY_HYSTERESIS } else { 0 };
                f.on_external_power == Some(false) && f.percent.is_some_and(|c| c < p + margin)
            }
            Trigger::Between(a, b) if a <= b => (*a..*b).contains(&f.minute_of_day),
            Trigger::Between(a, b) => f.minute_of_day >= *a || f.minute_of_day < *b,
            Trigger::AppRunning(a) => f.running.contains(&a.to_ascii_lowercase()),
            Trigger::AppNotRunning(a) => !f.running.contains(&a.to_ascii_lowercase()),
            Trigger::PortablePower => f.portable,
        }
    }

    fn winning(&self, rules: &[Rule], f: &Facts) -> Option<usize> {
        rules.iter().enumerate().find(|(i, r)| r.enabled && self.matches(*i, r, f)).map(|(i, _)| i)
    }

    /// Take the current situation as the starting point without switching.
    pub fn prime(&mut self, rules: &[Rule], f: &Facts) {
        self.winner = None;
        self.winner = self.winning(rules, f);
        self.before = None;
    }

    /// The user chose a profile. Keep it until the situation changes.
    pub fn manual(&mut self) {
        self.before = None;
    }

    /// Returns the profile to switch to, if any.
    pub fn evaluate(&mut self, rules: &[Rule], f: &Facts, active: &str, cooldown: u64) -> Option<String> {
        let w = self.winning(rules, f);
        if w == self.winner {
            return None;
        }
        if self.last_switch.is_some_and(|t| f.now.saturating_sub(t) < cooldown) {
            return None; // looked at again after the cooldown
        }
        let had_winner = self.winner.is_some();
        self.winner = w;
        let target = match w {
            Some(i) => {
                if !had_winner {
                    self.before = Some(active.to_string());
                }
                rules[i].profile.clone()
            }
            None => self.before.take()?,
        };
        (target != active).then(|| {
            self.last_switch = Some(f.now);
            target
        })
    }
}

pub fn watched_apps(rules: &[Rule]) -> Vec<String> {
    rules
        .iter()
        .filter(|r| r.enabled)
        .filter_map(|r| match &r.trigger {
            Trigger::AppRunning(a) | Trigger::AppNotRunning(a) => Some(a.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}
