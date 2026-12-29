use std::panic::{catch_unwind, AssertUnwindSafe};
use tm_core::backend::{Backend, BackendError, Key, Scope};
use tm_core::config::{Choice, Config, Profile, POWER_SAVING_ID};
use tm_core::engine::{Engine, Intent, Outcome, Status};
use tm_core::mock::{balanced, Mock, BALANCED_ID};
use tm_core::SettingId::{self, *};

struct Rig {
    m: Mock,
    e: Engine,
    c: Config,
    dir: tempfile::TempDir,
}
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(dir.path().join("state.json")).unwrap();
    let mut c = Config::default();
    c.set_level(3);
    c.profiles.insert(0, balanced());
    Rig { m: Mock::laptop(), e, c, dir }
}
impl Rig {
    fn go(&mut self, id: &str) -> tm_core::engine::Report {
        let p = self.c.profile(id).cloned();
        self.e.activate(&self.m, p.as_ref(), Intent::Explicit).unwrap()
    }
    fn reopen(&mut self) {
        self.e = Engine::open(self.dir.path().join("state.json")).unwrap();
    }
    fn outcome(&self, id: SettingId) -> Outcome {
        self.e.state.last_report.0.iter().find(|l| l.key.setting == id).unwrap().outcome.clone()
    }
}
fn dev(id: SettingId) -> Key {
    Mock::key(id, Scope::Device)
}

#[test]
fn round_trip_restores_every_original_exactly() {
    let mut r = rig();
    let before = r.m.values.borrow().clone();
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(PowerMode, Scope::Battery), 0);
    assert_eq!(r.m.get(PowerMode, Scope::External), 0);
    assert_eq!(r.m.get(Brightness, Scope::Device), 60);
    r.go("normal");
    assert_eq!(*r.m.values.borrow(), before);
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn switching_travel_profiles_keeps_the_first_baseline() {
    let mut r = rig();
    let before = r.m.values.borrow().clone();
    for id in [BALANCED_ID, POWER_SAVING_ID, BALANCED_ID, POWER_SAVING_ID] {
        r.go(id);
    }
    assert_eq!(r.m.get(ProcessorEpp, Scope::Battery), 85);
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(ProcessorEpp, Scope::Battery), 50, "settings the new profile lacks go back");
    r.go("normal");
    assert_eq!(*r.m.values.borrow(), before);
}

#[test]
fn unchanged_settings_are_never_touched_or_journaled() {
    let mut r = rig();
    r.go(POWER_SAVING_ID);
    let chosen = r.c.profile(POWER_SAVING_ID).unwrap().settings.clone();
    assert!(r.e.state.journal.iter().all(|e| chosen.contains_key(&e.key.setting)));
    assert_eq!(r.m.get(WifiRadio, Scope::Device), 1);
    assert_eq!(r.m.get(BluetoothRadio, Scope::Device), 1);
}

#[test]
fn battery_only_profiles_leave_external_power_alone_until_portable_mode() {
    let mut r = rig();
    r.c.profiles[0].external_power = false;
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(PowerMode, Scope::External), 2);
    r.e.state.portable = true;
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(PowerMode, Scope::External), 0);
    r.e.state.portable = false;
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(PowerMode, Scope::External), 2);
}

#[test]
fn a_cap_never_brightens_a_dim_screen() {
    let mut r = rig();
    r.m.set(&dev(Brightness), 20);
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(Brightness, Scope::Device), 20);
    assert!(!r.e.state.journal.iter().any(|e| e.key.setting == Brightness));
}

#[test]
fn relative_brightness_does_not_compound() {
    let mut r = rig();
    r.c.profiles[0].settings.insert(Brightness, Choice::ReduceBy(50));
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(Brightness, Scope::Device), 40);
    r.go(BALANCED_ID);
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(Brightness, Scope::Device), 40);
}

#[test]
fn a_user_change_survives_normal_mode_and_is_reported() {
    let mut r = rig();
    r.go(BALANCED_ID);
    r.m.set(&dev(Brightness), 95);
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 95);
    assert_eq!(r.outcome(Brightness), Outcome::KeptYourChange(95));
}

#[test]
fn a_user_change_survives_background_refreshes_and_then_normal() {
    let mut r = rig();
    r.go(BALANCED_ID);
    r.m.set(&dev(Brightness), 95);
    for _ in 0..3 {
        r.reopen();
        r.e.recover(&r.m, &r.c).unwrap();
        assert_eq!(r.m.get(Brightness, Scope::Device), 95);
    }
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 95);
}

