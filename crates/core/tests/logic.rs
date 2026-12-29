use tm_core::battery::*;
use tm_core::catalog::*;
use tm_core::config::*;
use tm_core::mock::BALANCED_ID;
use tm_core::rules::*;
use tm_core::SettingId;

fn discharging(mw: u32, remaining: u64) -> Reading {
    let mut r = Reading::combine(&[RawBattery { capacity: remaining as u32, full: 90_991, rated: 96_000, rate: -(mw as i32), cycles: 12, relative: false }]);
    r.on_external_power = Some(false);
    r
}
fn fed(mw: u32) -> Estimator {
    let mut e = Estimator::default();
    for i in 0..10 {
        e.push(i * 30, &discharging(mw, 60_000));
    }
    e
}

#[test]
fn catalogue_is_complete_and_unique() {
    let mut ids: Vec<_> = CATALOG.iter().map(|d| d.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), CATALOG.len());
    assert!(CATALOG.iter().all(|d| d.help.len() > 30));
    let pos = |id| CATALOG.iter().position(|d| d.id == id).unwrap();
    let last_scheme = CATALOG.iter().rposition(|d| matches!(d.mechanism, Mechanism::Scheme(..))).unwrap();
    assert!(pos(SettingId::PowerMode) > last_scheme);
}

#[test]
fn only_maximum_turns_radios_off_and_none_touch_the_lid() {
    for l in 1..=MAX_LEVEL {
        let p = level_settings(l);
        for id in [SettingId::WifiRadio, SettingId::BluetoothRadio] {
            assert_eq!(p.contains_key(&id), l == MAX_LEVEL, "{id:?} at {l}");
        }
        assert!(!p.contains_key(&SettingId::MobileRadio) && !p.contains_key(&SettingId::LidAction));
    }
}

#[test]
fn battery_values_and_health() {
    let r = discharging(18_400, 69_153);
    assert_eq!(r.percent, Some(76));
    assert!((r.health_percent().unwrap() - 94.8).abs() < 0.1);
    assert_eq!(r.discharge_mw(), Some(18_400));
}

#[test]
fn unknown_and_relative_telemetry_is_never_invented() {
    let unknown = RawBattery { relative: false, capacity: u32::MAX, full: u32::MAX, rated: 0, rate: i32::MIN, cycles: 0 };
    let r = Reading::combine(&[unknown]);
    assert_eq!((r.percent, r.rate_mw, r.remaining_mwh, r.rated_mwh), (None, None, None, None));
    let relative = RawBattery { relative: true, capacity: 40, full: 100, rate: -20, ..unknown };
    let r = Reading::combine(&[relative]);
    assert_eq!((r.percent, r.rate_mw, r.remaining_mwh), (Some(40), None, None));
    let absurd = RawBattery { relative: false, capacity: 10, full: 20, rate: -600_000, ..unknown };
    assert_eq!(Reading::combine(&[absurd]).rate_mw, None);
    let none = Reading::combine(&[]);
    assert_eq!((none.batteries, none.percent, none.rate_mw), (0, None, None));
}

#[test]
fn several_batteries_are_added_together() {
    let a = RawBattery { capacity: 20_000, full: 40_000, rated: 40_000, rate: -5_000, ..Default::default() };
    let b = RawBattery { capacity: 0, full: 40_000, rated: 40_000, rate: 0, ..Default::default() };
    let r = Reading::combine(&[a, b]);
    assert_eq!((r.percent, r.rate_mw, r.full_mwh), (Some(25), Some(-5_000), Some(80_000)));
}

#[test]
fn runtime_matches_the_formula_after_settling() {
    let e = fed(20_000);
    let Runtime::Estimate { minutes, conservative } = e.runtime(&discharging(20_000, 60_000), 0) else { panic!() };
    assert_eq!(minutes, 180);
    assert!(conservative < minutes);
    let Runtime::Estimate { minutes: reserved, .. } = e.runtime(&discharging(20_000, 60_000), 10) else { panic!() };
    assert_eq!(reserved, 152);
}

