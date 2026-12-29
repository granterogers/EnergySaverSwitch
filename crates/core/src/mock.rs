//! Simulated computer for tests and for previewing the interface elsewhere.
use crate::backend::{Backend, BackendError, Key, Scope};
use crate::catalog::{Mechanism, SettingId};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

pub const SCHEME: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

#[derive(Default)]
pub struct Mock {
    pub values: RefCell<BTreeMap<Key, u32>>,
    pub fail_read: RefCell<HashMap<SettingId, BackendError>>,
    pub fail_write: RefCell<HashMap<SettingId, BackendError>>,
    /// Writes report success but do nothing, like a silent policy.
    pub ignore_write: RefCell<Vec<SettingId>>,
    pub energy_saver: Cell<bool>,
    pub before_dimming: Cell<Option<u32>>,
    /// Brightness that Windows puts back shortly after it was changed, and how
    /// many times it does so.
    pub bounce: Cell<Option<(u32, u32)>>,
    /// A switched radio reports its old state this many more times.
    pub radio_lag: Cell<u32>,
    stale: RefCell<BTreeMap<Key, (u32, u32)>>,
    /// Apps in use, which are not offered for slowing down.
    pub front: RefCell<Vec<String>>,
    pub apps: RefCell<Vec<(String, String)>>,
    /// Panic after this many writes, to simulate a crash.
    pub crash_after: Cell<Option<u32>>,
    pub writes: Cell<u32>,
    pub commits: Cell<u32>,
}

impl Mock {
    pub fn laptop() -> Mock {
        let m = Mock::default();
        let dc_ac: &[(SettingId, u32, u32)] = &[
            (SettingId::PowerMode, 1, 2),
            (SettingId::DisplayTimeout, 300, 900),
            (SettingId::EnergySaverThreshold, 30, 0),
            (SettingId::ProcessorEpp, 50, 33),
            (SettingId::ProcessorEppClass1, 50, 33),
            (SettingId::ProcessorMax, 100, 100),
            (SettingId::ProcessorMaxClass1, 100, 100),
            (SettingId::ProcessorMin, 5, 5),
            (SettingId::ProcessorBoost, 3, 2),
            (SettingId::SchedulingPolicy, 5, 5),
            (SettingId::ShortSchedulingPolicy, 5, 5),
            (SettingId::PcieLinkPower, 2, 1),
            (SettingId::UsbSelectiveSuspend, 1, 1),
            (SettingId::WifiPowerSaving, 2, 0),
            (SettingId::SleepTimeout, 600, 1800),
            (SettingId::HibernateTimeout, 10800, 0),
            (SettingId::LidAction, 1, 1),
        ];
        for (id, dc, ac) in dc_ac {
            let target = Self::target(*id).to_string();
            for (scope, v) in [(Scope::Battery, *dc), (Scope::External, *ac)] {
                m.set(&Key { setting: *id, scope, target: target.clone() }, v);
            }
        }
        for (id, v) in [(SettingId::Brightness, 80), (SettingId::RefreshRate, 60), (SettingId::WifiRadio, 1), (SettingId::BluetoothRadio, 1)] {
            m.set(&Key { setting: id, scope: Scope::Device, target: Self::target(id).into() }, v);
        }
        m
    }
    fn target(id: SettingId) -> &'static str {
        match id.def().mechanism {
            Mechanism::Scheme(..) => SCHEME,
            Mechanism::UserPowerMode => "user",
            Mechanism::Radio => "radio",
            _ => "internal",
        }
    }
    pub fn key(id: SettingId, scope: Scope) -> Key {
        Key { setting: id, scope, target: Self::target(id).into() }
    }
    pub fn set(&self, k: &Key, v: u32) {
        self.values.borrow_mut().insert(k.clone(), v);
    }
    pub fn get(&self, id: SettingId, scope: Scope) -> u32 {
        self.values.borrow()[&Self::key(id, scope)]
    }
}

impl Backend for Mock {
    fn targets(&self, id: SettingId) -> Result<Vec<String>, BackendError> {
        let mut t: Vec<String> = self.values.borrow().keys().filter(|k| k.setting == id && !self.front.borrow().contains(&k.target)).map(|k| k.target.clone()).collect();
        t.dedup();
        if t.is_empty() { Err(BackendError::Unsupported) } else { Ok(t) }
    }
    fn read(&self, k: &Key) -> Result<u32, BackendError> {
        if let Some(e) = self.fail_read.borrow().get(&k.setting) {
            return Err(e.clone());
        }
        if let Some((old, left)) = self.stale.borrow_mut().get_mut(k).filter(|s| s.1 > 0) {
            *left -= 1;
            return Ok(*old);
        }
        self.values.borrow().get(k).copied().ok_or(BackendError::Gone)
    }
    fn write(&self, k: &Key, v: u32) -> Result<(), BackendError> {
        if self.crash_after.get() == Some(self.writes.get()) {
            panic!("simulated crash");
        }
        if let Some(e) = self.fail_write.borrow().get(&k.setting) {
            return Err(e.clone());
        }
        self.writes.set(self.writes.get() + 1);
        if k.setting.def().mechanism == Mechanism::Radio && self.radio_lag.get() > 0 {
            let old = self.values.borrow().get(k).copied().unwrap_or(v);
            self.stale.borrow_mut().insert(k.clone(), (old, self.radio_lag.get()));
        }
        if !self.ignore_write.borrow().contains(&k.setting) {
            self.set(k, v);
        }
        Ok(())
    }
    fn commit(&self) -> Result<(), BackendError> {
        self.commits.set(self.commits.get() + 1);
        Ok(())
    }
    fn pause(&self) {
        if let Some((v, times)) = self.bounce.get() {
            self.set(&Self::key(SettingId::Brightness, Scope::Device), v);
            self.bounce.set((times > 1).then_some((v, times - 1)));
        }
    }
    fn energy_saver_active(&self) -> bool {
        self.energy_saver.get()
    }
    /// Like Windows, puts back the brightness from before it dimmed the panel.
    fn wait_for_energy_saver_off(&self) {
        if self.energy_saver.replace(false) {
            if let Some(v) = self.before_dimming.take() {
                self.set(&Self::key(SettingId::Brightness, Scope::Device), v);
            }
        }
    }
    fn processes(&self, exe: &str) -> Vec<String> {
        self.apps.borrow().iter().filter(|(n, _)| n.eq_ignore_ascii_case(exe)).map(|(_, t)| t.clone()).collect()
    }
}

/// A second profile. The app offers one mode, but editing it while it is on is
/// the same operation as switching between two, so tests need both.
pub const BALANCED_ID: &str = "balanced";
pub fn balanced() -> crate::Profile {
    use crate::Choice::*;
    use SettingId::*;
    crate::Profile {
        id: BALANCED_ID.into(),
        name: "Balanced".into(),
        settings: [(PowerMode, Set(0)), (Brightness, AtMost(60)), (DisplayTimeout, AtMost(180))].into(),
        external_power: true,
        efficient_apps: vec![],
    }
}