#[test]
fn an_explicit_switch_after_a_user_change_returns_to_the_users_value() {
    let mut r = rig();
    r.go(BALANCED_ID);
    r.m.set(&dev(Brightness), 95);
    r.go(POWER_SAVING_ID);
    assert_eq!(r.m.get(Brightness, Scope::Device), 45);
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 95);
}

#[test]
fn energy_saver_dimming_is_not_mistaken_for_the_user() {
    let mut r = rig();
    r.go(POWER_SAVING_ID);
    r.m.energy_saver.set(true);
    r.m.set(&dev(Brightness), 24);
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
}

#[test]
fn brightness_rounding_is_accepted() {
    let mut r = rig();
    r.go(BALANCED_ID);
    r.m.set(&dev(Brightness), 58);
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
}

#[test]
fn one_failure_does_not_stop_the_rest() {
    for err in [BackendError::Denied, BackendError::Unsupported, BackendError::Failed("0x1f".into())] {
        let mut r = rig();
        let before = r.m.values.borrow().clone();
        r.m.fail_write.borrow_mut().insert(PowerMode, err.clone());
        let rep = r.go(BALANCED_ID);
        assert_eq!(rep.problems(), 2);
        assert_eq!(r.outcome(PowerMode), Outcome::Failed(err));
        assert_eq!(r.m.get(Brightness, Scope::Device), 60);
        assert!(!r.e.state.journal.iter().any(|e| e.key.setting == PowerMode));
        r.go("normal");
        assert_eq!(*r.m.values.borrow(), before);
    }
}

#[test]
fn unreadable_settings_are_skipped_not_written() {
    let mut r = rig();
    r.m.fail_read.borrow_mut().insert(Brightness, BackendError::Denied);
    r.go(BALANCED_ID);
    assert_eq!(r.outcome(Brightness), Outcome::Skipped(BackendError::Denied));
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
}

#[test]
fn silently_ignored_writes_are_reported_as_failures() {
    let mut r = rig();
    r.m.ignore_write.borrow_mut().push(PowerMode);
    r.go(BALANCED_ID);
    assert!(matches!(r.outcome(PowerMode), Outcome::Failed(_)));
}

#[test]
fn failed_restoration_stays_in_the_journal_and_is_retried() {
    let mut r = rig();
    let before = r.m.values.borrow().clone();
    r.go(BALANCED_ID);
    r.m.fail_write.borrow_mut().insert(DisplayTimeout, BackendError::Denied);
    let rep = r.go("normal");
    assert_eq!(rep.problems(), 2);
    assert_eq!(r.e.state.unresolved(), 2);
    r.m.fail_write.borrow_mut().clear();
    r.reopen();
    r.e.recover(&r.m, &r.c).unwrap();
    assert_eq!(*r.m.values.borrow(), before);
    assert_eq!(r.e.state.unresolved(), 0);
}

#[test]
fn unplugged_device_is_restored_when_it_returns() {
    let mut r = rig();
    r.go(BALANCED_ID);
    let panel = r.m.values.borrow_mut().remove(&dev(Brightness)).unwrap();
    r.go("normal");
    assert_eq!(r.e.state.journal[0].status, Status::Unresolved);
    r.m.set(&dev(Brightness), panel);
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
}

/// Kill the process before every possible write, during activation, during a
/// switch and during restoration. The originals must always be recoverable.
#[test]
fn a_crash_at_any_write_is_recoverable() {
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut crashes = 0;
    for crash_at in 0..40 {
        for path in [vec![POWER_SAVING_ID], vec![BALANCED_ID, POWER_SAVING_ID], vec![POWER_SAVING_ID, BALANCED_ID, "normal"]] {
            let mut r = rig();
            let before = r.m.values.borrow().clone();
            r.m.crash_after.set(Some(crash_at));
            let done = catch_unwind(AssertUnwindSafe(|| {
                for id in &path {
                    r.go(id);
                }
            }));
            crashes += u32::from(done.is_err());
            r.m.crash_after.set(None);
            r.reopen();
            r.e.recover(&r.m, &r.c).unwrap();
            r.go("normal");
            assert_eq!(*r.m.values.borrow(), before, "crash at {crash_at} in {path:?}");
            assert!(r.e.state.journal.is_empty());
        }
    }
    std::panic::set_hook(quiet);
    assert!(crashes > 30, "the test must actually crash ({crashes})");
}