#[test]
fn one_spike_does_not_swing_the_estimate() {
    let mut e = Estimator::default();
    for i in 0..40 {
        e.push(i * 30, &discharging(15_000, 60_000));
    }
    e.push(1200, &discharging(60_000, 60_000));
    assert!(e.average_w().unwrap() < 19.0);
}

#[test]
fn no_estimate_while_charging_settling_or_after_sleep() {
    let mut e = fed(20_000);
    let mut plugged = discharging(20_000, 60_000);
    plugged.on_external_power = Some(true);
    assert_eq!(e.runtime(&plugged, 5), Runtime::Unavailable);
    e.push(20_000, &discharging(20_000, 50_000));
    assert_eq!(e.runtime(&discharging(20_000, 50_000), 5), Runtime::Settling);
    let mut e = fed(20_000);
    e.push(300, &plugged);
    assert_eq!(e.average_w(), None);
}

#[test]
fn hovering_does_not_flood_the_estimator() {
    let mut e = Estimator::default();
    for _ in 0..100 {
        e.push(1, &discharging(20_000, 60_000));
    }
    assert_eq!(e.average_w(), None);
}

#[test]
fn tooltip_text() {
    let e = fed(18_400);
    let t = tooltip("Normal", &discharging(18_400, 69_153), &e, 5, false, None);
    assert_eq!(t, "Normal\nBattery: 76%\nDischarging: 18.4 W\nEstimated remaining: 3h 30m");
    let mut p = discharging(0, 90_991);
    p.on_external_power = Some(true);
    p.rate_mw = Some(0);
    assert_eq!(tooltip("Power Saving", &p, &e, 5, true, None),
        "Power Saving\nBattery: 100%\nExternal power connected\nPortable power mode active");
    p.rate_mw = Some(-6_000);
    assert!(tooltip("x", &p, &e, 5, true, None).contains("still draining: 6.0 W"));
    assert!(tooltip(&"é".repeat(300), &p, &e, 5, true, None).encode_utf16().count() <= 127);
    assert!(tooltip("x", &Reading::default(), &e, 5, false, None).contains("No battery"));
}

#[test]
fn observed_usage_waits_for_enough_data() {
    let mut u = Usage::default();
    for _ in 0..30 {
        u.add("normal", 30, 20_000);
    }
    assert_eq!(u.profiles["normal"].average_w(), None);
    for _ in 0..40 {
        u.add("normal", 30, 20_000);
    }
    assert!((u.profiles["normal"].average_w().unwrap() - 20.0).abs() < 1e-9);
    u.add("normal", 90_000, 1);
    assert!((u.profiles["normal"].average_w().unwrap() - 20.0).abs() < 1e-9);
}

fn rule(trigger: Trigger, profile: &str) -> Rule {
    Rule { enabled: true, trigger, profile: profile.into() }
}
fn facts(now: u64, ac: bool, pct: u32) -> Facts {
    Facts { now, on_external_power: Some(ac), percent: Some(pct), ..Default::default() }
}

#[test]
fn rules_fire_on_change_and_return_afterwards() {
    let rules = [rule(Trigger::OnBattery, BALANCED_ID)];
    let mut a = Automation::default();
    a.prime(&rules, &facts(0, true, 90));
    assert_eq!(a.evaluate(&rules, &facts(100, false, 90), "normal", 60).as_deref(), Some(BALANCED_ID));
    assert_eq!(a.evaluate(&rules, &facts(130, true, 90), BALANCED_ID, 60), None, "cooling down");
    assert_eq!(a.evaluate(&rules, &facts(200, true, 90), BALANCED_ID, 60).as_deref(), Some("normal"));
}

