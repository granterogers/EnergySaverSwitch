//! Applies profiles and restores originals through a write-ahead journal.
//!
//! The order is always: read originals, persist intent, change, verify,
//! persist outcome. If the process dies at any point the next run can tell
//! from the journal and the current value what still has to be undone.
use crate::backend::{Backend, BackendError, Key, Scope};
use crate::catalog::{is_protected_process, Mechanism, SettingId, CATALOG};
use crate::config::{Choice, Config, Profile, NORMAL_ID};
use crate::store;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const STATE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Recorded, but success has not been confirmed.
    Pending,
    Applied,
    /// The user changed the value while travelling; it is theirs now.
    Released,
    /// Restoring failed and will be tried again.
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub key: Key,
    pub session: u64,
    pub original: u32,
    pub intended: u32,
    pub applied: Option<u32>,
    pub status: Status,
    pub time: u64,
    #[serde(default)]
    pub error: Option<BackendError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boost {
    pub return_to: String,
    pub until: Option<u64>,
    pub until_app_closes: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result", content = "info")]
pub enum Outcome {
    Applied(u32),
    AlreadySet(u32),
    Restored(u32),
    KeptYourChange(u32),
    Skipped(BackendError),
    Failed(BackendError),
    Unresolved(BackendError),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    #[serde(flatten)]
    pub key: Key,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report(pub Vec<Line>);
impl Report {
    fn add(&mut self, key: &Key, outcome: Outcome) {
        self.0.push(Line { key: key.clone(), outcome });
    }
    pub fn problems(&self) -> usize {
        self.0
            .iter()
            .filter(|l| matches!(l.outcome, Outcome::Failed(_) | Outcome::Unresolved(_)))
            .count()
    }
}

/// Everything the tray owns at run time, including the restoration journal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: u32,
    pub session: u64,
    pub active: String,
    pub journal: Vec<Entry>,
    pub boost: Option<Boost>,
    /// Treat external power as limited, whatever Windows reports.
    pub portable: bool,
    pub automation_paused: bool,
    /// Refresh rate the user has confirmed, so they are asked only once.
    pub confirmed_hz: u32,
    pub last_report: Report,
}
impl Default for State {
    fn default() -> Self {
        State {
            version: STATE_VERSION,
            session: 0,
            active: NORMAL_ID.into(),
            journal: vec![],
            boost: None,
            portable: false,
            automation_paused: false,
            confirmed_hz: 0,
            last_report: Report::default(),
        }
    }
}
impl State {
    pub fn unresolved(&self) -> usize {
        self.journal.iter().filter(|e| e.status == Status::Unresolved).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// The user picked or edited this profile: apply all of it.
    Explicit,
    /// Startup, resume or a hardware change: do not undo the user's edits.
    Refresh,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub struct Engine {
    pub state: State,
    path: PathBuf,
}

impl Engine {
    pub fn open(path: PathBuf) -> io::Result<Engine> {
        let state = store::load::<State>(&path)?.unwrap_or_default();
        if state.version > STATE_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "The restoration journal was written by a newer version of Travel Mode.",
            ));
        }
        Ok(Engine { state, path })
    }

    pub fn save(&self) -> io::Result<()> {
        store::save(&self.path, &self.state)
    }

    pub fn is_normal(&self) -> bool {
        self.state.active == NORMAL_ID
    }

    /// Switch to a profile, or to Normal Mode with `None`.
    pub fn activate(&mut self, b: &dyn Backend, profile: Option<&Profile>, intent: Intent) -> io::Result<Report> {
        let mut report = Report::default();
        let previous = self.state.clone();
        if self.is_normal() && profile.is_some() {
            self.state.session += 1;
        }
        self.state.active = profile.map_or(NORMAL_ID, |p| p.id.as_str()).into();

        let wanted = profile.map_or_else(Vec::new, |p| wanted(b, p, self.state.portable, &mut report));
        let mut writes = Vec::new();
        for (key, choice) in &wanted {
            if let Some(v) = self.plan(b, key, *choice, intent, &mut report) {
                writes.push((key.clone(), v));
            }
        }
        // Nothing has been touched yet. If intent cannot be saved, stop here.
        if let Err(e) = self.save() {
            self.state = previous;
            return Err(e);
        }

        let mut scheme_changed = false;
        // Undo what the new profile does not use, before applying the rest.
        let mut drop: Vec<Key> = self
            .state
            .journal
            .iter()
            .filter(|e| !wanted.iter().any(|(k, _)| *k == e.key))
            .map(|e| e.key.clone())
            .collect();
        drop.sort_by_key(|k| CATALOG.iter().position(|d| d.id == k.setting));
        // Decide whose brightness this is while Energy Saver's dimming can still
        // be recognised as such.
        let ours: Vec<Key> = self
            .state
            .journal
            .iter()
            .filter(|e| e.key.setting == SettingId::Brightness && e.status != Status::Released)
            .filter(|e| b.read(&e.key).is_ok_and(|v| owned(e, v, b)))
            .map(|e| e.key.clone())
            .collect();
        // Brightness before this switch, to recognise Windows putting it back.
        let screens: Vec<(Key, u32)> = drop
            .iter()
            .chain(writes.iter().map(|(k, _)| k))
            .filter(|k| k.setting == SettingId::Brightness)
            .filter_map(|k| Some((k.clone(), b.read(k).ok()?)))
            .collect();
        let mut leaving_saver = false;
        for key in drop {
            if key.setting == SettingId::Brightness && leaving_saver && b.energy_saver_active() {
                // Let Energy Saver switch off and undo its own dimming first,
                // otherwise it could overwrite the brightness we put back.
                let _ = b.commit();
                b.wait_for_energy_saver_off();
            }
            leaving_saver |= key.setting == SettingId::EnergySaverThreshold;
            scheme_changed |= self.restore(b, &key, ours.contains(&key), &mut report);
        }
        for (key, value) in writes {
            scheme_changed |= self.write(b, &key, value, &mut report);
        }
        if scheme_changed {
            if let Err(e) = b.commit() {
                let key = Key { setting: SettingId::PowerMode, scope: Scope::Device, target: "active power plan".into() };
                report.add(&key, Outcome::Failed(e));
            }
        }
        for (key, before) in screens {
            self.settle(b, &key, before, &mut report);
        }
        self.state.last_report = report.clone();
        self.save()?;
        Ok(report)
    }

    /// Seen on a real laptop: Windows accepts a new brightness, reports it, and
    /// a second later goes back to the old one. Watch for that and insist. Any
    /// other value is somebody pressing the brightness keys, and is left alone.
    fn settle(&mut self, b: &dyn Backend, key: &Key, before: u32, report: &mut Report) {
        let Some(line) = report.0.iter_mut().find(|l| l.key == *key) else { return };
        let (wanted, restoring) = match line.outcome {
            Outcome::Restored(v) => (v, true),
            Outcome::Applied(v) => (v, false),
            _ => return,
        };
        if wanted == before {
            return;
        }
        for _ in 0..16 {
            b.pause();
            if b.read(key) == Ok(before) {
                let _ = b.write(key, wanted);
            }
        }
        b.pause(); // the last correction needs checking too
        if b.read(key) != Ok(before) {
            return;
        }
        let error = BackendError::Failed(format!("Windows went back to {}", key.setting.describe(before)));
        if restoring {
            line.outcome = Outcome::Unresolved(error.clone());
            let session = self.state.session;
            self.state.journal.push(Entry {
                key: key.clone(),
                session,
                original: wanted,
                intended: before,
                applied: Some(before),
                status: Status::Unresolved,
                time: now(),
                error: Some(error),
            });
        } else {
            line.outcome = Outcome::Failed(error);
        }
    }

    fn plan(&mut self, b: &dyn Backend, key: &Key, choice: Choice, intent: Intent, report: &mut Report) -> Option<u32> {
        let current = match b.read(key) {
            Ok(v) => v,
            Err(e) => {
                report.add(key, Outcome::Skipped(e));
                return None;
            }
        };
        let session = self.state.session;
        let existing = self.state.journal.iter_mut().find(|e| e.key == *key);
        if let Some(e) = existing {
            if !owned(e, current, b) && current != e.original || e.status == Status::Released {
                // Whatever the user set last is what Normal Mode returns to.
                e.original = current;
                e.applied = None;
                if intent == Intent::Refresh {
                    e.intended = current;
                    e.status = Status::Released;
                    report.add(key, Outcome::KeptYourChange(current));
                    return None;
                }
            }
            let target = choice.resolve(key.setting, e.original);
            // Also rewrite when Windows itself has moved the value.
            if same(key.setting, current, target) && e.status == Status::Applied {
                report.add(key, Outcome::AlreadySet(current));
                return None;
            }
            e.intended = target;
            e.status = Status::Pending;
            e.time = now();
            return Some(target);
        }
        // Another program's per-app choice is not ours to replace.
        if key.setting == SettingId::ProcessEfficiency && current != 0 {
            report.add(key, Outcome::AlreadySet(current));
            return None;
        }
        let target = choice.resolve(key.setting, current);
        if same(key.setting, current, target) {
            report.add(key, Outcome::AlreadySet(current));
            return None;
        }
        self.state.journal.push(Entry {
            key: key.clone(),
            session,
            original: current,
            intended: target,
            applied: None,
            status: Status::Pending,
            time: now(),
            error: None,
        });
        Some(target)
    }

    /// Returns whether a power-scheme value was written.
    fn write(&mut self, b: &dyn Backend, key: &Key, value: u32, report: &mut Report) -> bool {
        let Some(i) = self.state.journal.iter().position(|e| e.key == *key) else { return false };
        let result = b.write(key, value);
        let after = b.read(key);
        let app = key.setting == SettingId::ProcessEfficiency;
        if app && after == Err(BackendError::Gone) {
            self.state.journal.remove(i); // it closed in the meantime
            return false;
        }
        let e = &mut self.state.journal[i];
        e.time = now();
        let outcome = match (&result, &after) {
            (Ok(()), Ok(v)) if same(key.setting, *v, value) => {
                e.applied = Some(*v);
                e.status = Status::Applied;
                e.error = None;
                Outcome::Applied(*v)
            }
            (Ok(()), Ok(v)) => Outcome::Failed(BackendError::Failed(format!(
                "Windows reports {} after the change",
                key.setting.describe(*v)
            ))),
            // Not a fault: the screen lacks this rate, or the app is off limits.
            (Err(err), Ok(v)) if *v == e.original && (app || key.setting == SettingId::RefreshRate && *err == BackendError::Unsupported) => {
                self.state.journal.remove(i);
                report.add(key, Outcome::Skipped(err.clone()));
                return false;
            }
            (Ok(()), Err(e)) | (Err(e), _) => Outcome::Failed(e.clone()),
        };
        if let Outcome::Failed(err) = &outcome {
            e.error = Some(err.clone());
            match after {
                // Windows took the request, and a radio can follow late. Without
                // this record it would then stay off for good.
                Ok(v) if v == e.original && result.is_ok() && is_radio(key.setting) => e.status = Status::Pending,
                // Nothing changed, so there is nothing to undo.
                Ok(v) if v == e.original => {
                    self.state.journal.remove(i);
                }
                // The previous profile's value is still in place.
                Ok(v) if e.applied == Some(v) => e.status = Status::Applied,
                Ok(v) if result.is_ok() => {
                    e.applied = Some(v);
                    e.status = Status::Applied;
                }
                _ => e.status = Status::Pending,
            }
        }
        report.add(key, outcome);
        result.is_ok() && key.setting.is_scoped()
    }

    fn restore(&mut self, b: &dyn Backend, key: &Key, ours: bool, report: &mut Report) -> bool {
        let Some(i) = self.state.journal.iter().position(|e| e.key == *key) else { return false };
        let e = &mut self.state.journal[i];
        let current = match b.read(key) {
            Ok(v) => v,
            Err(BackendError::Gone) if key.setting == SettingId::ProcessEfficiency => {
                self.state.journal.remove(i); // the setting ended with the process
                return false;
            }
            Err(err) => {
                e.status = Status::Unresolved;
                e.error = Some(err.clone());
                report.add(key, Outcome::Unresolved(err));
                return false;
            }
        };
        // A radio may only seem unchanged while it is still switching off.
        if current == e.original && e.status != Status::Released && !is_radio(key.setting) {
            report.add(key, Outcome::Restored(current));
            self.state.journal.remove(i);
            return false;
        }
        if e.status == Status::Released || !(ours || current == e.original || owned(e, current, b)) {
            report.add(key, Outcome::KeptYourChange(current));
            self.state.journal.remove(i);
            return false;
        }
        let original = e.original;
        let result = b.write(key, original).and_then(|()| b.read(key));
        match result {
            // While Energy Saver dims the panel the read-back is lower.
            Ok(v) if same(key.setting, v, original) || (dimmed(key, b) && v < original) => {
                report.add(key, Outcome::Restored(original));
                self.state.journal.remove(i);
                key.setting.is_scoped()
            }
            Ok(v) => {
                let err = BackendError::Failed(format!("Windows still reports {}", key.setting.describe(v)));
                e.applied = Some(v);
                e.status = Status::Unresolved;
                e.error = Some(err.clone());
                report.add(key, Outcome::Unresolved(err));
                key.setting.is_scoped()
            }
            Err(err) => {
                e.status = Status::Unresolved;
                e.error = Some(err.clone());
                report.add(key, Outcome::Unresolved(err));
                false
            }
        }
    }

    /// Undo a single setting, such as an unconfirmed display change.
    pub fn revert_setting(&mut self, b: &dyn Backend, id: SettingId) -> io::Result<Report> {
        let mut report = Report::default();
        let keys: Vec<Key> = self.state.journal.iter().filter(|e| e.key.setting == id).map(|e| e.key.clone()).collect();
        for k in keys {
            self.restore(b, &k, false, &mut report);
            // Remember the refusal, or the next refresh would apply it again.
            if let (Ok(v), false) = (b.read(&k), self.state.journal.iter().any(|e| e.key == k)) {
                let (session, time) = (self.state.session, now());
                self.state.journal.push(Entry { key: k, session, original: v, intended: v, applied: None, status: Status::Released, time, error: None });
            }
        }
        self.save()?;
        Ok(report)
    }

    /// Finish whatever an earlier run left behind.
    pub fn recover(&mut self, b: &dyn Backend, config: &Config) -> io::Result<Report> {
        if self.boost_expired(b, now()) {
            return self.end_boost(b, config);
        }
        self.refresh(b, config)
    }

    /// Re-assert the active profile, or retry restoration in Normal Mode.
    pub fn refresh(&mut self, b: &dyn Backend, config: &Config) -> io::Result<Report> {
        if self.is_normal() && self.state.journal.is_empty() {
            return Ok(Report::default());
        }
        let p = config.profile(&self.state.active).cloned(); // a deleted profile means Normal
        self.activate(b, p.as_ref(), Intent::Refresh)
    }

    /// Slows apps that went to the background and frees those that came forward.
    /// Runs often, so it leaves everything else alone and saves only changes.
    pub fn rest_apps(&mut self, b: &dyn Backend, config: &Config) -> io::Result<Report> {
        let mut report = Report::default();
        let Some(p) = config.profile(&self.state.active) else { return Ok(report) };
        let wanted = apps(b, p);
        let is_app = |e: &&Entry| e.key.setting == SettingId::ProcessEfficiency;
        let free: Vec<Key> = self.state.journal.iter().filter(is_app).filter(|e| !wanted.contains(&e.key)).map(|e| e.key.clone()).collect();
        let slow: Vec<Key> = wanted.into_iter().filter(|k| self.plan(b, k, Choice::Set(1), Intent::Refresh, &mut Report::default()).is_some()).collect();
        if free.is_empty() && slow.is_empty() {
            return Ok(report);
        }
        self.save()?;
        for k in free {
            self.restore(b, &k, false, &mut report);
        }
        for k in slow {
            self.write(b, &k, 1, &mut report);
        }
        self.save()?;
        Ok(report)
    }

    pub fn start_boost(&mut self, b: &dyn Backend, until: Option<u64>, app: Option<String>) -> io::Result<Report> {
        if self.is_normal() {
            // Extending a boost that is already running.
            if let Some(boost) = &mut self.state.boost {
                boost.until = until;
                boost.until_app_closes = app;
                self.save()?;
            }
            return Ok(Report::default());
        }
        self.state.boost = Some(Boost { return_to: self.state.active.clone(), until, until_app_closes: app });
        self.activate(b, None, Intent::Explicit)
    }

    pub fn boost_expired(&self, b: &dyn Backend, now: u64) -> bool {
        self.state.boost.as_ref().is_some_and(|x| {
            x.until.is_some_and(|t| now >= t)
                || x.until_app_closes.as_ref().is_some_and(|a| b.processes(a).is_empty())
        })
    }

    pub fn end_boost(&mut self, b: &dyn Backend, config: &Config) -> io::Result<Report> {
        match self.state.boost.take().and_then(|x| config.profile(&x.return_to).cloned()) {
            Some(p) => self.activate(b, Some(&p), Intent::Explicit),
            None => self.refresh(b, config),
        }
    }
}

