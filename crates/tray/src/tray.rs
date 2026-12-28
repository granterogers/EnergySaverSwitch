//! Tray icon, menu, notifications and background sampling.
//!
//! The window thread never touches power settings. Each change runs as a job
//! on a short-lived thread, one at a time, and reports back with a message.
use crate::cli::describe;
use crate::shell::*;
use crate::update;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use tm_core::battery::{duration_label, tooltip, Estimator, Reading, Runtime, Usage};
use tm_core::command::{Command, AVERAGE_TAG, MESSAGE_TAG, PANEL_TITLE, SETTINGS_TITLE, WINDOW_CLASS};
use tm_core::update::{EVERY_SECONDS, RETRY_SECONDS};
use tm_core::config::{Config, LeftClick, Paths, NORMAL_ID};
use tm_core::engine::{now, Engine, Intent, Outcome, Report, State};
use tm_core::icon::Mark;
use tm_core::rules::{watched_apps, Automation, Facts};
use tm_core::{store, Backend, SettingId};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessInformation, ProcessPowerThrottling, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;
const WM_UPDATE: u32 = WM_APP + 3;
const RETRIES: u8 = 20;
const TIMER_SAMPLE: usize = 1;
const TIMER_BOOST: usize = 2;
const TIMER_DISPLAY: usize = 3;

#[derive(Clone, Debug)]
enum Job {
    Recover,
    Refresh,
    /// Profile identifier and whether a rule asked for it.
    Activate(String, bool),
    /// The settings of the active mode were edited.
    Edited(String),
    /// Restore on request and show the outcome.
    RestoreAndTell,
    Portable(bool),
    Pause(bool),
    Boost(Option<u64>, Option<String>),
    EndBoost,
    RevertDisplay,
    /// Restore and exit. The flag says whether to report problems in a window.
    Quit(bool),
}

struct Done {
    job: Job,
    result: std::io::Result<Report>,
}

struct Checked {
    manual: bool,
    result: std::io::Result<Option<update::Ready>>,
}

struct App {
    hwnd: HWND,
    paths: Paths,
    config: Config,
    engine: Arc<Mutex<Engine>>,
    /// Copy of the engine's state for menus and tooltips.
    state: State,
    queue: VecDeque<Job>,
    busy: bool,
    reading: Reading,
    read_at: u64,
    estimator: Estimator,
    usage: Usage,
    usage_saved: u64,
    last_sample: Option<(u64, String)>,
    automation: Automation,
    icon: Option<HICON>,
    taskbar_created: u32,
    /// Attempts left to put back what Windows refused to change.
    retries: u8,
    checking: bool,
    next_check: u64,
    /// Downloaded and waiting for a quiet moment.
    ready: Option<update::Ready>,
}