#[test]
fn manual_choice_beats_rules_until_circumstances_change() {
    let rules = [rule(Trigger::OnBattery, BALANCED_ID)];
    let mut a = Automation::default();
    a.evaluate(&rules, &facts(100, false, 90), "normal", 60);
    a.manual();
    assert_eq!(a.evaluate(&rules, &facts(500, false, 80), "normal", 60), None);
    assert_eq!(a.evaluate(&rules, &facts(600, true, 80), "normal", 60), None, "stay where the user put it");
    assert_eq!(a.evaluate(&rules, &facts(700, false, 80), "normal", 60).as_deref(), Some(BALANCED_ID));
}

#[test]
fn battery_threshold_does_not_oscillate() {
    let rules = [rule(Trigger::BatteryBelow(20), POWER_SAVING_ID)];
    let mut a = Automation::default();
    a.prime(&rules, &facts(0, false, 25));
    let mut active = "normal".to_string();
    let mut switches = 0;
    for i in 0..60u64 {
        let pct = if i % 2 == 0 { 19 } else { 21 };
        if let Some(p) = a.evaluate(&rules, &facts(1000 + i * 100, false, pct), &active, 60) {
            active = p;
            switches += 1;
        }
    }
    assert_eq!((switches, active.as_str()), (1, POWER_SAVING_ID));
}

#[test]
fn earlier_rules_win_and_disabled_rules_do_nothing() {
    let mut rules = vec![rule(Trigger::BatteryBelow(20), POWER_SAVING_ID), rule(Trigger::OnBattery, BALANCED_ID)];
    let f = facts(100, false, 10);
    assert_eq!(Automation::default().evaluate(&rules, &f, "normal", 60).as_deref(), Some(POWER_SAVING_ID));
    rules[0].enabled = false;
    assert_eq!(Automation::default().evaluate(&rules, &f, "normal", 60).as_deref(), Some(BALANCED_ID));
    rules[1].enabled = false;
    assert_eq!(Automation::default().evaluate(&rules, &f, "normal", 60), None);
}

#[test]
fn portable_power_outranks_the_charger_and_times_wrap() {
    let mut f = facts(0, true, 50);
    let charger = [rule(Trigger::OnExternalPower, "normal")];
    f.portable = true;
    assert_eq!(Automation::default().evaluate(&charger, &f, BALANCED_ID, 60), None);
    let night = [rule(Trigger::Between(22 * 60, 6 * 60), BALANCED_ID)];
    for (minute, hit) in [(23 * 60, true), (60, true), (12 * 60, false)] {
        f.minute_of_day = minute;
        assert_eq!(Automation::default().evaluate(&night, &f, "normal", 60).is_some(), hit);
    }
}

#[test]
fn config_round_trip_repair_and_version_guard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    assert_eq!(Config::load(&path).unwrap(), Config::default());
    let mut c = Config::default();
    c.rules.push(rule(Trigger::BatteryBelow(30), POWER_SAVING_ID));
    c.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap(), c);
    std::fs::write(&path, r#"{"sample_seconds":1,"default_travel":"ghost"}"#).unwrap();
    let old = Config::load(&path).unwrap();
    assert_eq!((old.version, old.profiles.len(), old.sample_seconds), (5, 1, 10));
    std::fs::write(&path, r#"{"version":99}"#).unwrap();
    assert!(Config::load(&path).is_err());
}

#[test]
fn an_older_configuration_becomes_one_mode_and_keeps_its_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"version":1,"default_travel":"balanced","profiles":[
        {"id":"balanced","name":"Balanced","settings":{}},
        {"id":"endurance","name":"Maximum Endurance","settings":{"brightness":{"at_most":70}}},
        {"id":"custom-1","name":"Mine","settings":{}}],
        "rules":[{"enabled":true,"trigger":"on_battery","profile":"balanced"}]}"#).unwrap();
    let c = Config::load(&path).unwrap();
    assert_eq!(c.profiles.len(), 1);
    assert_eq!((c.saving().name.as_str(), c.rules[0].profile.as_str()), ("Power Saving", POWER_SAVING_ID));
    assert_eq!(c.saving().settings, [
        (SettingId::Brightness, Choice::AtMost(70)),
        (SettingId::RefreshRate, Choice::AtMost(48)), // arrived later, ticked
        (SettingId::ProcessEfficiency, Choice::Set(1)),
    ].into());
    assert_eq!((c.display_name("normal"), c.display_name(POWER_SAVING_ID)), ("Normal".into(), "Power Saving".into()));
}

