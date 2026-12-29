//! Changes real power settings, so it only runs on disposable machines where
//! TM_LIVE_TESTS=1 is set. Never set that on a computer you use.
#![cfg(windows)]
use std::process::{Command, Stdio};
use tm_core::backend::{Backend, BackendError, Key, Scope};
use tm_core::config::{probe, Capability, Choice, Config, Profile};
use tm_core::engine::{Engine, Intent, Outcome, Status};
use tm_core::SettingId::{self, *};

fn live() -> bool {
    std::env::var("TM_LIVE_TESTS").as_deref() == Ok("1")
}

fn snapshot(b: &dyn Backend, ids: &[SettingId]) -> Vec<(Key, Result<u32, BackendError>)> {
    let mut v = vec![];
    for id in ids {
        for target in b.targets(*id).unwrap_or_default() {
            for scope in [Scope::Battery, Scope::External] {
                let k = Key { setting: *id, scope, target: target.clone() };
                v.push((k.clone(), b.read(&k)));
            }
        }
    }
    v
}

/// One test, because the settings are global to the machine.
#[test]
fn real_windows() {
    if !live() {
        eprintln!("skipped: TM_LIVE_TESTS is not set");
        return;
    }
    let b = tm_win::backend();
    for d in tm_core::catalog::CATALOG {
        println!("{:?}: {:?}", d.id, probe(&*b, d.id));
    }
    println!("plan {:?}, effective {:?}, battery {:?}", tm_win::active_scheme(), tm_win::effective_power_mode(), tm_win::read_battery());
    println!("rates {:?}", tm_win::refresh_rates());

    // Windows' own names for these two, and for the choice we make.
    let all = Command::new("powercfg").args(["/qh", "SCHEME_CURRENT", "SUB_PROCESSOR"]).output().unwrap();
    let all = String::from_utf8_lossy(&all.stdout).to_lowercase();
    for (id, name) in [
        ("93b8b6dc-0698-4d1c-9ee4-0644e900c85d", "heterogeneous thread scheduling policy"),
        ("bae08b81-2d5e-4688-ad6a-13243356654b", "heterogeneous short running thread scheduling policy"),
    ] {
        let about = all.split("power setting guid: ").find(|s| s.starts_with(id)).unwrap_or_else(|| panic!("{id} is unknown"));
        println!("{about}");
        let four = about.split("possible setting index: ").find(|s| s.starts_with("004")).unwrap_or_default();
        assert!(about.contains(name) && four.contains("prefer efficient processors"), "{about}");
    }
    println!("graphics {:?}", tm_win::apps_use(std::time::Duration::from_secs(2)));
    let me = std::env::current_exe().unwrap().display().to_string();
    let t = std::time::Instant::now();
    let runs = tm_win::still_running(&[me]);
    println!("graphics look at the running apps: {:?}, found {}", t.elapsed(), runs.len());

    // These exist on every supported Windows version.
    for id in [PowerMode, DisplayTimeout, ProcessorMax, ProcessorEpp, SleepTimeout, EnergySaverThreshold] {
        assert_eq!(probe(&*b, id), Capability::Available, "{id:?}");
    }

    let ids = [PowerMode, DisplayTimeout, ProcessorMax, ProcessorEpp, SleepTimeout, PcieLinkPower, EnergySaverThreshold];
    let before = snapshot(&*b, &ids);
    let dir = std::env::temp_dir().join(format!("tm-live-{}", std::process::id()));
    let state = dir.join("state.json");
    let mut p = Profile::power_saving();
    p.settings = [
        (PowerMode, Choice::Set(0)),
        (DisplayTimeout, Choice::Set(120)),
        (ProcessorMax, Choice::Set(80)),
        (ProcessorEpp, Choice::Set(77)),
        (SleepTimeout, Choice::Set(1800)),
        (EnergySaverThreshold, Choice::Set(55)),
    ]
    .into();

    let mut e = Engine::open(state.clone()).unwrap();
    let r = e.activate(&*b, Some(&p), Intent::Explicit).unwrap();
    println!("{r:#?}");
    assert_eq!(r.problems(), 0);
    for (k, v) in snapshot(&*b, &p.settings.keys().copied().collect::<Vec<_>>()) {
        assert_eq!(v, Ok(p.settings[&k.setting].amount()), "{k:?}");
    }

    // Windows' own tool must agree with what we think we wrote.
    let q = Command::new("powercfg").args(["/query", "SCHEME_CURRENT", "7516b95f-f776-4464-8c53-06167f40cc99", "3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e"]).output().unwrap();
    let q = String::from_utf8_lossy(&q.stdout).into_owned();
    println!("{q}");
    assert_eq!(q.matches("0x00000078").count(), 2, "powercfg disagrees");

    // Forget the engine without restoring, as a crash would.
    drop(e);
    let mut e = Engine::open(state).unwrap();
    assert!(e.state.journal.iter().all(|x| x.status == Status::Applied));
    e.recover(&*b, &Config { profiles: vec![p.clone()], ..Config::default() }).unwrap();

    // A change made with powercfg counts as the user's and is kept.
    assert!(Command::new("powercfg").args(["/change", "monitor-timeout-dc", "7"]).status().unwrap().success());
    let r = e.activate(&*b, None, Intent::Explicit).unwrap();
    assert_eq!(r.problems(), 0, "{r:#?}");
    assert_eq!(e.state.unresolved(), 0);
    for ((k, old), (_, new)) in before.iter().zip(snapshot(&*b, &ids)) {
        if k.setting == DisplayTimeout && k.scope == Scope::Battery {
            assert_eq!(new, Ok(420), "the user's change must survive");
        } else {
            assert_eq!(*old, new, "{k:?}");
        }
    }

    efficiency_mode(&*b, &dir);
    let _ = std::fs::remove_dir_all(&dir);
}

fn efficiency_mode(b: &dyn Backend, dir: &std::path::Path) {
    let mut child = Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
    let mut p = tm_core::mock::balanced();
    p.settings.clear();
    p.efficient_apps = vec!["PING.EXE".into()];
    let mut e = Engine::open(dir.join("eco.json")).unwrap();
    let r = e.activate(b, Some(&p), Intent::Explicit).unwrap();
    println!("{r:#?}");
    let key = r.0.iter().find(|l| l.outcome == Outcome::Applied(1)).expect("efficiency mode applied").key.clone();
    e.activate(b, None, Intent::Explicit).unwrap();
    assert_eq!(b.read(&key), Ok(0));
    e.activate(b, Some(&p), Intent::Explicit).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(b.read(&key), Err(BackendError::Gone));
    e.activate(b, None, Intent::Explicit).unwrap();
    assert!(e.state.journal.is_empty());
}