#[test]
fn nothing_changes_if_the_journal_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path().join("state.json")).unwrap();
    let m = Mock::laptop();
    let before = m.values.borrow().clone();
    // A folder where the temporary file belongs makes every save fail.
    std::fs::create_dir_all(dir.path().join("state.json.tmp")).unwrap();
    assert!(e.activate(&m, Some(&balanced()), Intent::Explicit).is_err());
    assert_eq!(*m.values.borrow(), before);
    assert!(e.is_normal());
}

#[test]
fn damaged_journal_falls_back_to_backup_and_is_never_silently_dropped() {
    let mut r = rig();
    r.go(BALANCED_ID);
    r.e.save().unwrap();
    let path = r.dir.path().join("state.json");
    std::fs::write(&path, b"{ truncated").unwrap();
    r.reopen();
    assert!(!r.e.state.journal.is_empty());
    std::fs::write(&path, b"{").unwrap();
    std::fs::write(r.dir.path().join("state.json.bak"), b"{").unwrap();
    assert!(Engine::open(path).is_err());
}

#[test]
fn boost_restores_performance_then_returns() {
    let mut r = rig();
    r.go(POWER_SAVING_ID);
    r.e.start_boost(&r.m, Some(1000), None).unwrap();
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
    assert!(!r.e.boost_expired(&r.m, 999));
    assert!(r.e.boost_expired(&r.m, 1000));
    r.reopen(); // expired while the computer was off
    r.e.recover(&r.m, &r.c).unwrap();
    assert_eq!(r.e.state.active, POWER_SAVING_ID);
    assert_eq!(r.m.get(Brightness, Scope::Device), 45);
}

#[test]
fn boost_can_last_until_an_app_closes() {
    let mut r = rig();
    r.m.apps.borrow_mut().push(("cad.exe".into(), "7:1:cad.exe".into()));
    r.go(BALANCED_ID);
    r.e.start_boost(&r.m, None, Some("cad.exe".into())).unwrap();
    assert!(!r.e.boost_expired(&r.m, u64::MAX));
    r.m.apps.borrow_mut().clear();
    assert!(r.e.boost_expired(&r.m, 0));
}

#[test]
fn deleting_the_active_profile_returns_to_normal() {
    let mut r = rig();
    let before = r.m.values.borrow().clone();
    let mut p = Profile::power_saving();
    p.name = "Flight".into();
    p.id = "other".into();
    let id = p.id.clone();
    r.c.profiles.push(p);
    r.go(&id);
    r.c.profiles.retain(|p| p.id != id);
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(*r.m.values.borrow(), before);
    assert!(r.e.is_normal());
}

#[test]
fn background_apps_get_efficiency_mode_and_exits_are_harmless() {
    let mut r = rig();
    let t = "42:99:sync.exe".to_string();
    let k = Key { setting: ProcessEfficiency, scope: Scope::Device, target: t.clone() };
    r.m.set(&k, 0);
    r.m.apps.borrow_mut().extend([("sync.exe".to_string(), t.clone()), ("lsass.exe".into(), "1:1:lsass.exe".into())]);
    r.c.profiles[0].efficient_apps = vec!["Sync.exe".into(), "lsass.exe".into()];
    r.go(BALANCED_ID);
    assert_eq!(r.m.read(&k), Ok(1));
    assert!(!r.e.state.journal.iter().any(|e| e.key.target.contains("lsass")));
    r.m.values.borrow_mut().remove(&k);
    assert_eq!(r.go("normal").problems(), 0);
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn an_unconfirmed_display_change_reverts_alone() {
    let mut r = rig();
    r.c.profiles[0].settings.insert(RefreshRate, Choice::Set(48));
    r.go(BALANCED_ID);
    r.e.revert_setting(&r.m, RefreshRate).unwrap();
    assert_eq!(r.m.get(RefreshRate, Scope::Device), 60);
    assert_eq!(r.m.get(Brightness, Scope::Device), 60);
    // Windows announces the display change, which triggers a refresh.
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(RefreshRate, Scope::Device), 60, "a declined change must stay declined");
    r.go("normal");
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn energy_saver_leaves_before_brightness_is_restored() {
    let mut r = rig();
    r.go(POWER_SAVING_ID);
    r.m.energy_saver.set(true);
    r.m.before_dimming.set(Some(45));
    r.m.set(&dev(Brightness), 31);
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 80);
    assert!(!r.m.energy_saver.get(), "the wait must have happened first");
    assert_eq!(r.m.get(EnergySaverThreshold, Scope::Battery), 30);
}

