#![cfg_attr(windows, windows_subsystem = "windows")]
//! The window behind the tray icon: a switch, and a gear that rolls up tick
//! boxes for what the switch does. It edits the configuration and asks the
//! tray to act. It never changes power settings itself, and exits when closed.
mod theme;
mod widgets;

use eframe::egui::{self, pos2, vec2, Color32, Event, FontId, Frame, Key, Rect, Ui, ViewportCommand};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use theme::{bold, palette};
use tm_core::apps::{names, stem, AppsUse, Closed};
use tm_core::battery::{duration_label, Reading, Runtime};
use tm_core::catalog::{seconds_label, CATALOG};
use tm_core::command::{Command, PANEL_TITLE as TITLE};
use tm_core::config::{probe, Capability, Choice, Config, Paths, Theme, Tick, NORMAL_ID, POWER_SAVING_ID, TICKS};
use tm_core::engine::State;
use tm_core::{store, BackendError, SettingId};
use widgets::*;

const WIDTH: f32 = 380.0;
/// The part with the switch, always in view.
const BAR: f32 = 92.0;
const EDGE: f32 = 22.0;
/// The part that rolls up.
const LIST: f32 = 56.0 + 38.0 * TICKS.len() as f32 + 8.0 + 38.0 + 10.0;

/// What the background thread learns about the computer.
enum Fact {
    Live(Box<Live>),
    Capabilities(HashMap<SettingId, Capability>),
    CommandFailed,
    /// Which of the asked programs still run.
    Running(Vec<String>),
}
#[derive(Default)]
struct Live {
    reading: Reading,
    average_mw: Option<u32>,
    on: bool,
    /// The costly apps, while saving is on.
    apps: AppsUse,
    /// Those closed earlier that do not run, while it is off.
    closed: Vec<Closed>,
}

/// What the part that rolls up holds.
enum Page {
    Settings,
    Apps(Picker),
}
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Close,
    /// These did not go by themselves.
    Force,
    Reopen,
}
/// A choice of apps, fixed while it is shown.
struct Picker {
    step: Step,
    /// Path, reason and whether it is ticked.
    rows: Vec<(String, String, bool)>,
    /// Set while the chosen apps are closing.
    since: Option<Instant>,
    height: f32,
}
impl Picker {
    fn new(step: Step, rows: Vec<(String, String, bool)>) -> Picker {
        let height = 74.0 + 38.0 * rows.len() as f32 + 64.0;
        Picker { step, rows, since: None, height }
    }
    fn chosen(&self) -> Vec<String> {
        self.rows.iter().filter(|r| r.2).map(|r| r.0.clone()).collect()
    }
}
enum Ask {
    Refresh,
    Send(Command),
    Running(Vec<String>),
}

struct App {
    paths: Paths,
    config: Config,
    live: Live,
    loaded: bool,
    /// Where the user put the switch, until the tray has followed.
    want: Option<(bool, Instant)>,
    capabilities: HashMap<SettingId, Capability>,
    open: bool,
    page: Page,
    /// Shown once the present page is gone.
    next: Option<Page>,
    /// The switch was just used here, so what follows from it may roll up.
    offer: bool,
    problem: Option<String>,
    /// Visible height and scale last given to the window.
    shown: (f32, f32),
    /// Whether the window has room for the list. It is no larger than what
    /// shows, except while that moves.
    tall: bool,
    /// Hides a change of size, for at most this many more pictures.
    cover: (Option<tm_win::Cover>, u8),
    autostart: bool,
    had_focus: bool,
    /// Something else was clicked while the window had to stay.
    left: bool,
    /// When the running apps were last asked about.
    last_check: Option<Instant>,
    last_ask: Instant,
    last_look: Option<Instant>,
    ask: Sender<Ask>,
    facts: Receiver<Fact>,
}