fn wanted(b: &dyn Backend, p: &Profile, portable: bool, report: &mut Report) -> Vec<(Key, Choice)> {
    let mut out = Vec::new();
    for def in CATALOG {
        let Some(choice) = p.settings.get(&def.id).filter(|_| def.id != SettingId::ProcessEfficiency) else { continue };
        let scopes: &[Scope] = match (def.id.is_scoped(), p.external_power || portable) {
            (false, _) => &[Scope::Device],
            (true, true) => &[Scope::Battery, Scope::External],
            (true, false) => &[Scope::Battery],
        };
        let targets = b.targets(def.id).and_then(|t| if t.is_empty() { Err(BackendError::Unsupported) } else { Ok(t) });
        match targets {
            Ok(t) => {
                for target in t {
                    for scope in scopes {
                        out.push((Key { setting: def.id, scope: *scope, target: target.clone() }, *choice));
                    }
                }
            }
            Err(e) => {
                let key = Key { setting: def.id, scope: scopes[0], target: String::new() };
                report.add(&key, Outcome::Skipped(e));
            }
        }
    }
    out.extend(apps(b, p).into_iter().map(|k| (k, Choice::Set(1))));
    out
}

/// Processes this profile slows down at this moment.
fn apps(b: &dyn Backend, p: &Profile) -> Vec<Key> {
    let id = SettingId::ProcessEfficiency;
    let mut t: Vec<String> = p.efficient_apps.iter().filter(|a| !is_protected_process(a)).flat_map(|a| b.processes(a)).collect();
    if p.settings.contains_key(&id) {
        t.extend(b.targets(id).unwrap_or_default());
    }
    t.sort();
    t.dedup();
    t.into_iter().map(|target| Key { setting: id, scope: Scope::Device, target }).collect()
}

fn is_radio(id: SettingId) -> bool {
    id.def().mechanism == Mechanism::Radio
}

/// Panels expose discrete brightness levels, so allow for rounding.
fn same(id: SettingId, a: u32, b: u32) -> bool {
    a == b || id.is_approximate() && a.abs_diff(b) <= 3
}

fn dimmed(key: &Key, b: &dyn Backend) -> bool {
    key.setting == SettingId::Brightness && b.energy_saver_active()
}

/// Is the current value the one Travel Mode put there?
fn owned(e: &Entry, current: u32, b: &dyn Backend) -> bool {
    let ours = [e.applied, Some(e.intended)];
    ours.iter().flatten().any(|v| *v == current || same(e.key.setting, *v, current) || (dimmed(&e.key, b) && current < *v))
}