#[test]
fn a_timeout_cap_shortens_never() {
    let mut r = rig();
    r.m.set(&Mock::key(DisplayTimeout, Scope::External), 0);
    r.m.set(&Mock::key(DisplayTimeout, Scope::Battery), 60);
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(DisplayTimeout, Scope::External), 180);
    assert_eq!(r.m.get(DisplayTimeout, Scope::Battery), 60);
    r.go("normal");
    assert_eq!(r.m.get(DisplayTimeout, Scope::External), 0);
}

/// Settings read from a real mobile workstation with timeouts turned off, where
/// Windows stores one "never" as i32::MAX instead of zero.
#[test]
fn a_real_laptop_with_everything_set_to_never_round_trips() {
    let mut r = rig();
    for (id, battery, external) in [
        (EnergySaverThreshold, 30, 0),
        (ProcessorEpp, 50, 25),
        (ProcessorEppClass1, 50, 25),
        (DisplayTimeout, 0, 0),
        (SleepTimeout, 0, 0),
        (HibernateTimeout, 0x7FFF_FFFF, 0),
        (PowerMode, 2, 2),
    ] {
        r.m.set(&Mock::key(id, Scope::Battery), battery);
        r.m.set(&Mock::key(id, Scope::External), external);
    }
    r.m.set(&dev(Brightness), 100);
    let before = r.m.values.borrow().clone();
    for (id, brightness, screen) in [(BALANCED_ID, 60, 180), (POWER_SAVING_ID, 45, 60)] {
        r.go(id);
        for (k, v) in r.m.values.borrow().iter().filter(|(k, v)| before[*k] != **v) {
            println!("{id}: {:?} {:?}: {} -> {}", k.setting, k.scope, k.setting.describe(before[k]), k.setting.describe(*v));
        }
        assert_eq!(r.m.get(PowerMode, Scope::Battery), 0);
        assert_eq!(r.m.get(Brightness, Scope::Device), brightness);
        assert_eq!(r.m.get(DisplayTimeout, Scope::Battery), screen);
        r.go("normal");
        assert_eq!(*r.m.values.borrow(), before);
    }
    // A profile that does limit the odd "never" shortens it and puts it back.
    r.c.profiles[0].settings.insert(HibernateTimeout, Choice::AtMost(3600));
    r.go(BALANCED_ID);
    assert_eq!(r.m.get(HibernateTimeout, Scope::Battery), 3600);
    r.go("normal");
    assert_eq!(*r.m.values.borrow(), before);
    assert_eq!(HibernateTimeout.describe(0x7FFF_FFFF), "Never");
}

/// Upgrading from 0.1 while a profile that no longer exists is switched on.
#[test]
fn a_mode_that_was_removed_hands_back_the_originals() {
    let mut r = rig();
    let before = r.m.values.borrow().clone();
    r.go(BALANCED_ID);
    r.reopen();
    r.e.recover(&r.m, &Config::default()).unwrap();
    assert_eq!(*r.m.values.borrow(), before);
    assert!(r.e.is_normal());
}

#[test]
fn brightness_that_windows_puts_back_is_corrected() {
    let mut r = rig();
    r.m.set(&dev(Brightness), 100);
    r.go(POWER_SAVING_ID);
    r.m.bounce.set(Some((45, 2)));
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 100);
    assert!(r.e.state.journal.is_empty());
    // The same the other way round.
    r.m.bounce.set(Some((100, 1)));
    r.go(POWER_SAVING_ID);
    assert_eq!(r.m.get(Brightness, Scope::Device), 45);
}