fn worker(paths: Paths, ctx: egui::Context, asks: Receiver<Ask>, tx: Sender<Fact>) {
    let send = |f| {
        let _ = tx.send(f);
        ctx.request_repaint();
    };
    let live = || {
        let state: State = store::load(&paths.state()).ok().flatten().unwrap_or_default();
        let on = state.active != NORMAL_ID;
        let mut apps = AppsUse::default();
        let mut closed: Vec<Closed> = Vec::new();
        if on && tm_win::is_simulated() {
            apps = tm_win::apps_use(Duration::ZERO);
        } else if on {
            apps = AppsUse::load(&paths.apps()).unwrap_or_default();
            let running = tm_win::still_running(&apps.heavy.iter().map(|h| h.path.clone()).collect::<Vec<_>>());
            apps.heavy.retain(|h| running.contains(&h.path));
        } else {
            closed = store::load(&paths.closed()).ok().flatten().unwrap_or_default();
            let running = tm_win::still_running(&closed.iter().map(|c| c.path.clone()).collect::<Vec<_>>());
            closed.retain(|c| !running.contains(&c.path));
        }
        Fact::Live(Box::new(Live { reading: tm_win::read_battery(), average_mw: tm_win::average_mw(), on, apps, closed }))
    };
    send(live());
    let b = tm_win::backend();
    let mut can: HashMap<_, _> = CATALOG.iter().map(|d| (d.id, probe(&*b, d.id))).collect();
    if !tm_win::refresh_rates().iter().any(|hz| *hz <= 48) {
        can.insert(SettingId::RefreshRate, Capability::Unavailable(BackendError::Unsupported));
    }
    send(Fact::Capabilities(can));
    drop(b);
    for a in asks {
        if let Ask::Running(paths) = &a {
            send(Fact::Running(tm_win::still_running(paths)));
            continue;
        }
        if let Ask::Send(c) = a {
            if !tm_win::send_command(&c) && !tm_win::is_simulated() {
                send(Fact::CommandFailed);
            }
            // The tray applies changes on its own thread.
            std::thread::sleep(Duration::from_millis(300));
        }
        send(live());
    }
}