#[test]
fn unsafe_values_and_protected_apps_are_refused() {
    let p = Profile::power_saving();
    for (id, v) in [(SettingId::Brightness, 0), (SettingId::PowerMode, 9)] {
        let mut bad = p.clone();
        bad.settings.insert(id, Choice::Set(v));
        assert!(bad.validate().is_err());
    }
    let mut bad = p;
    bad.efficient_apps.push("MsMpEng.exe".into());
    assert!(bad.validate().is_err());
}

#[test]
fn icons_differ_by_mode_and_render_at_all_sizes() {
    use tm_core::icon::*;
    for s in [16, 20, 24, 32, 48, 256] {
        let all: Vec<_> = [Mark::Normal, Mark::Saving, Mark::Boost].map(|m| render(s, m, WHITE)).into();
        assert!(all.iter().all(|i| i.len() == (s * s * 4) as usize));
        for i in 0..3 {
            for j in 0..i {
                assert_ne!(all[i], all[j]);
            }
        }
    }
}

#[test]
fn slider_stops_are_valid_and_each_saves_at_least_as_much() {
    // Higher means more saving, for every setting on the slider.
    fn saving(id: SettingId, c: Option<&Choice>) -> i64 {
        let Some(c) = c else { return -1 };
        let v = i64::from(c.amount());
        match id {
            SettingId::PowerMode | SettingId::ProcessorBoost | SettingId::Brightness | SettingId::WifiRadio | SettingId::BluetoothRadio => 1000 - v,
            SettingId::DisplayTimeout => 100_000 - v,
            _ => v,
        }
    }
    let mut c = Config::default();
    assert!(!c.is_edited(MAX_LEVEL));
    for l in 1..=MAX_LEVEL {
        c.set_level(l);
        c.saving().validate().unwrap();
        assert!(!c.is_edited(l));
        for id in level_settings(MAX_LEVEL).keys().filter(|_| l > 1) {
            let (a, b) = (level_settings(l - 1), level_settings(l));
            assert!(saving(*id, b.get(id)) >= saving(*id, a.get(id)), "{id:?} at {l}");
        }
    }
}

#[test]
fn every_stop_is_its_own_profile() {
    use SettingId::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut c = Config::default();
    assert_eq!(c.saving().settings[&WifiRadio], Choice::Set(0));
    // Maximum with Bluetooth, edited while it is the current stop.
    c.choose(MAX_LEVEL, BluetoothRadio, None);
    let mine = c.level_profile(MAX_LEVEL);
    assert_eq!(c.saving().settings, mine);
    // Light without Wi-Fi, edited while it is not.
    c.choose(1, WifiRadio, Some(Choice::Set(0)));
    assert_eq!(c.saving().settings, mine, "editing one profile leaves the others alone");
    c.save(&path).unwrap();
    let mut c = Config::load(&path).unwrap();
    c.set_level(1);
    assert_eq!(c.saving().settings[&WifiRadio], Choice::Set(0));
    c.set_level(2);
    assert_eq!(c.saving().settings, level_settings(2));
    c.set_level(MAX_LEVEL);
    assert_eq!((c.saving().settings.clone(), c.is_edited(MAX_LEVEL)), (mine, true));
    c.reset_level(MAX_LEVEL);
    c.reset_level(1);
    for l in 1..=MAX_LEVEL {
        c.set_level(l);
        assert!(!c.is_edited(l));
    }
    assert!(c.edited_levels.is_empty());
}

