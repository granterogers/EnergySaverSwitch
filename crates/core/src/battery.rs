//! Battery telemetry and runtime estimation.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// One reading, summed over all system batteries. `None` always means the
/// hardware did not say; it is never replaced with a guess.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub percent: Option<u32>,
    /// Milliwatts. Negative while discharging, positive while charging.
    pub rate_mw: Option<i64>,
    pub remaining_mwh: Option<u64>,
    pub full_mwh: Option<u64>,
    pub rated_mwh: Option<u64>,
    pub cycles: Option<u32>,
    pub on_external_power: Option<bool>,
    pub energy_saver: Option<bool>,
    pub batteries: u32,
}

/// Raw values for one battery, exactly as Windows returns them.
#[derive(Clone, Copy, Debug, Default)]
pub struct RawBattery {
    pub relative: bool,
    pub capacity: u32,
    pub full: u32,
    pub rated: u32,
    pub rate: i32,
    pub cycles: u32,
}
const UNKNOWN: u32 = 0xFFFF_FFFF;
const UNKNOWN_RATE: i32 = i32::MIN;
/// Nothing with a laptop battery in it sustains more than this.
const PLAUSIBLE_MW: u32 = 500_000;

impl Reading {
    pub fn combine(raw: &[RawBattery]) -> Reading {
        fn sum(it: impl Iterator<Item = Option<u64>>) -> Option<u64> {
            let mut n = 0;
            let mut total = 0;
            for v in it {
                total += v?;
                n += 1;
            }
            (n > 0).then_some(total)
        }
        let known = |v: u32| (v != UNKNOWN && v != 0).then_some(u64::from(v));
        // Relative units cannot be turned into energy.
        let energy = |f: fn(&RawBattery) -> u32| sum(raw.iter().map(|b| if b.relative { None } else { known(f(b)) }));
        let remaining_mwh = sum(raw.iter().map(|b| (!b.relative && b.capacity != UNKNOWN).then_some(u64::from(b.capacity))));
        let full_mwh = energy(|b| b.full);
        let rate_mw = raw
            .iter()
            .map(|b| (!b.relative && b.rate != UNKNOWN_RATE && b.rate.unsigned_abs() <= PLAUSIBLE_MW).then_some(i64::from(b.rate)))
            .collect::<Option<Vec<_>>>()
            .filter(|v| !v.is_empty())
            .map(|v| v.iter().sum());
        // A single relative battery still has a meaningful percentage.
        let percent = match raw {
            [b] if b.relative && known(b.full).is_some() && b.capacity != UNKNOWN => Some((u64::from(b.capacity) * 100 / u64::from(b.full)) as u32),
            _ => remaining_mwh.zip(full_mwh).map(|(r, f)| ((r * 100 + f / 2) / f) as u32),
        }
        .map(|p| p.min(100));
        Reading {
            percent,
            rate_mw,
            remaining_mwh,
            full_mwh,
            rated_mwh: energy(|b| b.rated),
            cycles: match raw {
                [b] if b.cycles != 0 && b.cycles != UNKNOWN => Some(b.cycles),
                _ => None,
            },
            on_external_power: None,
            energy_saver: None,
            batteries: raw.len() as u32,
        }
    }

    pub fn health_percent(&self) -> Option<f64> {
        let (f, r) = (self.full_mwh? as f64, self.rated_mwh? as f64);
        Some(f / r * 100.0)
    }