thread_local! {
    /// Menus and dialogs pump messages, so borrows must stay short.
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn execute(e: &mut Engine, b: &dyn Backend, c: &Config, job: &Job) -> std::io::Result<Report> {
    match job {
        Job::Recover => e.recover(b, c),
        Job::Refresh => e.refresh(b, c),
        // Switched off since the edit was sent.
        Job::Edited(id) if e.state.active != *id => Ok(Report::default()),
        Job::Activate(id, _) | Job::Edited(id) => {
            e.state.boost = None;
            e.activate(b, c.profile(id), Intent::Explicit)
        }
        Job::RestoreAndTell | Job::Quit(_) => {
            e.state.boost = None;
            e.activate(b, None, Intent::Explicit)
        }
        Job::Portable(on) => {
            e.state.portable = *on;
            e.save()?;
            e.refresh(b, c)
        }
        Job::Pause(on) => {
            e.state.automation_paused = *on;
            e.save().map(|()| Report::default())
        }
        Job::Boost(until, app) => e.start_boost(b, *until, app.clone()),
        Job::EndBoost => e.end_boost(b, c),
        Job::RevertDisplay => e.revert_setting(b, SettingId::RefreshRate),
    }
}

impl App {
    fn submit(&mut self, job: Job) {
        // Repeated refreshes add nothing.
        if matches!(job, Job::Refresh) && self.queue.iter().any(|j| matches!(j, Job::Refresh)) {
            return;
        }
        self.queue.push_back(job);
        self.next();
    }

    fn next(&mut self) {
        if self.busy {
            return;
        }
        let Some(job) = self.queue.pop_front() else { return };
        self.busy = true;
        let (engine, config, hwnd) = (self.engine.clone(), self.config.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let result = {
                let mut e = engine.lock().unwrap();
                execute(&mut e, &*tm_win::backend(), &config, &job)
            };
            let done = Box::into_raw(Box::new(Done { job, result }));
            unsafe {
                if PostMessageW(Some(HWND(hwnd as *mut _)), WM_DONE, WPARAM(0), LPARAM(done as isize)).is_err() {
                    drop(Box::from_raw(done));
                }
            }
        });
    }

    /// Nothing of the user's is changed and none of our windows is open.
    fn quiet(&self) -> bool {
        !self.busy && self.queue.is_empty() && self.state.active == NORMAL_ID && self.state.boost.is_none() && self.state.journal.is_empty()
            && !tm_win::is_open(PANEL_TITLE) && !tm_win::is_open(SETTINGS_TITLE)
    }

    fn check_for_update(&mut self, manual: bool) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.next_check = now() + EVERY_SECONDS;
        let (paths, hwnd) = (self.paths.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let done = Box::into_raw(Box::new(Checked { manual, result: update::find(&paths, manual) }));
            unsafe {
                if PostMessageW(Some(HWND(hwnd as *mut _)), WM_UPDATE, WPARAM(0), LPARAM(done as isize)).is_err() {
                    drop(Box::from_raw(done));
                }
            }
        });
    }

    fn checked(&mut self, c: Checked) {
        self.checking = false;
        match c.result {
            Ok(Some(r)) => {
                let version = r.release.version.clone();
                self.ready = Some(r);
                if c.manual && !self.quiet() {
                    self.notify(&format!("Version {version} is ready"), "It installs when the slider is on Off and Travel Mode's windows are closed.", false);
                }
                self.update_when_quiet();
            }
            Ok(None) if c.manual => self.notify("Travel Mode is up to date", &format!("You have version {}.", update::VERSION), false),
            Ok(None) => {}
            Err(e) => {
                self.next_check = now() + RETRY_SECONDS;
                if c.manual {
                    self.notify("Could not check for updates", &e.to_string(), true);
                }
            }
        }
    }

    /// Installs a waiting update, or looks for one when it is time.
    fn update_when_quiet(&mut self) {
        if !self.quiet() {
            return;
        }
        if let Some(r) = self.ready.take() {
            if let Err(e) = update::start(&self.paths, &r) {
                self.notify("The update could not be installed", &e.to_string(), true);
            }
        } else if self.config.auto_update && now() >= self.next_check && update::installed() {
            self.check_for_update(false);
        }
    }

    fn mode_name(&self) -> String {
        self.config.display_name(&self.state.active)
    }

    fn update_icon(&mut self, action: NOTIFY_ICON_MESSAGE) {
        let mark = match self.state.active.as_str() {
            _ if self.state.boost.is_some() => Mark::Boost,
            NORMAL_ID => Mark::Normal,
            _ => Mark::Saving,
        };
        let mut d = icon_data(self.hwnd);
        d.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
        d.uCallbackMessage = WM_TRAY;
        let new = make_icon(mark);
        d.hIcon = new.unwrap_or_default();
        copy_text(&mut d.szTip, &self.tip());
        unsafe {
            if Shell_NotifyIconW(action, &d).as_bool() && action == NIM_ADD {
                d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
            }
            if let Some(old) = std::mem::replace(&mut self.icon, new) {
                let _ = DestroyIcon(old);
            }
        }
    }

    fn tip(&self) -> String {
        let boost = self.state.boost.as_ref().and_then(|b| b.until).map(|t| (t.saturating_sub(now()) as u32).div_ceil(60));
        tooltip(&self.mode_name(), &self.reading, &self.estimator, self.config.reserve_percent, self.state.portable, boost)
    }

    fn update_tip(&self) {
        let mut d = icon_data(self.hwnd);
        d.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_text(&mut d.szTip, &self.tip());
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }

    fn notify(&self, title: &str, text: &str, warning: bool) {
        let mut d = icon_data(self.hwnd);
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_NONE } | NIIF_RESPECT_QUIET_TIME;
        copy_text(&mut d.szInfoTitle, title);
        copy_text(&mut d.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }

    /// Battery drivers cache for a few seconds, so there is no point in asking
    /// more often than that, even while the pointer moves over the icon.
    fn sample(&mut self) {
        let t = now();
        if t.saturating_sub(self.read_at) < 5 {
            return;
        }
        let was_external = self.reading.on_external_power;
        self.reading = tm_win::read_battery();
        self.read_at = t;
        if was_external != self.reading.on_external_power {
            self.estimator.reset();
            self.last_sample = None;
        }
        self.estimator.push(t, &self.reading);
        match (self.reading.discharge_mw(), self.last_sample.take()) {
            (Some(mw), last) => {
                if let Some((at, profile)) = last.filter(|l| l.1 == self.state.active) {
                    self.usage.add(&profile, t.saturating_sub(at), mw);
                }
                self.last_sample = Some((t, self.state.active.clone()));
            }
            (None, _) => {}
        }
        if t.saturating_sub(self.usage_saved) > 900 {
            self.save_usage();
        }
        if self.config.record_csv {
            let _ = self.record();
        }
    }

    fn save_usage(&mut self) {
        self.usage_saved = now();
        if !self.usage.profiles.is_empty() {
            let _ = store::save(&self.paths.usage(), &self.usage);
        }
    }

    fn record(&self) -> std::io::Result<()> {
        let path = self.paths.csv();
        let fresh = !path.exists();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
        if fresh {
            writeln!(f, "unix_time,profile,external_power,energy_saver,percent,battery_rate_mw,remaining_mwh,average_w")?;
        }
        fn cell<T: ToString>(v: Option<T>) -> String {
            v.map_or(String::new(), |v| v.to_string())
        }
        let r = &self.reading;
        let profile = if self.state.boost.is_some() { "boost" } else { &self.state.active };
        writeln!(f, "{},{},{},{},{},{},{},{}", self.read_at, profile, cell(r.on_external_power), cell(r.energy_saver),
            cell(r.percent), cell(r.rate_mw), cell(r.remaining_mwh), cell(self.estimator.average_w().map(|w| format!("{w:.2}"))))
    }

    /// Sample rarely, and even less on external power.
    fn schedule(&self) {
        let polls = self.config.rules.iter().any(|r| r.enabled)
            || self.config.profile(&self.state.active).is_some_and(|p| !p.efficient_apps.is_empty())
            || self.state.boost.as_ref().is_some_and(|b| b.until_app_closes.is_some());
        let secs = match self.reading.on_external_power {
            Some(false) => self.config.sample_seconds,
            _ if polls => 60,
            _ if self.config.record_csv => 60,
            _ => 600,
        };
        // The first check for updates and a waiting one should not take long.
        let due = self.config.auto_update && self.next_check <= now() + 60 && !self.checking && update::installed();
        let secs = if self.state.active == NORMAL_ID && (self.ready.is_some() || due) { secs.min(60) } else { secs };
        let secs = if self.outstanding() { 10 } else { secs };
        unsafe {
            SetCoalescableTimer(Some(self.hwnd), TIMER_SAMPLE, secs * 1000, None, secs * 100);
            match self.state.boost.as_ref().and_then(|b| b.until) {
                Some(t) => {
                    let ms = (t.saturating_sub(now()) * 1000).clamp(500, 86_400_000) as u32;
                    SetCoalescableTimer(Some(self.hwnd), TIMER_BOOST, ms, None, 1000);
                }
                None => {
                    let _ = KillTimer(Some(self.hwnd), TIMER_BOOST);
                }
            }
        }
    }

    fn facts(&self) -> Facts {
        let t = unsafe { GetLocalTime() };
        let watched = watched_apps(&self.config.rules);
        let mut running = if watched.is_empty() { vec![] } else { tm_win::running_names() };
        running.retain(|n| watched.contains(n));
        Facts {
            now: now(),
            minute_of_day: u32::from(t.wHour) * 60 + u32::from(t.wMinute),
            on_external_power: self.reading.on_external_power,
            percent: self.reading.percent,
            portable: self.state.portable,
            running,
        }
    }

    fn automate(&mut self) {
        if self.busy || self.state.automation_paused || self.state.boost.is_some() || !self.config.rules.iter().any(|r| r.enabled) {
            return;
        }
        let f = self.facts();
        let cooldown = u64::from(self.config.rule_cooldown_seconds);
        if let Some(id) = self.automation.evaluate(&self.config.rules, &f, &self.state.active, cooldown) {
            self.submit(Job::Activate(id, true));
        }
    }

    /// Apps started after the profile was applied still need efficiency mode.
    fn find_new_apps(&mut self) {
        let Some(p) = self.config.profile(&self.state.active) else { return };
        let known = |t: &String| self.state.journal.iter().any(|e| e.key.target == *t) || self.state.last_report.0.iter().any(|l| l.key.target == *t);
        if !self.busy && p.efficient_apps.iter().flat_map(|a| tm_win::process_targets(a)).any(|t| !known(&t)) {
            self.submit(Job::Refresh);
        }
    }

    fn outstanding(&self) -> bool {
        self.state.active == NORMAL_ID && self.state.unresolved() > 0 && self.retries > 0
    }

    fn tick(&mut self) {
        self.sample();
        if !self.busy && self.outstanding() {
            self.retries -= 1;
            self.submit(Job::Refresh);
        }
        self.automate();
        self.find_new_apps();
        if let Some(app) = self.state.boost.as_ref().and_then(|b| b.until_app_closes.clone()) {
            if !self.busy && !tm_win::running_names().contains(&app.to_ascii_lowercase()) {
                self.submit(Job::EndBoost);
            }
        }
        self.update_tip();
        self.schedule();
        self.update_when_quiet();
    }

    fn reload(&mut self) {
        match Config::load(&self.paths.config()) {
            Ok(c) => {
                let edited = c.profile(&self.state.active) != self.config.profile(&self.state.active);
                let rules_edited = c.rules != self.config.rules;
                self.config = c;
                if rules_edited {
                    let f = self.facts();
                    self.automation.prime(&self.config.rules, &f);
                }
                if edited {
                    self.submit(Job::Edited(self.state.active.clone()));
                }
                self.update_icon(NIM_MODIFY);
                self.schedule();
            }
            Err(e) => self.notify("Settings could not be read", &e.to_string(), true),
        }
    }

    fn choose(&mut self, id: String) {
        self.automation.manual();
        self.retries = RETRIES;
        self.submit(Job::Activate(id, false));
    }

    fn toggle(&mut self) {
        let id = if self.state.active != NORMAL_ID {
            NORMAL_ID.to_string()
        } else {
            tm_core::config::POWER_SAVING_ID.to_string()
        };
        self.choose(id);
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Reload => self.reload(),
            Command::Activate(id) if id == NORMAL_ID || self.config.profile(&id).is_some() => self.choose(id),
            Command::Activate(_) => {}
            Command::Portable(on) => self.submit(Job::Portable(on)),
            Command::PauseAutomation(on) => self.submit(Job::Pause(on)),
            Command::BoostMinutes(m) => self.submit(Job::Boost((m > 0).then(|| now() + u64::from(m.min(1440)) * 60), None)),
            Command::EndBoost => self.submit(Job::EndBoost),
            Command::Restore => self.choose(NORMAL_ID.into()),
            Command::Update if update::installed() => self.check_for_update(true),
            Command::Update => self.notify("This copy does not update itself", "Only the installed version does.", false),
            Command::RestoreAndQuit => self.submit(Job::Quit(false)),
        }
    }
}