#[test]
fn upgrading_from_the_first_slider_turns_radios_off_at_maximum() {
    use SettingId::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut c = Config::default();
    c.choose(MAX_LEVEL, WifiRadio, None);
    c.choose(MAX_LEVEL, BluetoothRadio, None);
    c.choose(MAX_LEVEL, Brightness, Some(Choice::AtMost(40)));
    for level in [MAX_LEVEL, 2] {
        c.set_level(level);
        let mut raw = serde_json::to_value(&c).unwrap();
        raw["version"] = 2.into();
        raw["left_click"] = "toggle".into();
        std::fs::write(&path, raw.to_string()).unwrap();
        let new = Config::load(&path).unwrap();
        let p = new.level_profile(MAX_LEVEL);
        assert_eq!((p[&WifiRadio], p[&BluetoothRadio], p[&Brightness]), (Choice::Set(0), Choice::Set(0), Choice::AtMost(40)));
        assert_eq!((new.level, new.left_click), (MAX_LEVEL, LeftClick::Settings));
    }
}

#[test]
fn upgrading_moves_untouched_settings_to_maximum() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut c = Config::default();
    c.set_level(3);
    let mut raw = serde_json::to_value(&c).unwrap();
    raw["version"] = 1.into();
    raw.as_object_mut().unwrap().remove("level");
    std::fs::write(&path, raw.to_string()).unwrap();
    let c = Config::load(&path).unwrap();
    assert_eq!((c.level, c.is_edited(MAX_LEVEL)), (MAX_LEVEL, false));
}

#[test]
fn a_file_without_profiles_matches_its_stop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    std::fs::write(&path, r#"{"version":5,"level":2}"#).unwrap();
    let c = Config::load(&path).unwrap();
    assert_eq!((c.level, c.saving().settings.clone()), (2, level_settings(2)));
}