#[test]
fn brightness_that_never_stays_keeps_its_original_for_later() {
    let mut r = rig();
    r.m.set(&dev(Brightness), 100);
    r.go(POWER_SAVING_ID);
    r.m.bounce.set(Some((45, 1000)));
    let report = r.go("normal");
    assert!(report.0.iter().any(|l| l.key.setting == Brightness && matches!(l.outcome, Outcome::Unresolved(_))));
    assert_eq!((r.e.state.unresolved(), r.e.state.journal[0].original), (1, 100));
    r.m.bounce.set(None);
    r.e.refresh(&r.m, &r.c).unwrap();
    assert_eq!(r.m.get(Brightness, Scope::Device), 100);
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn brightness_keys_pressed_during_a_switch_win() {
    let mut r = rig();
    r.m.set(&dev(Brightness), 100);
    r.go(POWER_SAVING_ID);
    r.m.bounce.set(Some((70, 1)));
    r.go("normal");
    assert_eq!(r.m.get(Brightness, Scope::Device), 70);
}

#[test]
fn radios_return_when_the_slider_moves_to_a_stop_that_keeps_them() {
    let mut r = rig();
    r.c.saving_mut().settings.insert(WifiRadio, Choice::Set(0));
    r.c.saving_mut().settings.insert(BluetoothRadio, Choice::Set(0));
    r.go(POWER_SAVING_ID);
    assert_eq!((r.m.get(WifiRadio, Scope::Device), r.m.get(BluetoothRadio, Scope::Device)), (0, 0));
    r.c.set_level(2);
    r.go(POWER_SAVING_ID);
    assert_eq!((r.m.get(WifiRadio, Scope::Device), r.m.get(BluetoothRadio, Scope::Device)), (1, 1));
    r.c.set_level(3);
    r.go(POWER_SAVING_ID);
    assert_eq!(r.m.get(WifiRadio, Scope::Device), 0, "the stop remembers it");
    r.go("normal");
    assert_eq!((r.m.get(WifiRadio, Scope::Device), r.m.get(BluetoothRadio, Scope::Device)), (1, 1));
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn radios_come_back_when_windows_reports_their_state_late() {
    for lag in 1..6 {
        let mut r = rig();
        r.c.set_level(4);
        r.m.radio_lag.set(lag);
        r.go(POWER_SAVING_ID);
        assert_eq!((r.m.get(WifiRadio, Scope::Device), r.m.get(BluetoothRadio, Scope::Device)), (0, 0));
        r.go("normal");
        for _ in 0..5 {
            r.e.refresh(&r.m, &r.c).unwrap(); // the tray tries again until nothing is left
        }
        assert_eq!((r.m.get(WifiRadio, Scope::Device), r.m.get(BluetoothRadio, Scope::Device)), (1, 1), "lag {lag}");
        assert!(r.e.state.journal.is_empty(), "lag {lag}");
    }
}

#[test]
fn apps_slow_down_in_the_background_and_recover_in_front() {
    let mut r = rig();
    r.c.saving_mut().settings.insert(ProcessEfficiency, Choice::Set(1));
    let app = |n: &str| Key { setting: ProcessEfficiency, scope: Scope::Device, target: n.into() };
    let (a, b, own) = (app("1:1:a.exe"), app("2:2:b.exe"), app("3:3:own.exe"));
    for (k, v) in [(&a, 0), (&b, 0), (&own, 2)] {
        r.m.set(k, v);
    }
    r.go(POWER_SAVING_ID);
    assert_eq!((r.m.read(&a), r.m.read(&b), r.m.read(&own)), (Ok(1), Ok(1), Ok(2)), "an app's own choice stays");
    r.m.front.borrow_mut().push(b.target.clone());
    r.e.rest_apps(&r.m, &r.c).unwrap();
    assert_eq!((r.m.read(&a), r.m.read(&b)), (Ok(1), Ok(0)), "full speed in front");
    r.m.front.borrow_mut().clear();
    let commits = r.m.commits.get();
    r.e.rest_apps(&r.m, &r.c).unwrap();
    assert_eq!((r.m.read(&b), r.m.commits.get()), (Ok(1), commits), "slowed again, and no power plan touched");
    let writes = r.m.writes.get();
    r.e.rest_apps(&r.m, &r.c).unwrap();
    assert_eq!(r.m.writes.get(), writes, "nothing new, nothing done");
    r.reopen(); // even after a crash
    r.go("normal");
    assert_eq!((r.m.read(&a), r.m.read(&b), r.m.read(&own)), (Ok(0), Ok(0), Ok(2)));
    assert!(r.e.state.journal.is_empty());
}

#[test]
fn a_rate_the_screen_lacks_is_no_problem() {
    let mut r = rig();
    r.c.set_level(4);
    r.m.fail_write.borrow_mut().insert(RefreshRate, BackendError::Unsupported);
    let report = r.go(POWER_SAVING_ID);
    assert_eq!((report.problems(), r.outcome(RefreshRate)), (0, Outcome::Skipped(BackendError::Unsupported)));
    assert!(!r.e.state.journal.iter().any(|e| e.key.setting == RefreshRate));
}