/// Runs outside any borrow because it may open dialogs.
fn finished(done: Done) {
    let Done { job, result } = done;
    let before = with(|a| {
        a.busy = false;
        a.state = a.engine.lock().unwrap().state.clone();
        a.state.active != a.last_sample.as_ref().map_or(String::new(), |s| s.1.clone())
    });
    if before == Some(true) {
        with(|a| {
            a.estimator.reset();
            a.last_sample = None;
        });
    }
    with(|a| {
        a.update_icon(NIM_MODIFY);
        a.schedule();
    });
    let report = match result {
        Ok(r) => r,
        Err(e) => {
            message(&format!("Travel Mode could not save its records, so it stopped before finishing.\n\n{e}"), true);
            with(|a| a.next());
            return;
        }
    };
    let unresolved = with(|a| a.state.unresolved()).unwrap_or(0);
    match &job {
        Job::Quit(tell) => {
            if *tell && unresolved > 0 {
                message(&format!("Some settings could not be restored. Travel Mode will try again next time it starts.\n\n{}", describe(&report)), true);
            }
            quit();
            return;
        }
        Job::RestoreAndTell => {
            let text = match (report.0.is_empty(), unresolved) {
                (true, _) => "Your original settings are already in place.".into(),
                (_, 0) => format!("Your original settings are back.\n\n{}", describe(&report)),
                _ => format!("Some settings could not be restored. Travel Mode will keep trying.\n\n{}", describe(&report)),
            };
            message(&text, unresolved > 0);
        }
        Job::Activate(..) | Job::Boost(..) | Job::EndBoost => {
            with(|a| {
                let title = if a.state.boost.is_some() { "Performance boost on".into() } else { a.mode_name() };
                let n = report.problems();
                if n > 0 {
                    a.notify(&title, &format!("{n} setting{} could not be changed. See Advanced settings, Diagnostics.", if n == 1 { "" } else { "s" }), true);
                } else if a.config.notify_on_switch {
                    let kept = report.0.iter().any(|l| matches!(l.outcome, Outcome::KeptYourChange(_)));
                    let text = match (&job, a.state.active.as_str()) {
                        _ if a.state.boost.is_some() => "Your original settings are back for now.",
                        (_, NORMAL_ID) if kept => "Original settings restored. Changes you made yourself were kept.",
                        (_, NORMAL_ID) => "Original settings restored.",
                        (Job::Activate(_, true), _) => "Switched automatically by one of your rules.",
                        _ if a.config.left_click == LeftClick::Toggle => "Click the icon again for your own settings.",
                        _ => "Slide to Off to get your own settings back.",
                    };
                    a.notify(&title, text, false);
                }
            });
        }
        Job::Edited(_) if report.problems() > 0 => {
            with(|a| a.notify("Power Saving", "Some settings could not be changed. See Advanced settings, Diagnostics.", true));
        }
        _ => {}
    }
    let display_changed = report.0.iter().any(|l| l.key.setting == SettingId::RefreshRate && matches!(l.outcome, Outcome::Applied(_)));
    if display_changed && !confirm_display() {
        with(|a| a.submit(Job::RevertDisplay));
    }
    with(|a| {
        a.next();
        a.automate(); // circumstances may have changed during the job
        a.update_when_quiet();
    });
}