#[test]
fn updates_accept_only_newer_well_formed_releases() {
    use tm_core::update::*;
    let hash = "0a".repeat(32);
    let parse = |v: &str, h: &str| Release::parse(format!(r#"{{"version":"{v}","sha256":"{h}"}}"#).as_bytes());
    let r = parse("0.10.0", &hash).unwrap();
    assert!(r.newer_than("0.9.9") && !r.newer_than("0.10.0") && !r.newer_than("1.0.0"));
    assert!(r.matches(&[0x0a; 32]) && !r.matches(&[0x0b; 32]) && !r.matches(&[]));
    assert_eq!(r.file(), "TravelMode-0.10.0-setup.exe");
    for v in ["1.0", "1.0.0.0", "../x", "1.0.0/..", "1.0.+1", "", "1..0"] {
        assert!(parse(v, &hash).is_none(), "{v}");
    }
    assert!(parse("1.0.0", "abc").is_none() && Release::parse(b"<html>").is_none());
    let a = Attempt { version: "0.10.0".into(), at: 1000, announced: false };
    assert!(a.blocks(&r, 2000) && !a.blocks(&r, 1000 + 86_400) && !a.blocks(&parse("0.10.1", &hash).unwrap(), 2000));
}

#[test]
fn tick_boxes_switch_their_settings_and_nothing_else() {
    use tm_core::config::*;
    for level in 1..=MAX_LEVEL {
        for (i, t) in TICKS.iter().enumerate() {
            let mut c = Config::default();
            c.set_level(3);
            let was = c.is_ticked(level, t);
            let first = [4, 4, 1, 1, 9, 4, 1, 4, 3][i]; // the lowest stop that has it
            assert_eq!(was, level >= first, "{level} {}", t.label);
            let before = c.level_profile(level);
            c.set_tick(level, t, !was);
            assert_eq!(c.is_ticked(level, t), !was);
            assert!(before.iter().all(|(k, v)| t.ids.contains(k) || c.level_profile(level)[k] == *v));
            assert!(c.saving().validate().is_ok());
            c.set_tick(level, t, was);
            assert_eq!(c.level_profile(level), before);
            assert_eq!(c, { let mut d = Config::default(); d.set_level(3); d });
        }
    }
    // A value picked in the advanced settings survives a tick that is already on.
    let mut c = Config::default();
    c.choose(2, SettingId::Brightness, Some(Choice::AtMost(55)));
    c.set_tick(2, &TICKS[2], true);
    assert_eq!(c.level_profile(2)[&SettingId::Brightness], Choice::AtMost(55));
}

#[test]
fn upgrading_to_the_switch_leaves_nothing_acting_unseen() {
    use SettingId::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let mut c = Config::default();
    c.choose(MAX_LEVEL, BluetoothRadio, None);
    c.choose(MAX_LEVEL, LidAction, Some(Choice::Set(2)));
    c.set_level(1);
    c.boost_apps.push("game.exe".into());
    c.rules.push(rule(Trigger::OnBattery, POWER_SAVING_ID));
    let mut raw = serde_json::to_value(&c).unwrap();
    raw["version"] = 3.into();
    std::fs::write(&path, raw.to_string()).unwrap();
    let new = Config::load(&path).unwrap();
    let mut expected = level_settings(MAX_LEVEL);
    expected.remove(&BluetoothRadio);
    assert_eq!((new.level, &new.saving().settings), (MAX_LEVEL, &expected), "Maximum, with its ticks kept");
    assert!(new.rules.iter().all(|r| !r.enabled) && new.boost_apps.is_empty() && new.edited_levels.is_empty());
}

#[test]
fn new_savings_arrive_ticked_except_sleep() {
    use SettingId::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.json");
    let slower = TICKS.iter().find(|t| t.ids.contains(&PowerMode)).unwrap();
    for keep_slower in [true, false] {
        let mut c = Config::default();
        c.set_tick(MAX_LEVEL, slower, keep_slower);
        c.saving_mut().settings.retain(|id, _| !matches!(id, RefreshRate | ProcessEfficiency | SchedulingPolicy | ShortSchedulingPolicy));
        let mut raw = serde_json::to_value(&c).unwrap();
        raw["version"] = 4.into();
        std::fs::write(&path, raw.to_string()).unwrap();
        let s = Config::load(&path).unwrap().saving().settings.clone();
        assert_eq!((s.get(&RefreshRate), s.get(&ProcessEfficiency)), (Some(&Choice::AtMost(48)), Some(&Choice::Set(1))));
        assert_eq!(s.contains_key(&SchedulingPolicy), keep_slower);
        assert!(!s.contains_key(&SleepTimeout));
    }
    let mut c = Config::default();
    c.set_tick(MAX_LEVEL, TICKS.iter().find(|t| t.ids == [SleepTimeout]).unwrap(), true);
    assert_eq!(c.saving().settings[&SleepTimeout].resolve(SleepTimeout, 0), 600, "never becomes ten minutes");
    assert!(c.saving().validate().is_ok());
}

#[test]
fn only_apps_nobody_is_using_are_slowed() {
    use tm_core::apps::*;
    let p = |pid, parent, name: &str| Process { pid, parent, name: name.into() };
    let all = [
        p(1, 0, "services.exe"),
        p(10, 1, "explorer.exe"),
        p(20, 10, "Browser.exe"),
        p(21, 20, "browser.exe"),
        p(30, 10, "chat.exe"),
        p(31, 30, "webview.exe"),
        p(32, 31, "webview.exe"),
        p(40, 10, "sync.exe"),
        p(50, 10, "terminal.exe"),
        p(51, 50, "shell.exe"),
        p(52, 51, "build.exe"),
        p(60, 1, "msmpeng.exe"),
        p(61, 10, "DellOptimizer.exe"),
    ];
    let slowed = |busy: &[u32]| resting(&all, busy).iter().map(|p| p.pid).collect::<Vec<_>>();
    // A film in a browser: sound comes from a child, the window from its parent.
    assert_eq!(slowed(&[21]), [30, 31, 32, 40, 50, 51, 52]);
    // A call in an app that shows web content.
    assert_eq!(slowed(&[32]), [20, 21, 40, 50, 51, 52]);
    // Whatever runs inside the terminal in front keeps its speed.
    assert_eq!(slowed(&[50]), [20, 21, 30, 31, 32, 40]);
    // The desktop started everything, but that spares nothing.
    assert_eq!(slowed(&[10, 999]), [20, 21, 30, 31, 32, 40, 50, 51, 52]);
}

#[test]
fn heavy_apps_are_whole_apps_and_the_worst_come_first() {
    use tm_core::apps::*;
    let a = |pid, parent, created, path: &str| App { pid, parent, created, path: path.into() };
    let all = [
        a(10, 1, 1, r"C:\Launcher\Launcher.exe"),
        a(20, 10, 5, r"C:\Chat\Chat.exe"),
        a(21, 20, 6, r"C:\Edge\msedgewebview2.exe"),
        a(22, 21, 7, r"C:\Edge\msedgewebview2.exe"),
        a(30, 10, 5, r"C:\Voice\Voice.exe"),
        a(31, 30, 6, r"C:\Voice\bin\Voice-AI.exe"),
        a(40, 10, 5, r"C:\Office\Letter.exe"),
        a(50, 30, 2, r"C:\Voice\Older.exe"), // its parent's number was used again
        a(60, 1, 3, r"C:\Idle\Idle.exe"),
    ];
    let of = |pid| groups(&all).iter().find(|g| g[0].pid == pid).map(|g| g.iter().map(|x| x.pid).collect::<Vec<_>>());
    assert_eq!(of(20), Some(vec![20, 21, 22]), "web content belongs to its app");
    assert_eq!(of(30), Some(vec![30, 31]));
    assert_eq!(of(10), Some(vec![10]), "closing a launcher must not take a letter with it");
    assert_eq!((of(40), of(50)), (Some(vec![40]), Some(vec![50])));

    let work = |pid| match pid {
        22 => Work { cores: 0.6, ..Default::default() },
        31 => Work { cores: 0.01, graphics: 0.0, memory: 3919 << 20 },
        40 => Work { cores: 0.03, ..Default::default() },
        50 => Work { memory: 4 << 20, ..Default::default() },
        _ => Work::default(),
    };
    let u = AppsUse::new("NVIDIA", &all, work);
    assert_eq!(u.heavy.iter().map(Heavy::name).collect::<Vec<_>>(), ["Chat", "Voice", "Letter"]);
    assert_eq!(u.on_chip, ["Voice", "Older"]);
    assert_eq!(u.heavy.iter().map(|h| h.why("NVIDIA")).collect::<Vec<_>>(), ["Very busy", "NVIDIA, 3.8 GB", "A little busy"]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("apps.json");
    u.save(&path).unwrap();
    assert_eq!(AppsUse::load(&path), Some(u));
}

#[test]
fn app_names_read_well() {
    use tm_core::apps::*;
    assert_eq!(names(&[], 3), "");
    assert_eq!((names(&["A"], 1), names(&["A", "B", "C"], 1)), ("A".into(), "A and 2 more".into()));
    assert_eq!((names(&["A", "B", "C"], 2), names(&["A", "B", "C"], 3)), ("A, B and 1 more".into(), "A, B and C".into()));
    assert_eq!(stem(r"C:\x\WhatsApp.Root.exe"), "WhatsApp.Root");
    assert!(Closed::can_reopen(r"C:\x\Chat.exe") && !Closed::can_reopen(r"C:\x\pythonw.exe"));
}
