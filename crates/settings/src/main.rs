#![cfg_attr(windows, windows_subsystem = "windows")]
//! Settings window. It edits the configuration and asks the tray to act; it
//! never changes power settings itself and exits fully when closed.
mod pages;
mod panel;
mod theme;
mod widgets;

use eframe::egui::{self, vec2, Color32, Frame, Margin, RichText, ScrollArea, Sense, Ui, Role, WidgetInfo};
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use tm_core::battery::{Reading, Usage};
use tm_core::catalog::CATALOG;
use tm_core::command::Command;
use tm_core::config::{probe, Capability, Config, Paths, Theme, MAX_LEVEL};
use tm_core::engine::State;
use tm_core::{store, SettingId};
use tm_win::GpuReport;
use widgets::Icon;

use tm_core::command::SETTINGS_TITLE as TITLE;

pub const PAGES: &[(Icon, &str, &str)] = &[
    (Icon::Profiles, "Profiles", "profiles"),
    (Icon::Graphics, "Graphics", "graphics"),
    (Icon::Apps, "Background apps", "apps"),
    (Icon::Source, "Power source", "source"),
    (Icon::Monitoring, "Battery use", "monitoring"),
    (Icon::Automation, "Automation", "automation"),
    (Icon::General, "General", "general"),
    (Icon::Advanced, "Advanced", "advanced"),
    (Icon::Diagnostics, "Diagnostics and recovery", "diagnostics"),
];

/// What the background thread learns about the computer.
enum Fact {
    Live(Box<Live>),
    Capabilities(HashMap<SettingId, Capability>),
    Rates(Vec<u32>),
    Apps(Vec<String>),
    Gpu(GpuReport),
    CommandFailed,
}
#[derive(Default)]
pub struct Live {
    pub reading: Reading,
    pub average_mw: Option<u32>,
    pub tray: bool,
    pub state: State,
    pub usage: Usage,
    pub mode: Option<String>,
    pub scheme: Option<String>,
}

enum Ask {
    Refresh,
    Send(Command),
    Gpu,
    Apps,
}

pub struct App {
    pub paths: Paths,
    pub config: Config,
    /// Set when the file could not be read. Nothing is saved until resolved.
    pub config_error: Option<String>,
    pub page: Icon,
    /// The pop-up panel rather than the full window.
    pub is_panel: bool,
    /// Stop chosen in the panel but not confirmed.
    pub pick: Option<u8>,
    /// Tick boxes changed in the panel but not confirmed, by stop and row.
    pub ticks: BTreeMap<(u8, usize), bool>,
    pub was_focused: bool,
    /// The panel has had the keyboard focus since it opened.
    pub had_focus: bool,
    placed: bool,
    /// Whether the title bar was last coloured for dark mode.
    title_bar: Option<bool>,
    /// Profile being edited, which need not be the one in use.
    pub editing: u8,
    /// Shows the less common settings.
    pub more: bool,
    pub live: Live,
    pub loaded: bool,
    pub capabilities: HashMap<SettingId, Capability>,
    pub rates: Vec<u32>,
    pub apps: Vec<String>,
    pub gpu: Option<GpuReport>,
    pub gpu_busy: bool,
    pub notice: Option<(String, bool)>,
    pub autostart: bool,
    pub app_entry: String,
    dirty: bool,
    last_ask: Instant,
    ask: Sender<Ask>,
    facts: Receiver<Fact>,
}

fn worker(paths: Paths, ctx: egui::Context, asks: Receiver<Ask>, tx: Sender<Fact>) {
    let send = |f| {
        let _ = tx.send(f);
        ctx.request_repaint();
    };
    let live = || {
        Fact::Live(Box::new(Live {
            reading: tm_win::read_battery(),
            average_mw: tm_win::average_mw(),
            tray: tm_win::tray_running(),
            state: store::load(&paths.state()).ok().flatten().unwrap_or_default(),
            usage: store::load(&paths.usage()).ok().flatten().unwrap_or_default(),
            mode: tm_win::effective_power_mode(),
            scheme: tm_win::active_scheme(),
        }))
    };
    send(live());
    let b = tm_win::backend();
    send(Fact::Capabilities(CATALOG.iter().map(|d| (d.id, probe(&*b, d.id))).collect()));
    send(Fact::Rates(tm_win::refresh_rates()));
    drop(b);
    for a in asks {
        match a {
            Ask::Refresh => send(live()),
            Ask::Send(c) => {
                if !tm_win::send_command(&c) && !tm_win::is_simulated() {
                    send(Fact::CommandFailed);
                }
                // The tray applies changes on its own thread.
                std::thread::sleep(Duration::from_millis(700));
                send(live());
            }
            Ask::Gpu => send(Fact::Gpu(tm_win::gpu_report())),
            Ask::Apps => send(Fact::Apps(tm_win::running_apps())),
        }
    }
}