/// The amount behind a tick box, where there is one worth knowing.
fn detail(c: &Config, tick: &Tick) -> String {
    let id = tick.ids[0];
    match (id, c.saving().settings.get(&id)) {
        (SettingId::Brightness, Some(Choice::ReduceBy(v))) => format!("by {v}%"),
        (SettingId::Brightness, Some(v)) => format!("to {}%", v.amount()),
        (SettingId::RefreshRate, Some(v)) => format!("to {} Hz", v.amount()),
        (SettingId::DisplayTimeout | SettingId::SleepTimeout, Some(v)) => format!("after {}", seconds_label(v.amount())),
        _ => String::new(),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext) -> App {
        theme::install(&cc.egui_ctx);
        let paths = Paths::discover();
        let (config, problem) = match Config::load(&paths.config()) {
            Ok(c) => (c, None),
            Err(_) => (Config::default(), Some("Your settings file could not be read.".into())),
        };
        cc.egui_ctx.set_theme(match config.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
        let (ask, asks) = channel();
        let (tx, facts) = channel();
        let (p, ctx) = (paths.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || worker(p, ctx, asks, tx));
        App {
            paths,
            config,
            live: Live::default(),
            loaded: false,
            want: None,
            capabilities: HashMap::new(),
            open: false,
            page: Page::Settings,
            next: None,
            offer: false,
            problem,
            shown: (0.0, 0.0),
            tall: false,
            cover: (None, 0),
            autostart: tm_win::autostart_enabled(),
            had_focus: false,
            left: false,
            last_check: None,
            last_ask: Instant::now(),
            last_look: None,
            ask,
            facts,
        }
    }

    fn receive(&mut self) {
        while let Ok(f) = self.facts.try_recv() {
            match f {
                Fact::Live(l) => {
                    self.live = *l;
                    self.loaded = true;
                    if self.want.is_some_and(|w| w.0 == self.live.on && !tm_win::is_simulated()) {
                        self.want = None;
                    }
                }
                Fact::Capabilities(c) => self.capabilities = c,
                Fact::Running(left) => self.follow(&left),
                Fact::CommandFailed => {
                    self.want = None;
                    self.problem = Some("Travel Mode is not responding.".into());
                }
            }
        }
        if self.want.is_some_and(|w| w.1.elapsed() > Duration::from_secs(20)) && !tm_win::is_simulated() {
            self.want = None;
            self.problem = Some("The switch did not take effect.".into());
        }
    }

    fn send(&self, c: Command) {
        let _ = self.ask.send(Ask::Send(c));
    }

    fn set(&mut self, on: bool) {
        self.problem = None;
        self.want = Some((on, Instant::now()));
        self.offer = true;
        if matches!(self.page, Page::Apps(_)) {
            self.open = false; // it was about the other position
        }
        self.send(Command::Activate(if on { POWER_SAVING_ID } else { NORMAL_ID }.into()));
    }

    /// Saved at once. The tray applies it right away if saving is on.
    fn tick(&mut self, tick: &Tick, on: bool) {
        let saved = Config::load(&self.paths.config()).and_then(|mut c| {
            c.set_tick(c.level, tick, on);
            c.save(&self.paths.config())?;
            Ok(c)
        });
        match saved {
            Ok(c) => {
                self.config = c;
                self.problem = None;
                self.send(Command::Reload);
            }
            Err(_) => self.problem = Some("That could not be saved.".into()),
        }
    }

    fn list_height(&self) -> f32 {
        match &self.page {
            Page::Settings => LIST,
            Page::Apps(p) => p.height,
        }
    }

    /// Rolls a page up, after rolling away another one.
    fn show_page(&mut self, page: Page) {
        self.next = Some(page);
        self.open = false;
    }

    /// The apps worth a choice at the moment.
    fn picker(&self) -> Option<Picker> {
        if self.live.on {
            let u = &self.live.apps;
            let before = |p: &str| self.config.close_apps.iter().any(|c| c.eq_ignore_ascii_case(p));
            let rows: Vec<_> = u.heavy.iter().map(|h| (h.path.clone(), h.why(&u.chip), before(&h.path))).collect();
            (!rows.is_empty()).then(|| Picker::new(Step::Close, rows))
        } else {
            let rows: Vec<_> = self.live.closed.iter().map(|c| (c.path.clone(), String::new(), true)).collect();
            (!rows.is_empty()).then(|| Picker::new(Step::Reopen, rows))
        }
    }

    /// Whether apps are closing or could still close by themselves.
    fn closing(&self) -> bool {
        self.open && matches!(&self.page, Page::Apps(p) if p.since.is_some() || p.step == Step::Force)
    }

    /// Follows the apps that were asked to close. Looking takes too long to do
    /// it while drawing.
    fn watch(&mut self, ctx: &egui::Context) {
        let every = Duration::from_millis(500);
        if !self.closing() {
            return;
        }
        ctx.request_repaint_after(every);
        if self.last_check.is_none_or(|t| t.elapsed() >= every) {
            self.last_check = Some(Instant::now());
            if let Page::Apps(p) = &self.page {
                let _ = self.ask.send(Ask::Running(p.rows.iter().map(|r| r.0.clone()).collect()));
            }
        }
    }

    fn follow(&mut self, left: &[String]) {
        if !self.closing() {
            return;
        }
        let Page::Apps(p) = &mut self.page else { return };
        let late = p.since.is_some_and(|t| t.elapsed() > Duration::from_secs(4));
        let chosen_left = p.rows.iter().any(|r| r.2 && left.contains(&r.0));
        if p.step == Step::Force {
            // Some close after all, once their question about unsaved work is answered.
            p.rows.retain(|r| left.contains(&r.0));
        }
        if p.rows.is_empty() || (p.since.is_some() && !chosen_left) {
            p.since = None;
            self.open = false;
            let _ = self.ask.send(Ask::Refresh);
        } else if late && p.step == Step::Force {
            p.since = None;
            self.open = false;
            self.problem = Some("Windows did not allow closing all of them.".into());
        } else if late {
            p.since = None;
            p.step = Step::Force;
            p.rows.retain(|r| r.2 && left.contains(&r.0));
        }
    }

    fn apps_page(&mut self, ui: &mut Ui) {
        let Page::Apps(p) = &mut self.page else { return };
        let c = palette(ui);
        let at = ui.max_rect().left_top();
        let (title, note, action) = match p.step {
            Step::Close => ("Probably using the most power", "Close the ones you do not need.", "Close"),
            Step::Force => ("Still running", "Forcing them loses anything unsaved in them.", "Force close"),
            Step::Reopen => ("Closed to save power", "Open them again?", "Reopen"),
        };
        ui.painter().text(at + vec2(10.0, 30.0), egui::Align2::LEFT_CENTER, title, bold(15.0), c.text);
        let color = if p.step == Step::Force { c.alert } else { c.muted };
        ui.painter().text(at + vec2(10.0, 52.0), egui::Align2::LEFT_CENTER, note, FontId::proportional(13.0), color);
        ui.add_space(70.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let busy = p.since.is_some();
        for (path, why, on) in &mut p.rows {
            let mut ticked = *on;
            if ui.push_id(&*path, |ui| tick_row(ui, stem(path), why, &mut ticked)).inner && !busy {
                *on = ticked;
            }
        }
        let bottom = at.y + p.height - 14.0;
        let row = Rect::from_min_max(pos2(at.x, bottom - 36.0), pos2(ui.max_rect().right(), bottom));
        let button = Rect::from_min_max(pos2(row.right() - 128.0, row.top()), row.max);
        let other = Rect::from_min_max(pos2(button.left() - 92.0, row.top()), pos2(button.left() - 8.0, row.bottom()));
        let chosen = p.chosen();
        let go = ui.add_enabled_ui(!busy && !chosen.is_empty(), |ui| main_button(ui, button, if busy { "Closing" } else { action })).inner.clicked();
        let later = ui.scope_builder(egui::UiBuilder::new().max_rect(other), |ui| text_button(ui, "Not now")).inner.clicked();
        let step = p.step;
        if go {
            if step == Step::Reopen {
                self.open = false;
            } else {
                p.since = Some(Instant::now());
            }
        }
        if step == Step::Close && go {
            // Ticked next time, unlike those left alone now.
            let shown: Vec<String> = p.rows.iter().map(|r| r.0.clone()).collect();
            let _ = Config::load(&self.paths.config()).and_then(|mut c| {
                c.close_apps.retain(|a| !shown.contains(a));
                c.close_apps.extend(chosen.iter().cloned());
                c.save(&self.paths.config())?;
                self.config = c;
                Ok(())
            });
        }
        if go {
            self.send(match step {
                Step::Reopen => Command::ReopenApps(chosen),
                _ => Command::CloseApps { paths: chosen, force: step == Step::Force },
            });
        } else if later {
            self.open = false;
            if step == Step::Reopen {
                self.live.closed.clear();
                self.send(Command::ReopenApps(vec![]));
            }
        }
    }

    /// Makes the window taller before the list rolls up and lower once it is
    /// gone. In between only the visible part changes, so the picture is never
    /// stretched on the way.
    fn show_part(&mut self, ctx: &egui::Context, visible: f32) {
        let scale = ctx.pixels_per_point();
        let tall = self.open || visible > BAR;
        let list = self.list_height();
        if (visible, scale) == self.shown && tall == self.tall {
            return;
        }
        let px = |v: f32| (v * scale).round() as i32;
        let (moved, resized) = (scale != self.shown.1, tall != self.tall);
        self.shown = (visible, scale);
        self.tall = tall;
        let height = px(if tall { BAR + list } else { BAR });
        let (width, top, margin, radius) = (px(WIDTH), height - px(visible), px(12.0), px(9.0));
        if resized && !moved {
            self.cover = (tm_win::cover(TITLE, px(BAR), radius), 30);
        }
        if tm_win::is_simulated() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(WIDTH, if tall { BAR + list } else { BAR })));
        }
        if moved || resized {
            tm_win::place(TITLE, width, height, top, margin, radius);
        } else {
            tm_win::reveal(TITLE, top, width, height, radius);
        }
        if moved {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    /// Takes the cover away once pictures of the right size have been shown.
    fn uncover(&mut self, ctx: &egui::Context, height: f32) {
        if self.cover.1 == 0 {
            return;
        }
        ctx.request_repaint();
        let wanted = if self.tall { BAR + self.list_height() } else { BAR };
        if (height - wanted).abs() < 2.0 {
            self.cover.1 = self.cover.1.min(7); // some wait in line to be shown
        }
        self.cover.1 -= 1; // never waits for ever
        if self.cover.1 == 0 {
            self.cover.0 = None;
        }
    }

    fn list(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let at = ui.max_rect().left_top();
        ui.painter().text(at + vec2(10.0, 32.0), egui::Align2::LEFT_CENTER, "When power saving is on", bold(15.0), p.text);
        ui.add_space(52.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for t in TICKS {
            let missing = t.ids.iter().all(|id| matches!(self.capabilities.get(id), Some(Capability::Unavailable(_))));
            let mut on = self.config.is_ticked(self.config.level, t);
            let text = if missing { "not available".into() } else { detail(&self.config, t) };
            if ui.add_enabled_ui(!missing, |ui| tick_row(ui, t.label, &text, &mut on)).inner {
                self.tick(t, on);
            }
        }
        ui.add_space(8.0);
        // About the program rather than the switch.
        let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 38.0));
        let part = |from: f32, to: f32| egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(from, row.top()), pos2(to, row.bottom())));
        let mut start = self.autostart;
        if ui.scope_builder(part(row.left(), row.left() + 196.0), |ui| tick_row(ui, "Start with Windows", "", &mut start)).inner {
            match tm_win::set_autostart(start) {
                Ok(()) => self.autostart = start,
                Err(_) => self.problem = Some("Windows did not allow that.".into()),
            }
        }
        let quit = ui.scope_builder(part(row.right() - 54.0, row.right()), |ui| text_button(ui, "Quit")).inner;
        let update = ui.scope_builder(part(row.right() - 126.0, row.right() - 56.0), |ui| text_button(ui, "Update")).inner;
        let command = if quit.on_hover_text("Puts your settings back and closes Travel Mode").clicked() {
            Command::RestoreAndQuit
        } else if update.on_hover_text("Look for a newer version now").clicked() {
            Command::Update
        } else {
            return;
        };
        // An update waits for this window to close, and a notification tells the rest.
        if tm_win::send_command(&command) || tm_win::is_simulated() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.problem = Some("Travel Mode is not responding.".into());
        }
    }

    fn bar(&mut self, ui: &mut Ui, bar: Rect, rolled: f32) {
        let p = palette(ui);
        let on = self.want.map_or(self.live.on, |w| w.0);
        let t = ui.ctx().animate_bool_with_time_and_easing(egui::Id::unique("on"), on, 0.22, egui::emath::easing::cubic_in_out);
        ui.painter().rect_filled(bar, 0.0, p.card);
        if t > 0.0 {
            gradient(ui.painter(), bar, 0.0, p.accent.gamma_multiply(t), p.accent2.gamma_multiply(t));
            glow(&ui.painter().with_clip_rect(bar), bar.right_top() - vec2(80.0, 0.0), 110.0, Color32::from_white_alpha((30.0 * t) as u8));
        }
        let (text, small) = (p.text.lerp_to_gamma(Color32::WHITE, t), p.muted.lerp_to_gamma(Color32::from_rgb(0xE4, 0xF0, 0xFF), t));
        let middle = bar.center().y;
        let line = |y: f32, s: &str, f: FontId, c: Color32| {
            ui.painter().text(pos2(bar.left() + EDGE, middle + y), egui::Align2::LEFT_CENTER, s, f, c);
        };
        // A third line leads to the apps. Room for it below the other two.
        let steady = self.want.is_none();
        let (heavy, closed): (Vec<&str>, Vec<&str>) =
            (self.live.apps.heavy.iter().map(|h| h.name()).collect(), self.live.closed.iter().map(|c| stem(&c.path)).collect());
        let (intro, all) = if self.live.on { ("Using the most: ", heavy) } else { ("Reopen ", closed) };
        let note = steady && !all.is_empty();
        let up = 9.0 * ui.ctx().animate_bool_with_time(egui::Id::unique("note"), note, 0.2);
        let mut to_apps = false;
        if note {
            // As many names as fit on the line.
            let width = bar.width() - 2.0 * EDGE - 14.0;
            let color = p.accent_text.lerp_to_gamma(Color32::WHITE, t);
            let line = |most| ui.painter().layout_no_wrap(format!("{intro}{}", names(&all, most)), theme::medium(12.5), color);
            let galley = (2..=4).rev().map(line).find(|l| l.size().x <= width).unwrap_or_else(|| line(1));
            let at = Rect::from_min_size(pos2(bar.left() + EDGE, middle + 19.0), galley.size() + vec2(14.0, 4.0));
            let r = ui.interact(at.expand2(vec2(6.0, 2.0)), egui::Id::unique("apps"), egui::Sense::click());
            if r.hovered() || r.has_focus() {
                ui.painter().rect_filled(r.rect, 6.0, color.gamma_multiply(0.16));
            }
            let end = pos2(at.left() + galley.size().x + 7.0, at.center().y);
            ui.painter().galley(pos2(at.left(), at.center().y - galley.size().y / 2.0), galley, color);
            ui.painter().line(vec![end + vec2(0.0, -3.5), end + vec2(3.5, 0.0), end + vec2(0.0, 3.5)], egui::Stroke::new(1.5, color));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Choose apps"));
            to_apps = r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        }
        if to_apps {
            self.offer = false;
            if self.open && matches!(self.page, Page::Apps(_)) {
                self.open = false;
            } else if let Some(p) = self.picker() {
                self.show_page(Page::Apps(p));
            }
        }
        line(-10.0 - up, if on { "Power saving" } else { "Normal" }, bold(20.0), text);
        let r = &self.live.reading;
        let battery = match (r.percent, r.runtime_from(self.live.average_mw, self.config.reserve_percent)) {
            (Some(v), Runtime::Estimate { minutes, .. }) => format!("{v}% battery, {} left", duration_label(minutes)),
            (Some(v), _) if r.on_external_power == Some(true) => format!("{v}% battery, plugged in"),
            (Some(v), _) => format!("{v}% battery"),
            _ => String::new(),
        };
        match &self.problem {
            Some(s) => line(13.0 - up, s, theme::medium(12.5), p.alert.lerp_to_gamma(Color32::WHITE, t)),
            None => line(13.0 - up, &battery, FontId::proportional(13.0), small),
        }
        let toggle = Rect::from_center_size(pos2(bar.right() - EDGE - 32.0, middle - up), vec2(64.0, 34.0));
        let ready = self.loaded;
        if ui.add_enabled_ui(ready, |ui| switch(ui, toggle, on, t)).inner.clicked() {
            self.set(!on);
        }
        let cog = Rect::from_center_size(pos2(toggle.left() - 32.0, middle - up), vec2(36.0, 36.0));
        let settings = matches!(self.page, Page::Settings);
        if gear(ui, cog, self.open && settings, if settings { rolled } else { 0.0 }, small).clicked() {
            self.offer = false;
            if self.open && settings {
                self.open = false;
            } else {
                self.show_page(Page::Settings);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.receive();
        let p = palette(ui);
        let ctx = ui.ctx().clone();
        self.watch(&ctx);
        if let Ok(f) = std::env::var("TM_TRACE") {
            use std::io::Write;
            let (ev, t, hover) = ui.input(|i| (format!("{:?}", i.events), i.time, i.pointer.latest_pos()));
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(f) {
                let step = if let Page::Apps(p) = &self.page { format!("step {} since {}", p.step as u8, p.since.is_some()) } else { "settings".into() };
                let _ = writeln!(f, "event: {t:.3} {step} open {} left {} cover {} {hover:?} why {:?} {ev}", self.open, self.left, self.cover.1, ctx.repaint_causes().iter().map(|c| c.to_string()).collect::<Vec<_>>());
            }
        }
        if self.offer && !self.open && self.next.is_none() && self.want.is_none() {
            if let Some(p) = self.picker() {
                self.offer = false;
                self.show_page(Page::Apps(p));
            }
        }
        let time = if tm_win::animations_enabled() { 0.28 } else { 0.0 };
        // The window grows first.
        let height = ui.max_rect().height();
        self.uncover(&ctx, height);
        let room = height > BAR + self.list_height() - 2.0 && self.cover.1 == 0;
        let rolled = ctx.animate_bool_with_time_and_easing(egui::Id::unique("open"), self.open && room, time, egui::emath::easing::cubic_in_out);
        if rolled == 0.0 && !self.open && self.cover.1 == 0 && !self.tall {
            if let Some(n) = self.next.take() {
                self.page = n;
                self.open = true;
            }
        }
        let list_height = self.list_height();
        self.show_part(&ctx, BAR + list_height * rolled);

        egui::CentralPanel::default().frame(Frame::new().fill(p.page)).show(ui, |ui| {
            // Everything hangs from the bottom edge, which never moves.
            let all = ui.max_rect();
            let bar = Rect::from_min_max(pos2(all.left(), all.bottom() - BAR), all.max);
            if rolled > 0.0 {
                let list = Rect::from_min_size(pos2(all.left(), bar.top() - list_height * rolled), vec2(all.width(), list_height)).shrink2(vec2(EDGE - 10.0, 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                    ui.set_clip_rect(Rect::from_min_max(all.min, bar.right_top()));
                    match self.page {
                        Page::Settings => self.list(ui),
                        Page::Apps(_) => self.apps_page(ui),
                    }
                });
            }
            self.bar(ui, bar, rolled);
        });

        // Closes like other pop-ups once something else is clicked. Only a real
        // change of focus counts: a window that is still opening has none yet.
        let (gained, lost, escape) = ui.input(|i| {
            let has = |v| i.events.iter().any(|e| matches!(e, Event::WindowFocused(f) if *f == v));
            (has(true), has(false), i.key_pressed(Key::Escape))
        });
        self.had_focus |= gained;
        self.left = (self.left || (self.had_focus && lost)) && !gained;
        // An app that is asked to close may come forward to ask about unsaved
        // work. The window waits for the outcome.
        if escape || (self.left && !self.closing()) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let every = Duration::from_millis(if self.want.is_some() { 500 } else { 3000 });
        if self.last_ask.elapsed() >= every {
            self.last_ask = Instant::now();
            let _ = self.ask.send(Ask::Refresh);
        }
        // Each look takes ten seconds and can wake the graphics chip.
        if self.live.on && self.want.is_none() && self.last_look.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            self.last_look = Some(Instant::now());
            self.send(Command::LookAtApps);
        }
        if self.next.is_some() {
            ctx.request_repaint();
        }
        ctx.request_repaint_after(every);
    }
}

fn main() -> eframe::Result {
    if tm_win::bring_forward(TITLE) {
        return Ok(());
    }
    let icon = egui::IconData { rgba: tm_core::icon::render(64, tm_core::icon::Mark::Saving, tm_core::icon::DARK), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon)
            .with_inner_size([WIDTH, BAR])
            .with_resizable(false)
            .with_decorations(false)
            .with_taskbar(false)
            .with_always_on_top(),
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(windows)]
        wgpu_options: integrated_graphics(),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[cfg(windows)]
fn integrated_graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut c = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(s) = &mut c.wgpu_setup {
        s.instance_descriptor.backends = wgpu::Backends::DX12;
        s.power_preference = wgpu::PowerPreference::LowPower;
    }
    c
}