    /// Discharge in milliwatts, only when it represents the whole laptop.
    pub fn discharge_mw(&self) -> Option<u32> {
        if self.on_external_power != Some(false) {
            return None;
        }
        self.rate_mw.filter(|r| *r < 0).map(|r| r.unsigned_abs() as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    /// Charging, plugged in, or no usable telemetry.
    Unavailable,
    /// Not enough samples yet.
    Settling,
    Estimate { minutes: u32, conservative: u32 },
}

const SHORT: u64 = 180;
const LONG: u64 = 1200;
const SETTLE: u64 = 90;
/// A longer hole than this means sleep, and old samples say nothing useful.
const MAX_GAP: u64 = 900;

/// Smooths the discharge rate over a short and a long window.
#[derive(Default)]
pub struct Estimator {
    samples: VecDeque<(u64, u32)>,
    session: Option<u64>,
}

impl Estimator {
    /// Call after a profile switch, sleep, or a change of power source.
    pub fn reset(&mut self) {
        self.samples.clear();
        self.session = None;
    }

    pub fn push(&mut self, t: u64, r: &Reading) {
        let Some(mw) = r.discharge_mw() else {
            self.reset();
            return;
        };
        if self.samples.back().is_some_and(|(last, _)| t < *last || t - last > MAX_GAP) {
            self.reset();
        }
        // Batteries refresh every few seconds; hovering must not add weight.
        if self.samples.back().is_some_and(|(last, _)| t - last < 5) {
            return;
        }
        self.session.get_or_insert(t);
        self.samples.push_back((t, mw));
        while self.samples.front().is_some_and(|(s, _)| t - s > LONG) {
            self.samples.pop_front();
        }
    }

    fn mean(&self, window: u64) -> Option<f64> {
        let end = self.samples.back()?.0;
        let v: Vec<_> = self.samples.iter().filter(|(t, _)| end - t <= window).copied().collect();
        if v.len() < 2 {
            return v.first().map(|s| f64::from(s.1));
        }
        // Time-weighted, so irregular sampling does not distort the average.
        let (mut area, mut span) = (0.0, 0.0);
        for w in v.windows(2) {
            let dt = (w[1].0 - w[0].0) as f64;
            area += dt * f64::from(w[0].1 + w[1].1) / 2.0;
            span += dt;
        }
        Some(area / span)
    }

    /// Smoothed discharge in watts once enough data exists.
    pub fn average_w(&self) -> Option<f64> {
        let settled = self.samples.back()?.0 - self.session? >= SETTLE && self.samples.len() >= 3;
        let (s, l) = (self.mean(SHORT)?, self.mean(LONG)?);
        settled.then_some((0.4 * s + 0.6 * l) / 1000.0).filter(|w| *w > 0.1)
    }

    pub fn runtime(&self, r: &Reading, reserve_percent: u32) -> Runtime {
        if r.discharge_mw().is_none() {
            return Runtime::Unavailable;
        }
        let (Some(rem), Some(full)) = (r.remaining_mwh, r.full_mwh) else { return Runtime::Unavailable };
        let Some(avg) = self.average_w() else { return Runtime::Settling };
        let worst = self.mean(SHORT).unwrap_or(0.0).max(self.mean(LONG).unwrap_or(0.0)) / 1000.0 * CAUTION;
        r.runtime_at(avg, worst.max(avg), rem, full, reserve_percent)
    }
}

/// Head-room for heavier use than the recent average.
const CAUTION: f64 = 1.15;

impl Reading {
    fn runtime_at(&self, avg: f64, worst: f64, rem: u64, full: u64, reserve_percent: u32) -> Runtime {
        let usable = (rem as f64 - full as f64 * f64::from(reserve_percent) / 100.0).max(0.0) / 1000.0;
        let minutes = |w: f64| (usable / w * 60.0).min(5999.0) as u32;
        Runtime::Estimate { minutes: minutes(avg), conservative: minutes(worst) }
    }

    /// Estimate from an average that the tray has already smoothed.
    pub fn runtime_from(&self, average_mw: Option<u32>, reserve_percent: u32) -> Runtime {
        let (Some(_), Some(rem), Some(full)) = (self.discharge_mw(), self.remaining_mwh, self.full_mwh) else {
            return Runtime::Unavailable;
        };
        match average_mw.filter(|m| *m > 100).map(|m| f64::from(m) / 1000.0) {
            Some(w) => self.runtime_at(w, w * CAUTION, rem, full, reserve_percent),
            None => Runtime::Settling,
        }
    }
}

pub fn duration_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, m) => format!("{h}h {m:02}m"),
    }
}

/// The notification-area tooltip. Windows allows 127 UTF-16 units.
pub fn tooltip(mode: &str, r: &Reading, est: &Estimator, reserve: u32, portable: bool, boost_minutes: Option<u32>) -> String {
    let mut lines = vec![mode.to_string()];
    if let Some(m) = boost_minutes {
        lines[0] = format!("Performance boost, {} left", duration_label(m));
    }
    if r.batteries == 0 {
        lines.push("No battery detected".into());
    } else {
        lines.push(r.percent.map_or("Battery level unavailable".into(), |p| format!("Battery: {p}%")));
    }
    if r.on_external_power == Some(true) {
        lines.push("External power connected".into());
        if let Some(mw) = r.rate_mw.filter(|m| *m < -500) {
            lines.push(format!("Battery still draining: {:.1} W", -mw as f64 / 1000.0));
        } else if portable {
            lines.push("Portable power mode active".into());
        }
    } else if let Some(mw) = r.discharge_mw() {
        lines.push(format!("Discharging: {:.1} W", f64::from(mw) / 1000.0));
        match est.runtime(r, reserve) {
            Runtime::Estimate { minutes, .. } => lines.push(format!("Estimated remaining: {}", duration_label(minutes))),
            Runtime::Settling => lines.push("Estimating time remaining…".into()),
            Runtime::Unavailable => {}
        }
    }
    let mut s = lines.join("\n");
    while s.encode_utf16().count() > 127 {
        s.pop();
    }
    s
}

/// Observed consumption per profile, for honest before-and-after comparison.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub profiles: BTreeMap<String, Observed>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Observed {
    pub seconds: f64,
    pub watt_seconds: f64,
    pub samples: u32,
}
impl Observed {
    /// Withheld until there is half an hour of data.
    pub fn average_w(&self) -> Option<f64> {
        (self.seconds >= 1800.0 && self.samples >= 20).then(|| self.watt_seconds / self.seconds)
    }
}
impl Usage {
    pub fn add(&mut self, profile: &str, seconds: u64, mw: u32) {
        if seconds == 0 || seconds > MAX_GAP {
            return;
        }
        let o = self.profiles.entry(profile.into()).or_default();
        o.seconds += seconds as f64;
        o.watt_seconds += seconds as f64 * f64::from(mw) / 1000.0;
        o.samples += 1;
    }
}