impl App {
    fn new(cc: &eframe::CreationContext, page: Icon, is_panel: bool, editing: Option<u8>) -> App {
        theme::install(&cc.egui_ctx);
        let paths = Paths::discover();
        let (config, config_error) = match Config::load(&paths.config()) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e.to_string())),
        };
        let editing = editing.unwrap_or(config.level).clamp(1, MAX_LEVEL);
        let (ask, asks) = channel();
        let (tx, facts) = channel();
        let (p, ctx) = (paths.clone(), cc.egui_ctx.clone());
        std::thread::spawn(move || worker(p, ctx, asks, tx));
        let app = App {
            paths,
            config,
            config_error,
            page,
            is_panel,
            pick: None,
            ticks: BTreeMap::new(),
            was_focused: false,
            had_focus: false,
            placed: false,
            title_bar: None,
            editing,
            more: false,
            live: Live::default(),
            loaded: false,
            capabilities: HashMap::new(),
            rates: vec![],
            apps: vec![],
            gpu: None,
            gpu_busy: false,
            notice: None,
            autostart: tm_win::autostart_enabled(),
            app_entry: String::new(),
            dirty: false,
            last_ask: Instant::now(),
            ask,
            facts,
        };
        app.apply_theme(&cc.egui_ctx);
        app
    }

    pub fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.config.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
    }
    pub fn send(&self, c: Command) {
        let _ = self.ask.send(Ask::Send(c));
    }
    pub fn check_gpu(&mut self) {
        self.gpu_busy = true;
        let _ = self.ask.send(Ask::Gpu);
    }
    pub fn list_apps(&self) {
        let _ = self.ask.send(Ask::Apps);
    }
    pub fn touch(&mut self) {
        self.dirty = true;
    }
    pub fn save_now(&mut self) {
        self.dirty = false;
        if self.config_error.is_some() {
            return;
        }
        match self.config.save(&self.paths.config()) {
            Ok(()) => self.send(Command::Reload),
            Err(e) => self.notice = Some((format!("Your changes could not be saved. {e}"), true)),
        }
    }

    fn receive(&mut self) {
        while let Ok(f) = self.facts.try_recv() {
            match f {
                Fact::Live(l) => {
                    self.live = *l;
                    self.loaded = true;
                }
                Fact::Capabilities(c) => self.capabilities = c,
                Fact::Rates(r) => self.rates = r,
                Fact::Apps(a) => self.apps = a,
                Fact::Gpu(g) => {
                    self.gpu = Some(g);
                    self.gpu_busy = false;
                }
                Fact::CommandFailed => {
                    self.notice = Some(("The tray icon is not responding, so nothing changed. Start Travel Mode and try again.".into(), true));
                }
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui);
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
            widgets::gradient(ui.painter(), rect, 9.0, p.accent, p.accent2);
            widgets::icon(ui, rect.shrink(7.0), Icon::Battery, Color32::WHITE);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Travel Mode").font(theme::bold(15.0)).color(p.text));
                let battery = self.live.reading.percent.map(|v| format!("{v}% battery, ")).unwrap_or_default();
                ui.label(RichText::new(format!("{battery}{}", self.active_name().to_lowercase())).small().color(p.muted));
            });
        });
        ui.add_space(16.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        ScrollArea::vertical().show(ui, |ui| {
            for (ic, label, _) in PAGES {
                let selected = self.page == *ic;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, *label));
                if r.clicked() {
                    self.notice = None;
                    self.page = *ic;
                }
                let fill = if selected { if ui.visuals().dark_mode { p.tint } else { p.card } } else if r.hovered() || r.has_focus() { p.hover.gamma_multiply(0.5) } else { Color32::TRANSPARENT };
                ui.painter().rect_filled(rect, 7.0, fill);
                if selected {
                    let mark = egui::Rect::from_center_size(rect.left_center() + vec2(2.0, 0.0), vec2(3.0, 18.0));
                    ui.painter().rect_filled(mark, 1.5, p.accent_text);
                }
                if r.has_focus() {
                    ui.painter().rect_stroke(rect.shrink(1.0), 7.0, egui::Stroke::new(2.0, p.accent_text), egui::StrokeKind::Middle);
                }
                let color = if selected { p.accent_text } else { p.text };
                let box_ = egui::Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(18.0, 18.0));
                widgets::icon(ui, box_, *ic, color);
                let font = if selected { theme::bold(13.5) } else { egui::FontId::proportional(13.5) };
                ui.painter().text(rect.left_center() + vec2(42.0, 0.0), egui::Align2::LEFT_CENTER, label, font, p.text);
                r.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.receive();
        let p = theme::palette(ui);
        if self.is_panel {
            if !self.placed {
                self.placed = true;
                App::place_panel(ui.ctx());
            }
            egui::CentralPanel::default().frame(Frame::new().fill(p.page).inner_margin(Margin::same(24))).show(ui, |ui| self.panel(ui));
            return;
        }
        let dark = ui.visuals().dark_mode;
        if self.title_bar != Some(dark) {
            self.title_bar = Some(dark);
            tm_win::color_title_bar(TITLE, [p.side.r(), p.side.g(), p.side.b()], dark);
        }
        // The panel saves the chosen stop to the same file.
        let focused = ui.input(|i| i.focused);
        if focused && !self.was_focused && !self.dirty && self.config_error.is_none() {
            if let Ok(c) = Config::load(&self.paths.config()) {
                self.config = c;
            }
            let _ = self.ask.send(Ask::Refresh);
        }
        self.was_focused = focused;
        egui::Panel::left("nav")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(246.0)
            .frame(Frame::new().fill(p.side).inner_margin(Margin::symmetric(10, 0)))
            .show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(Frame::new().fill(p.page)).show(ui, |ui| {
            ScrollArea::vertical().id_salt(PAGES.iter().position(|x| x.0 == self.page)).auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin { left: 32, right: 32, top: 26, bottom: 32 }).show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(820.0));
                    let label = PAGES.iter().find(|x| x.0 == self.page).map_or("", |x| x.1);
                    ui.label(RichText::new(label).heading().color(p.text));
                    ui.add_space(8.0);
                    self.banners(ui);
                    self.show_page(ui);
                });
            });
        });
        // Save once the pointer is released, not at every slider step.
        if self.dirty && !ui.input(|i| i.pointer.any_down()) && !ui.egui_wants_keyboard_input() {
            self.save_now();
        }
        // Live figures refresh only while someone is looking at them.
        let wants_live = matches!(self.page, Icon::Monitoring | Icon::Source | Icon::Diagnostics);
        if wants_live && ui.input(|i| i.focused) {
            if self.last_ask.elapsed() >= Duration::from_secs(5) {
                self.last_ask = Instant::now();
                let _ = self.ask.send(Ask::Refresh);
            }
            ui.request_repaint_after(Duration::from_secs(5));
        }
    }

    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.leave();
    }
    #[cfg(not(windows))]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.leave();
    }
}
impl App {
    fn leave(&mut self) {
        if self.dirty && self.config_error.is_none() && self.config.save(&self.paths.config()).is_ok() {
            tm_win::send_command(&Command::Reload);
        }
    }
}

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let arg = args.next().unwrap_or_default();
    let editing = args.next().and_then(|l| l.parse().ok());
    let is_panel = arg == "panel";
    let title = if is_panel { panel::TITLE } else { TITLE };
    if tm_win::bring_forward(title) {
        return Ok(());
    }
    let page = PAGES.iter().find(|p| p.2 == arg).map_or(Icon::Profiles, |p| p.0);
    let icon = egui::IconData { rgba: tm_core::icon::render(64, tm_core::icon::Mark::Saving, tm_core::icon::DARK), width: 64, height: 64 };
    let mut window = egui::ViewportBuilder::default().with_icon(icon);
    window = if is_panel {
        window.with_inner_size(panel::SIZE).with_resizable(false).with_decorations(false).with_taskbar(false).with_always_on_top()
    } else {
        window.with_inner_size([1040.0, 760.0]).with_min_inner_size([820.0, 520.0])
    };
    let options = eframe::NativeOptions {
        viewport: window,
        centered: !is_panel,
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        #[cfg(windows)]
        wgpu_options: integrated_graphics(),
        ..Default::default()
    };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(App::new(cc, page, is_panel, editing)))))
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