fn quit() {
    with(|a| {
        a.save_usage();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(a.hwnd));
            let _ = DestroyWindow(a.hwnd);
        }
    });
    unsafe { PostQuitMessage(0) };
}

fn request_exit() {
    let restoring = with(|a| {
        let restore = a.config.restore_on_exit && (a.state.active != NORMAL_ID || !a.state.journal.is_empty());
        if restore {
            a.submit(Job::Quit(true));
        }
        restore
    });
    if restoring == Some(false) {
        quit();
    }
}

const ID_BOOST: usize = 100;
const ID_BOOST_END: usize = 150;
const ID_PORTABLE: usize = 160;
const ID_PAUSE: usize = 161;
const ID_SETTINGS: usize = 162;
const ID_OPEN: usize = 163;
const ID_EXIT: usize = 165;
const ID_UPDATE: usize = 166;
const ID_NORMAL: usize = 999;
const ID_PROFILE: usize = 1000;
const ID_BOOST_APP: usize = 5000;
const BOOSTS: [(u32, PCWSTR); 5] = [
    (5, w!("5 minutes")),
    (15, w!("15 minutes")),
    (30, w!("30 minutes")),
    (60, w!("1 hour")),
    (0, w!("Until I end it")),
];

unsafe fn show_menu(hwnd: HWND) -> windows::core::Result<()> {
    with(App::sample);
    let Some((config, state, reading, runtime)) = with(|a| (a.config.clone(), a.state.clone(), a.reading.clone(), a.estimator.runtime(&a.reading, a.config.reserve_percent))) else {
        return Ok(());
    };
    let menu = CreatePopupMenu()?;
    let add = |m: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: &str| AppendMenuW(m, flags, id, &HSTRING::from(text.replace('&', "&&")));
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };

    let mut head = reading.percent.map_or("Battery level unavailable".to_string(), |p| format!("Battery {p}%"));
    if let Some(mw) = reading.discharge_mw() {
        head += &format!(", using {:.1} W", f64::from(mw) / 1000.0);
    }
    if let Runtime::Estimate { minutes, .. } = runtime {
        head += &format!(", about {} left", duration_label(minutes));
    }
    add(menu, MF_GRAYED, 0, &head)?;
    AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
    let boosting = state.boost.is_some();
    add(menu, MF_STRING, ID_NORMAL, "Normal")?;
    let mut selected = ID_NORMAL;
    for (i, p) in config.profiles.iter().enumerate() {
        let level = config.level_name().to_lowercase();
        add(menu, MF_STRING, ID_PROFILE + i, &format!("{}, {level}", config.display_name(&p.id)))?;
        if p.id == state.active {
            selected = ID_PROFILE + i;
        }
    }
    if !boosting {
        CheckMenuRadioItem(menu, ID_NORMAL as u32, (ID_PROFILE + config.profiles.len()) as u32, selected as u32, MF_BYCOMMAND.0)?;
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
    // The rest appears only for people who set it up.
    let mut extra = false;
    if boosting {
        extra = true;
        add(menu, MF_STRING, ID_BOOST_END, "End performance boost")?;
    } else if state.active != NORMAL_ID && !config.boost_apps.is_empty() {
        extra = true;
        let sub = CreatePopupMenu()?;
        for (i, (_, label)) in BOOSTS.iter().enumerate() {
            AppendMenuW(sub, MF_STRING, ID_BOOST + i, *label)?;
        }
        for (i, a) in config.boost_apps.iter().enumerate() {
            add(sub, MF_STRING, ID_BOOST_APP + i, &format!("Until {a} closes"))?;
        }
        AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Performance boost"))?;
    }
    if state.portable {
        extra = true;
        add(menu, check(true), ID_PORTABLE, "Portable power mode")?;
    }
    if config.rules.iter().any(|r| r.enabled) {
        extra = true;
        add(menu, check(state.automation_paused), ID_PAUSE, "Pause automatic switching")?;
    }
    if extra {
        AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
    }
    add(menu, MF_STRING, ID_OPEN, "Open")?;
    add(menu, MF_STRING, ID_SETTINGS, "Advanced settings")?;
    add(menu, MF_STRING, ID_UPDATE, "Check for updates")?;
    add(menu, MF_STRING, ID_EXIT, "Exit")?;

    let mut pt = POINT::default();
    GetCursorPos(&mut pt)?;
    // Without this the menu would not close when clicking elsewhere.
    let _ = SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, None, hwnd, None).0 as usize;
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    DestroyMenu(menu)?;

    match id {
        ID_NORMAL => with(|a| a.choose(NORMAL_ID.into())),
        ID_SETTINGS => Some(open_settings("profiles")),
        ID_OPEN => Some(open_settings("panel")),
        ID_EXIT => Some(request_exit()),
        ID_UPDATE => with(|a| a.command(Command::Update)),
        ID_PORTABLE => with(|a| a.submit(Job::Portable(!state.portable))),
        ID_PAUSE => with(|a| a.submit(Job::Pause(!state.automation_paused))),
        ID_BOOST_END => with(|a| a.submit(Job::EndBoost)),
        _ if (ID_BOOST..ID_BOOST + BOOSTS.len()).contains(&id) => with(|a| a.command(Command::BoostMinutes(BOOSTS[id - ID_BOOST].0))),
        _ if id >= ID_BOOST_APP => with(|a| a.submit(Job::Boost(None, config.boost_apps.get(id - ID_BOOST_APP).cloned()))),
        _ if id >= ID_PROFILE => with(|a| a.choose(config.profiles[id - ID_PROFILE].id.clone())),
        _ => None,
    };
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match lp.0 as u32 & 0xFFFF {
                WM_MOUSEMOVE => {
                    with(|a| {
                        if now().saturating_sub(a.read_at) >= 5 {
                            a.sample();
                            a.update_tip();
                        }
                    });
                }
                WM_CONTEXTMENU => {
                    let _ = show_menu(hwnd);
                }
                NIN_SELECT | 0x401 => match with(|a| a.config.left_click).unwrap_or_default() {
                    LeftClick::Menu => {
                        let _ = show_menu(hwnd);
                    }
                    LeftClick::Toggle => {
                        with(App::toggle);
                    }
                    LeftClick::Settings => open_settings("panel"),
                },
                _ => {}
            }
            LRESULT(0)
        }
        WM_DONE => {
            finished(*Box::from_raw(lp.0 as *mut Done));
            LRESULT(0)
        }
        WM_UPDATE => {
            let c = *Box::from_raw(lp.0 as *mut Checked);
            with(|a| a.checked(c));
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_BOOST => {
                    with(|a| {
                        if !a.busy && a.state.boost.as_ref().and_then(|b| b.until).is_some_and(|t| now() >= t) {
                            a.submit(Job::EndBoost);
                        }
                    });
                }
                TIMER_DISPLAY => {
                    let _ = KillTimer(Some(hwnd), TIMER_DISPLAY);
                    with(|a| {
                        a.update_icon(NIM_MODIFY);
                        a.submit(Job::Refresh);
                    });
                }
                _ => {
                    with(App::tick);
                }
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            match wp.0 as u32 {
                PBT_POWERSETTINGCHANGE | PBT_APMPOWERSTATUSCHANGE => {
                    with(|a| {
                        // Power-source changes must not wait for the cache.
                        if tm_win::read_battery_status_only().0 != a.reading.on_external_power {
                            a.read_at = 0;
                        }
                        a.tick();
                    });
                }
                PBT_APMRESUMEAUTOMATIC => {
                    with(|a| {
                        a.estimator.reset();
                        a.last_sample = None;
                        a.read_at = 0;
                        a.tick();
                        if a.state.boost.is_some() {
                            a.submit(Job::Recover);
                        } else {
                            a.submit(Job::Refresh);
                        }
                    });
                }
                _ => {}
            }
            LRESULT(1)
        }
        WM_DISPLAYCHANGE => {
            // Docking causes a burst of these; act once things settle.
            SetTimer(Some(hwnd), TIMER_DISPLAY, 3000, None);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            if lp.0 != 0 && PCWSTR(lp.0 as *const u16).to_string().is_ok_and(|s| s == "ImmersiveColorSet") {
                with(|a| a.update_icon(NIM_MODIFY));
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let d = &*(lp.0 as *const COPYDATASTRUCT);
            if d.dwData == AVERAGE_TAG {
                let w = with(|a| a.estimator.average_w()).flatten().unwrap_or(0.0);
                return LRESULT((w * 1000.0) as isize);
            }
            if d.dwData != MESSAGE_TAG || d.lpData.is_null() || d.cbData > 4096 {
                return LRESULT(0);
            }
            let bytes = std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize);
            let ok = serde_json::from_slice::<Command>(bytes).ok().and_then(|c| with(|a| a.command(c))).is_some();
            LRESULT(ok as isize)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wp.0 != 0 {
                // If nothing will run at the next sign-in, restore now. Otherwise
                // the journal lets the next start carry on where we left off.
                let work = with(|a| {
                    a.save_usage();
                    (a.engine.clone(), a.config.clone())
                });
                if let Some((engine, config)) = work.filter(|_| !tm_win::autostart_enabled()) {
                    let _ = std::thread::spawn(move || {
                        let mut e = engine.lock().unwrap();
                        let _ = execute(&mut e, &*tm_win::backend(), &config, &Job::RestoreAndTell);
                    })
                    .join();
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            request_exit();
            LRESULT(0)
        }
        _ => {
            if with(|a| msg == a.taskbar_created && msg != 0) == Some(true) {
                with(|a| a.update_icon(NIM_ADD)); // Explorer restarted
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

/// We ask nothing of others that we do not do ourselves.
fn run_efficiently() {
    let s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    };
    unsafe {
        let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s as *const _ as *const _, size_of_val(&s) as u32);
    }
}

/// A damaged journal is set aside, never deleted: it holds the originals.
fn open_engine(paths: &Paths) -> std::io::Result<Engine> {
    match Engine::open(paths.state()) {
        Err(e) if e.kind() != std::io::ErrorKind::Unsupported => {
            let aside = paths.dir.join(format!("state.damaged-{}.json", now()));
            std::fs::rename(paths.state(), &aside)?;
            let bak = paths.dir.join("state.json.bak");
            if bak.exists() {
                std::fs::rename(&bak, paths.dir.join(format!("state.damaged-{}.bak.json", now())))?;
            }
            message(&format!("The record of your original settings is damaged, so Travel Mode cannot restore them by itself.\n\nA copy was kept at:\n{}\n\nCheck power mode, brightness and screen timeout in Windows Settings.", aside.display()), true);
            Engine::open(paths.state())
        }
        r => r,
    }
}

pub fn run() -> ExitCode {
    let Some(_lock) = lock() else {
        open_settings("panel"); // already running
        return ExitCode::SUCCESS;
    };
    run_efficiently();
    let paths = Paths::discover();
    let engine = match open_engine(&paths) {
        Ok(e) => e,
        Err(e) => {
            message(&format!("Travel Mode cannot start.\n\n{e}"), true);
            return ExitCode::FAILURE;
        }
    };
    let (config, config_error) = match Config::load(&paths.config()) {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    match unsafe { window(paths, engine, config, config_error) } {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            message(&format!("Travel Mode cannot start.\n\n{e}"), true);
            ExitCode::FAILURE
        }
    }
}

unsafe fn window(paths: Paths, engine: Engine, config: Config, config_error: Option<std::io::Error>) -> windows::core::Result<()> {
    let class = HSTRING::from(WINDOW_CLASS);
    let module = GetModuleHandleW(None)?;
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: module.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() });
    // A hidden top-level window, because message-only windows miss broadcasts.
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, &class, w!("Travel Mode"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;
    let usage = store::load(&paths.usage()).ok().flatten().unwrap_or_default();
    let mut app = App {
        hwnd,
        config,
        state: engine.state.clone(),
        engine: Arc::new(Mutex::new(engine)),
        queue: VecDeque::new(),
        busy: false,
        reading: Reading::default(),
        read_at: 0,
        estimator: Estimator::default(),
        usage,
        usage_saved: now(),
        last_sample: None,
        automation: Automation::default(),
        icon: None,
        taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        retries: RETRIES,
        checking: false,
        next_check: now() + 60,
        ready: None,
        paths,
    };
    app.sample();
    let f = app.facts();
    app.automation.prime(&app.config.rules, &f);
    app.update_icon(NIM_ADD);
    if let Some(e) = config_error {
        app.notify("Using default settings for now", &format!("Your settings file could not be read and was left untouched. {e}"), true);
    }
    let mut last = update::attempt(&app.paths);
    if last.version == update::VERSION && !last.announced {
        last.announced = true;
        update::remember(&app.paths, &last);
        app.notify("Travel Mode was updated", &format!("You now have version {}.", update::VERSION), false);
    }
    app.submit(Job::Recover);
    app.schedule();
    APP.with(|a| *a.borrow_mut() = Some(app));
    for g in [&GUID_ACDC_POWER_SOURCE, &GUID_BATTERY_PERCENTAGE_REMAINING] {
        let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), g, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    Ok(())
}
