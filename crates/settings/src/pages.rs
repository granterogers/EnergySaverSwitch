//! Contents of each settings page.
use crate::theme::{self, palette};
use crate::widgets::*;
use crate::App;
use eframe::egui::{self, vec2, Color32, Margin, RichText, Sense, Stroke, Ui, Role, WidgetInfo};
use tm_core::battery::{duration_label, Runtime};
use tm_core::catalog::{is_protected_process, seconds_label, Category, Kind, SettingDef, CATALOG, GUIDED};
use tm_core::command::Command;
use tm_core::config::*;
use tm_core::engine::{Outcome, Status};
use tm_core::rules::{Rule, Trigger};
use tm_core::{Scope, SettingId};

type Options<T> = Vec<(T, String)>;

fn watts(mw: impl Into<f64>) -> String {
    format!("{:.1} W", mw.into() / 1000.0)
}
fn unknown() -> String {
    "Not reported".into()
}

fn fact(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        let (muted, text) = (palette(ui).muted, palette(ui).text);
        ui.allocate_ui_with_layout(vec2(300.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(300.0);
            ui.label(RichText::new(label).color(muted));
        });
        ui.add(egui::Label::new(RichText::new(value).color(text)).wrap());
    });
}

impl App {
    pub fn show_page(&mut self, ui: &mut Ui) {
        match self.page {
            Icon::Profiles => self.profiles(ui),
            Icon::Graphics => self.graphics(ui),
            Icon::Apps => self.background(ui),
            Icon::Source => self.source(ui),
            Icon::Monitoring => self.monitoring(ui),
            Icon::Automation => self.automation(ui),
            Icon::General => self.general(ui),
            Icon::Advanced => self.advanced(ui),
            _ => self.diagnostics(ui),
        }
    }

    pub fn banners(&mut self, ui: &mut Ui) {
        if tm_win::is_simulated() {
            help(ui, "Preview with a simulated laptop. Nothing on this computer changes.");
        }
        if let Some(e) = self.config_error.clone() {
            card(ui, |ui| {
                title(ui, "Your settings file could not be read");
                help(ui, &format!("{e} It has not been changed, and edits here will not be saved until you decide."));
                if ui.button("Start again with default settings").clicked() {
                    self.config_error = None;
                    self.save_now();
                }
            });
        }
        if self.loaded && !self.live.tray {
            card(ui, |ui| {
                row(ui, "Travel Mode is not running", "Start the tray icon to switch Power Saving on and see live figures.", |ui| {
                    if primary(ui, "Start Travel Mode").clicked() {
                        tm_win::start_tray();
                    }
                });
            });
        }
        let unresolved = self.live.state.unresolved();
        if unresolved > 0 && self.page != Icon::Diagnostics {
            card(ui, |ui| {
                row(ui, &format!("{unresolved} original setting{} still to restore", if unresolved == 1 { "" } else { "s" }),
                    "Travel Mode keeps trying. Reconnect any display or adapter that was removed, or see the details.", |ui| {
                    if ui.button("Show details").clicked() {
                        self.page = Icon::Diagnostics;
                    }
                });
            });
        }
        if let Some((text, bad)) = self.notice.clone() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    if bad { warn(ui, &text) } else { name(ui, &text) }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Dismiss").clicked() {
                            self.notice = None;
                        }
                    });
                });
            });
        }
    }

    /// Name of the profile in use, or Off.
    pub fn active_name(&self) -> String {
        if self.live.state.active == NORMAL_ID { "Off".into() } else { self.config.level_name().into() }
    }

    pub fn runtime(&self) -> Runtime {
        self.live.reading.runtime_from(self.live.average_mw, self.config.reserve_percent)
    }

    fn battery(&mut self, ui: &mut Ui) {
        let r = self.live.reading.clone();
        let state = self.live.state.clone();
        let boosting = state.boost.is_some();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                self.gauge(ui, r.percent, 124.0, false);
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    let (text, muted) = (palette(ui).text, palette(ui).muted);
                    let mode = if boosting { "Performance boost".into() } else { self.active_name() };
                    ui.label(RichText::new(mode).font(theme::bold(22.0)).color(text));
                    let line = match (r.on_external_power, r.discharge_mw()) {
                        _ if !self.loaded => "Reading battery…".into(),
                        _ if r.batteries == 0 => "No battery detected".into(),
                        (Some(true), _) => match r.rate_mw {
                            Some(mw) if mw > 500 => format!("External power connected, charging at {}", watts(mw as f64)),
                            Some(mw) if mw < -500 => format!("External power connected, but the battery still drains at {}", watts(-mw as f64)),
                            _ => "External power connected".into(),
                        },
                        (_, Some(mw)) => format!("Using {} from the battery", watts(mw)),
                        _ => "On battery".into(),
                    };
                    ui.label(RichText::new(line).color(muted));
                    match self.runtime() {
                        Runtime::Estimate { minutes, conservative } => {
                            ui.label(RichText::new(format!("About {} left", duration_label(minutes))).font(theme::medium(16.0)).color(text));
                            help(ui, &format!("{} if you use it a little harder. Estimated from recent use.", duration_label(conservative)));
                        }
                        Runtime::Settling => help(ui, "Time remaining appears after about two minutes on battery."),
                        Runtime::Unavailable => {}
                    }
                });
            });
        });
    }

    fn portable_row(&mut self, ui: &mut Ui) {
        let mut on = self.live.state.portable;
        if toggle_row(ui, "Portable power mode", "Keep saving energy when plugged in. Use this with a power bank, which Windows treats like a wall charger.", &mut on) {
            self.live.state.portable = on;
            self.send(Command::Portable(on));
        }
    }

    /// Battery ring. `on_blue` is for banners.
    pub fn gauge(&self, ui: &mut Ui, percent: Option<u32>, size: f32, on_blue: bool) {
        let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, percent.map_or("Battery level not reported".into(), |p| format!("Battery {p}%"))));
        let p = palette(ui);
        let (track, fill, text) = if on_blue { (Color32::from_white_alpha(50), Color32::WHITE, Color32::WHITE) } else { (p.control, p.accent, p.text) };
        let (c, width) = (rect.center(), size * 0.075);
        let radius = size / 2.0 - width;
        ui.painter().circle_stroke(c, radius, Stroke::new(width, track));
        if let Some(v) = percent.filter(|v| *v > 0) {
            let sweep = v.min(100) as f32 / 100.0 * std::f32::consts::TAU;
            let pts: Vec<_> = (0..=72).map(|i| i as f32 / 72.0 * sweep - std::f32::consts::FRAC_PI_2).map(|a| c + vec2(a.cos(), a.sin()) * radius).collect();
            for end in [pts[0], pts[72]] {
                ui.painter().circle_filled(end, width / 2.0, fill);
            }
            ui.painter().line(pts, Stroke::new(width, fill));
        }
        ui.painter().text(c, egui::Align2::CENTER_CENTER, percent.map_or("–".into(), |v| format!("{v}%")), theme::bold(size * 0.23), text);
    }

    fn guided(&self, ui: &mut Ui, category: Category) {
        for g in GUIDED.iter().filter(|g| g.category == category) {
            card(ui, |ui| {
                row(ui, g.name, g.help, |ui| {
                    if ui.button("Open Windows Settings").clicked() {
                        tm_win::open_uri(g.uri);
                    }
                });
            });
        }
    }

    fn problem(&self, id: SettingId) -> Option<String> {
        match self.capabilities.get(&id) {
            Some(Capability::Unavailable(e)) => Some(e.to_string()),
            _ => None,
        }
    }

    fn setting(&mut self, ui: &mut Ui, d: &SettingDef) {
        let problem = self.problem(d.id);
        let old = self.config.level_profile(self.editing).get(&d.id).copied();
        let rates = self.rates.clone();
        // An unavailable setting can still be cleared, but not newly chosen.
        let usable = problem.is_none() || old.is_some();
        let (ic, text) = brief(d);
        let new = setting_card(ui, ic, d.name, text, d.help, problem.as_deref(), |ui| {
            ui.add_enabled_ui(usable, |ui| edit(ui, d, old, &rates)).inner
        });
        if new != old {
            self.config.choose(self.editing, d.id, new);
            self.touch();
        }
    }

    /// On or off for something people think of as a switch.
    fn radio(&mut self, ui: &mut Ui, ic: Icon, id: SettingId, label: &str, text: &str) {
        let problem = self.problem(id);
        let mut off = self.config.level_profile(self.editing).get(&id) == Some(&Choice::Set(0));
        let changed = setting_card(ui, ic, label, text, "", problem.as_deref(), |ui| {
            ui.add_enabled_ui(problem.is_none() || off, |ui| toggle(ui, &mut off, label).changed()).inner
        });
        if changed {
            self.config.choose(self.editing, id, off.then_some(Choice::Set(0)));
            self.touch();
        }
    }

    /// Name, purpose and strength of the profile being edited.
    fn profile_banner(&mut self, ui: &mut Ui, level: u8) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 116.0), Sense::hover());
        banner(ui, rect, 14.0);
        let in_use = self.live.state.active != NORMAL_ID && level == self.config.level;
        let at = rect.left_top() + vec2(26.0, 0.0);
        let soft = Color32::from_rgb(0xE4, 0xF0, 0xFF);
        let paint = ui.painter();
        paint.text(at + vec2(0.0, 36.0), egui::Align2::LEFT_CENTER, level_name(level), theme::bold(27.0), Color32::WHITE);
        paint.text(at + vec2(0.0, 63.0), egui::Align2::LEFT_CENTER, level_purpose(level), egui::FontId::proportional(14.0), Color32::WHITE);
        let note = if in_use { "In use now. Changes take effect straight away." } else { "Not in use. Changes apply the next time you choose it." };
        paint.text(at + vec2(0.0, 87.0), egui::Align2::LEFT_CENTER, note, egui::FontId::proportional(12.5), soft);
        // Rising bars, one per step.
        for i in 0..MAX_LEVEL {
            let h = 20.0 + 14.0 * f32::from(i);
            let x = rect.right() - 118.0 + 24.0 * f32::from(i);
            let bar = egui::Rect::from_min_max(egui::pos2(x, rect.bottom() - 26.0 - h), egui::pos2(x + 14.0, rect.bottom() - 26.0));
            paint.rect_filled(bar, 4.0, if i < level { Color32::WHITE } else { Color32::from_white_alpha(60) });
        }
    }

    /// One tab per slider stop, with everything that stop changes.
    fn profiles(&mut self, ui: &mut Ui) {
        use SettingId::*;
        help(ui, "Choose a profile, then decide what it changes. Each one keeps its own settings.");
        ui.add_space(4.0);
        if let Some(l) = tabs(ui, &LEVELS, self.editing as usize - 1) {
            self.editing = l as u8 + 1;
        }
        let level = self.editing;
        ui.add_space(2.0);
        self.profile_banner(ui, level);

        let sections: [(&str, &[SettingId]); 4] = [
            ("Connections", &[WifiPowerSaving]),
            ("Screen", &[Brightness, DisplayTimeout, RefreshRate]),
            ("Processor", &[ProcessorBoost, ProcessorMax, ProcessorEpp]),
            ("Windows power", &[PowerMode, EnergySaverThreshold, PcieLinkPower]),
        ];
        ui.spacing_mut().item_spacing.y = 4.0;
        for (heading, ids) in sections {
            ui.add_space(14.0);
            title(ui, heading);
            ui.add_space(4.0);
            if heading == "Connections" {
                self.radio(ui, Icon::Connectivity, WifiRadio, "Turn Wi-Fi off", "No internet. Download films first.");
                self.radio(ui, Icon::Bluetooth, BluetoothRadio, "Turn Bluetooth off", "Disconnects wireless headphones and mice.");
            }
            for id in ids {
                self.setting(ui, id.def());
            }
        }
        ui.add_space(12.0);
        let shown = |id: SettingId| matches!(id, WifiRadio | BluetoothRadio) || sections.iter().any(|s| s.1.contains(&id));
        let label = if self.more { "Hide the less common settings" } else { "Show the less common settings" };
        if ui.button(label).clicked() {
            self.more = !self.more;
        }
        ui.add_space(4.0);
        if self.more {
            for d in CATALOG.iter().filter(|d| d.kind != Kind::Internal && !shown(d.id)) {
                self.setting(ui, d);
            }
            for c in [Category::Display, Category::Connectivity, Category::Peripherals, Category::Sleep, Category::Processor] {
                self.guided(ui, c);
            }
        }
        card(ui, |ui| {
            let reset = row(ui, &format!("Reset {}", level_name(level)), "Undoes every change you made to this profile.", |ui| {
                ui.add_enabled_ui(self.config.is_edited(level), |ui| ui.button("Reset").clicked()).inner
            });
            if reset {
                self.config.reset_level(level);
                self.touch();
            }
        });
    }

    fn external_row(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            let mut on = self.config.saving().external_power;
            if toggle_row(ui, "Also save power when plugged in", "Applies to every profile. Windows keeps separate settings for battery and external power. When this is off, the plugged-in ones stay as they are unless portable power mode is on.", &mut on) {
                self.config.saving_mut().external_power = on;
                self.touch();
            }
        });
    }

    fn graphics(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            title(ui, "Graphics activity");
            help(ui, "Shows which apps hold memory on each graphics processor. Checking can wake a sleeping one, so it happens only when you ask.");
            ui.add_space(4.0);
            ui.add_enabled_ui(!self.gpu_busy, |ui| {
                if ui.button(if self.gpu_busy { "Checking…" } else { "Check now" }).clicked() {
                    self.check_gpu();
                }
            });
            if let Some(g) = &self.gpu {
                for a in &g.adapters {
                    ui.add_space(8.0);
                    name(ui, &a.name);
                    help(ui, &format!("{:.0}% busy, {} MB dedicated memory", a.busy_percent, a.dedicated_mb));
                    for (app, mb) in a.apps.iter().take(10) {
                        fact(ui, app, format!("{mb} MB"));
                    }
                    if a.apps.is_empty() {
                        help(ui, "No app holds a notable amount of its memory.");
                    }
                }
                if g.adapters.is_empty() {
                    help(ui, "No graphics processor was reported.");
                }
                if let Some(n) = &g.note {
                    warn(ui, n);
                }
            }
        });
        self.guided(ui, Category::Graphics);
        card(ui, |ui| {
            title(ui, "What Travel Mode leaves alone");
            help(ui, "It never disables a graphics processor, because external displays, docks and running AI models may depend on it. If an app with its own AI model keeps the dedicated processor busy, look for a processor-only option in that app and compare the battery use of both.");
        });
    }

    fn background(&mut self, ui: &mut Ui) {
        help(ui, "These apply to every profile.");
        ui.add_space(6.0);
        card(ui, |ui| {
            title(ui, "Efficiency mode");
            help(ui, "While Power Saving is on, Windows runs these apps on efficient cores and at lower speeds. They keep working. Suits sync tools, launchers and updaters, but not apps you are waiting on.");
            ui.add_space(6.0);
            let mut remove = None;
            for (n, a) in self.config.saving().efficient_apps.iter().enumerate() {
                ui.horizontal(|ui| {
                    name(ui, a);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(n);
                        }
                    });
                });
            }
            if let Some(n) = remove {
                self.config.saving_mut().efficient_apps.remove(n);
                self.touch();
            }
            if let Some(a) = self.app_input(ui, "eco") {
                let list = &mut self.config.saving_mut().efficient_apps;
                if !list.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                    list.push(a);
                    self.touch();
                }
            }
        });
        self.guided(ui, Category::Background);
        card(ui, |ui| {
            title(ui, "Always left alone");
            help(ui, "Windows components, antivirus, device management and accessibility tools can never be added. Travel Mode does not pause or close any app.");
        });
    }

    /// Text field plus a list of running apps. Returns a name to add.
    fn app_input(&mut self, ui: &mut Ui, id: &str) -> Option<String> {
        let mut out = None;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.app_entry).id_salt(id).hint_text("example.exe").desired_width(200.0).margin(Margin::symmetric(8, 6)));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "App file name"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Add").clicked() || enter {
                out = Some(self.app_entry.trim().to_string());
            }
            let pick = egui::ComboBox::from_id_salt((id, "running")).selected_text("Running apps").width(180.0).show_ui(ui, |ui| {
                if self.apps.is_empty() {
                    ui.label("Looking…");
                }
                for a in &self.apps {
                    if ui.selectable_label(false, a).clicked() {
                        out = Some(a.clone());
                    }
                }
            });
            if pick.response.clicked() {
                self.list_apps();
            }
        });
        let mut a = out?;
        if a.is_empty() {
            return None;
        }
        if !a.contains('.') {
            a.push_str(".exe");
        }
        if a.contains(['\\', '/', ':']) {
            self.notice = Some(("Enter only the file name, such as example.exe.".into(), true));
            return None;
        }
        if is_protected_process(&a) {
            self.notice = Some((format!("{a} belongs to Windows, security or device management and cannot be added."), true));
            return None;
        }
        self.app_entry.clear();
        Some(a)
    }

    fn source(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            let s = match self.live.reading.on_external_power {
                Some(true) => "External power connected, source type unknown",
                Some(false) => "Running on battery",
                None => "Windows does not report the power source",
            };
            title(ui, s);
            help(ui, "Windows does not tell apps whether power comes from a wall charger, a dock or a power bank, so Travel Mode does not guess.");
            ui.add_space(8.0);
            self.portable_row(ui);
        });
        self.external_row(ui);
        self.guided(ui, Category::Power);
        ui.add_space(6.0);
        title(ui, "Power banks");
        help(ui, "Travel Mode cannot read a power bank. These figures are what you enter, and the time shown is an estimate.");
        ui.add_space(4.0);
        let battery_wh = self.live.reading.remaining_mwh.map(|m| m as f64 / 1000.0);
        let average = self.live.average_mw.map(|m| f64::from(m) / 1000.0).or_else(|| self.live.usage.profiles.get(&self.live.state.active).and_then(|o| o.average_w()));
        let (mut remove, mut changed) = (None, false);
        for (n, b) in self.config.power_banks.iter_mut().enumerate() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut b.name).char_limit(40).desired_width(220.0).margin(Margin::symmetric(8, 6)));
                    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Power bank name"));
                    changed |= r.changed();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(n);
                        }
                    });
                });
                egui::Grid::new(("bank", n)).num_columns(4).spacing(vec2(16.0, 8.0)).show(ui, |ui| {
                    ui.label("Capacity");
                    changed |= ui.add(egui::DragValue::new(&mut b.capacity_wh).range(1.0..=2000.0).max_decimals(2).suffix(" Wh")).changed();
                    ui.label("Charge now");
                    changed |= ui.add(egui::DragValue::new(&mut b.charge_percent).range(0..=100).suffix("%")).changed();
                    ui.end_row();
                    ui.label("Energy that arrives");
                    changed |= ui.add(egui::DragValue::new(&mut b.efficiency_percent).range(40..=100).suffix("%")).changed();
                    ui.label("Maximum output");
                    changed |= ui.add(egui::DragValue::new(&mut b.max_output_w).range(5..=300).suffix(" W")).changed();
                    ui.end_row();
                });
                let text = match (battery_wh, average) {
                    (Some(wh), Some(w)) if w > 0.5 => {
                        let t = |e: f64| duration_label((e / w * 60.0).min(5999.0) as u32);
                        let extra = if w > f64::from(b.max_output_w) { " You are using more than this power bank can deliver, so the battery would drain too." } else { "" };
                        format!("Estimate at {w:.1} W: {} from the battery and power bank together, {} of it from the power bank.{extra}", t(wh + b.usable_wh()), t(b.usable_wh()))
                    }
                    _ => format!("About {:.0} Wh should reach the laptop. Use it on battery for a while to see an estimate in hours.", b.usable_wh()),
                };
                help(ui, &text);
            });
        }
        if let Some(n) = remove {
            self.config.power_banks.remove(n);
            changed = true;
        }
        if ui.button("Add power bank").clicked() {
            self.config.power_banks.push(PowerBank::default());
            changed = true;
        }
        if changed {
            self.touch();
        }
    }

    fn monitoring(&mut self, ui: &mut Ui) {
        self.battery(ui);
        card(ui, |ui| {
            title(ui, "Average use");
            help(ui, "Measured on battery. A figure appears after 30 minutes in each mode. Workload, screen content, network and temperature all affect it, so compare similar days.");
            ui.add_space(4.0);
            let mut rows: Vec<(String, String)> = vec![];
            for (id, label) in [(NORMAL_ID.to_string(), "Normal".to_string()), (POWER_SAVING_ID.to_string(), "Power Saving".to_string())] {
                let v = match self.live.usage.profiles.get(&id) {
                    Some(o) => match o.average_w() {
                        Some(w) => format!("{w:.1} W over {}", duration_label((o.seconds / 60.0) as u32)),
                        None => format!("Collecting, {} so far", duration_label((o.seconds / 60.0) as u32)),
                    },
                    None => "No data yet".into(),
                };
                rows.push((label, v));
            }
            for (a, b) in rows {
                fact(ui, &a, b);
            }
        });
        let c = &mut self.config;
        let mut changed = false;
        card(ui, |ui| {
            let options: Options<u32> = [15, 30, 60, 120, 300].map(|s| (s, seconds_label(s))).into();
            changed |= row(ui, "Check the battery every", "Only while on battery. Less often uses slightly less energy but makes estimates slower to settle.", |ui| choose(ui, "sample", &mut c.sample_seconds, &options));
        });
        card(ui, |ui| {
            changed |= row(ui, "Battery reserve", "Left out of time estimates, because Windows hibernates before the battery is empty.", |ui| ui.add(egui::Slider::new(&mut c.reserve_percent, 0..=20).suffix("%")).changed());
        });
        card(ui, |ui| {
            changed |= toggle_row(ui, "Record measurements to a file", "Adds a line to samples.csv at every check, for your own comparisons. It stays on this computer.", &mut c.record_csv);
            if c.record_csv && ui.button("Open folder").clicked() {
                tm_win::open_uri(&self.paths.dir.to_string_lossy());
            }
        });
        if changed {
            self.touch();
        }
    }

    fn automation(&mut self, ui: &mut Ui) {
        help(ui, "Rules switch Power Saving on or off for you. The first matching rule wins. When none matches any more, the earlier mode returns. A mode you choose yourself stays until something changes.");
        ui.add_space(6.0);
        let mut paused = self.live.state.automation_paused;
        card(ui, |ui| {
            if toggle_row(ui, "Pause automatic switching", "Keeps your rules but ignores them.", &mut paused) {
                self.live.state.automation_paused = paused;
                self.send(Command::PauseAutomation(paused));
            }
        });
        let profiles = [(NORMAL_ID.to_string(), "Normal".to_string()), (POWER_SAVING_ID.to_string(), "Power Saving".to_string())];
        let (mut remove, mut up, mut changed) = (None, None, false);
        for (n, r) in self.config.rules.iter_mut().enumerate() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    changed |= toggle(ui, &mut r.enabled, "Rule on").changed();
                    changed |= trigger(ui, n, &mut r.trigger);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(n);
                        }
                        if n > 0 && ui.button("Move up").clicked() {
                            up = Some(n);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(52.0);
                    ui.label("Switch to");
                    changed |= choose(ui, &format!("rule-profile-{n}"), &mut r.profile, &profiles);
                });
            });
        }
        if let Some(n) = up {
            self.config.rules.swap(n, n - 1);
            changed = true;
        }
        if let Some(n) = remove {
            self.config.rules.remove(n);
            changed = true;
        }
        if primary(ui, "Add rule").clicked() {
            // Added switched off so that nothing happens while it is edited.
            self.config.rules.push(Rule { enabled: false, trigger: Trigger::OnBattery, profile: POWER_SAVING_ID.into() });
            changed = true;
        }
        if changed {
            self.touch();
        }
    }

    fn general(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            if toggle_row(ui, "Start when I sign in", "Travel Mode waits in the notification area.", &mut self.autostart) {
                if let Err(e) = tm_win::set_autostart(self.autostart) {
                    self.autostart = !self.autostart;
                    self.notice = Some((format!("Windows refused the change. {e}"), true));
                }
            }
        });
        let mut changed = false;
        let c = &mut self.config;
        card(ui, |ui| changed |= toggle_row(ui, "Restore my settings on exit", "Choosing Exit from the tray menu puts your own settings back first.", &mut c.restore_on_exit));
        card(ui, |ui| changed |= toggle_row(ui, "Notify when the mode changes", "Problems are always reported.", &mut c.notify_on_switch));
        card(ui, |ui| {
            let o = vec![(LeftClick::Menu, "Shows the menu".into()), (LeftClick::Toggle, "Switches Power Saving on or off".into()), (LeftClick::Settings, "Opens the slider panel".into())];
            changed |= row(ui, "Clicking the tray icon", "Right-click always shows the menu.", |ui| choose(ui, "click", &mut c.left_click, &o));
        });
        card(ui, |ui| {
            let o = vec![(Theme::System, "Same as Windows".into()), (Theme::Light, "Light".into()), (Theme::Dark, "Dark".into())];
            changed |= row(ui, "Appearance", "Colours of this window. The tray icon follows the taskbar.", |ui| choose(ui, "theme", &mut c.theme, &o));
        });
        card(ui, |ui| {
            changed |= toggle_row(ui, "Update automatically", "Looks for a new version on GitHub a few times a day. It installs while Travel Mode is set to Off and its windows are closed.", &mut self.config.auto_update);
            if ui.button("Check for updates now").clicked() {
                self.send(Command::Update);
                self.notice = Some(("Checking. The answer appears as a notification.".into(), false));
            }
        });
        if changed {
            self.apply_theme(ui.ctx());
            self.touch();
        }
        help(ui, &format!("Travel Mode {}. Sends no information about you or this computer.", env!("CARGO_PKG_VERSION")));
    }

    fn advanced(&mut self, ui: &mut Ui) {
        let mut changed = false;
        card(ui, |ui| {
            let c = &mut self.config;
            changed |= row(ui, "Wait between automatic switches", "Prevents rapid back and forth when a power connection is loose.", |ui| {
                ui.add(egui::Slider::new(&mut c.rule_cooldown_seconds, 10..=600).suffix(" s")).changed()
            });
        });
        card(ui, |ui| {
            title(ui, "Boost until an app closes");
            help(ui, "These apps appear in the tray under Performance boost.");
            let mut remove = None;
            for (n, a) in self.config.boost_apps.iter().enumerate() {
                ui.horizontal(|ui| {
                    name(ui, a);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(n);
                        }
                    });
                });
            }
            if let Some(n) = remove {
                self.config.boost_apps.remove(n);
                changed = true;
            }
            if let Some(a) = self.app_input(ui, "boost-app") {
                if !self.config.boost_apps.contains(&a) {
                    self.config.boost_apps.push(a);
                    changed = true;
                }
            }
        });
        card(ui, |ui| {
            row(ui, "Data folder", &self.paths.dir.to_string_lossy().into_owned(), |ui| {
                if ui.button("Open folder").clicked() {
                    tm_win::open_uri(&self.paths.dir.to_string_lossy());
                }
            });
        });
        if changed {
            self.touch();
        }
    }

    fn diagnostics(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            row(ui, "Restore original settings", "Slides to Off and retries anything still outstanding. Changes you made yourself are kept.", |ui| {
                if primary(ui, "Restore now").clicked() {
                    self.send(Command::Restore);
                }
            });
            ui.add_space(6.0);
            help(ui, "If this window or the tray icon will not open, run this from the program folder:");
            ui.label(RichText::new("travelmode.exe --restore").font(theme::medium(13.0)));
        });
        let s = &self.live.state;
        card(ui, |ui| {
            title(ui, "Changed settings and their originals");
            if s.journal.is_empty() {
                help(ui, "Nothing is changed. Your original settings are in place.");
            } else {
                egui::Grid::new("journal").num_columns(4).striped(true).spacing(vec2(18.0, 7.0)).show(ui, |ui| {
                    for h in ["Setting", "Original", "Now", "State"] {
                        name(ui, h);
                    }
                    ui.end_row();
                    for e in &s.journal {
                        let id = e.key.setting;
                        ui.label(format!("{}{}", id.def().name, scope_label(e.key.scope)));
                        ui.label(id.describe(e.original));
                        ui.label(if e.status == Status::Released { id.describe(e.original) } else { e.applied.map_or("–".into(), |v| id.describe(v)) });
                        match e.status {
                            Status::Applied => ui.label("Applied"),
                            Status::Pending => ui.label("Not confirmed"),
                            Status::Released => ui.label("Changed by you, kept"),
                            Status::Unresolved => ui.label(RichText::new("Not restored yet").color(palette(ui).alert)),
                        };
                        ui.end_row();
                    }
                });
            }
        });
        let issues: Vec<String> = s.last_report.0.iter().filter_map(|l| {
            let n = format!("{}{}", l.key.setting.def().name, scope_label(l.key.scope));
            match &l.outcome {
                Outcome::Skipped(e) => Some(format!("{n}: skipped. {e}.")),
                Outcome::Failed(e) => Some(format!("{n}: not changed. {e}.")),
                Outcome::Unresolved(e) => Some(format!("{n}: not restored. {e}.")),
                Outcome::KeptYourChange(v) => Some(format!("{n}: kept at {}, which you chose.", l.key.setting.describe(*v))),
                _ => None,
            }
        }).collect();
        if !issues.is_empty() {
            card(ui, |ui| {
                title(ui, "Notes from the last switch");
                for i in &issues {
                    help(ui, i);
                }
            });
        }
        let r = &self.live.reading;
        card(ui, |ui| {
            title(ui, "Power");
            fact(ui, "Power mode in effect", self.live.mode.clone().unwrap_or_else(unknown));
            fact(ui, "Power plan", self.live.scheme.clone().unwrap_or_else(unknown));
            fact(ui, "Energy Saver", r.energy_saver.map_or_else(unknown, |v| if v { "On" } else { "Off" }.into()));
            fact(ui, "External power", r.on_external_power.map_or_else(unknown, |v| if v { "Connected, source type unknown" } else { "Not connected" }.into()));
            let label = if r.rate_mw.is_some_and(|m| m > 0) { "Battery charging at" } else { "Battery discharging at" };
            fact(ui, label, r.rate_mw.map_or_else(unknown, |m| watts(m.unsigned_abs() as f64)));
            fact(ui, "Smoothed average", self.live.average_mw.map_or("Not enough data yet".into(), watts));
            let wh = |v: Option<u64>| v.map_or_else(unknown, |m| format!("{:.1} Wh", m as f64 / 1000.0));
            fact(ui, "Energy left", wh(r.remaining_mwh));
            fact(ui, "Capacity when full", wh(r.full_mwh));
            fact(ui, "Capacity when new", wh(r.rated_mwh));
            fact(ui, "Battery health", r.health_percent().map_or_else(unknown, |h| format!("{h:.1}% of capacity when new")));
            fact(ui, "Charge cycles", r.cycles.map_or_else(unknown, |c| c.to_string()));
            help(ui, "While charging, the rate is what flows into the battery, not what the laptop uses.");
        });
        card(ui, |ui| {
            title(ui, "What this computer supports");
            if self.capabilities.is_empty() {
                help(ui, "Checking…");
            }
            for d in CATALOG.iter().filter(|d| d.kind != Kind::Internal) {
                match self.capabilities.get(&d.id) {
                    Some(Capability::Available) => fact(ui, d.name, "Available".into()),
                    Some(Capability::Unavailable(e)) => fact(ui, d.name, e.to_string()),
                    None => {}
                }
            }
        });
    }
}

/// Icon and one short line for a setting. The full text is in the tooltip.
fn brief(d: &SettingDef) -> (Icon, &'static str) {
    use SettingId::*;
    match d.id {
        WifiPowerSaving => (Icon::Connectivity, "Lets Wi-Fi rest between transfers. Calls may lag."),
        Brightness => (Icon::Sun, "A limit never brightens a screen that is dimmer."),
        DisplayTimeout => (Icon::Clock, "When you stop using it. Films keep it on."),
        RefreshRate => (Icon::Display, "Slower is less smooth. You confirm the change."),
        ProcessorBoost => (Icon::Processor, "Short bursts of extra speed."),
        ProcessorMax => (Icon::Processor, "Caps the top speed. Heavy work takes longer."),
        ProcessorEpp => (Icon::Processor, "Higher favours battery life over speed."),
        PowerMode => (Icon::Battery, "The power mode from Windows Settings."),
        EnergySaverThreshold => (Icon::Battery, "Battery level where Windows may switch it on."),
        PcieLinkPower => (Icon::Graphics, "Lets storage and graphics connections rest."),
        ProcessorEppClass1 | ProcessorMaxClass1 => (Icon::Processor, "The same, for the faster cores."),
        ProcessorMin => (Icon::Processor, "The lowest speed allowed."),
        ProcessorCooling => (Icon::Processor, "Slow down or speed the fan up first."),
        CoreParkingMin => (Icon::Processor, "Share of cores kept awake."),
        AdaptiveBrightness => (Icon::Sun, "Needs a light sensor."),
        UsbSelectiveSuspend => (Icon::Source, "Lets idle USB devices rest."),
        SleepTimeout => (Icon::Sleep, "Idle time before sleep."),
        HibernateTimeout => (Icon::Sleep, "Idle time before switching off fully."),
        LidAction => (Icon::Sleep, "What happens when you close the lid."),
        MobileRadio => (Icon::Connectivity, "For laptops with a built-in SIM."),
        WifiRadio | BluetoothRadio | ProcessEfficiency => (Icon::Connectivity, ""),
    }
}

pub fn level_purpose(level: u8) -> &'static str {
    match level {
        1 => "Saves a little. Apps still feel quick.",
        2 => "Everyday saving.",
        3 => "For browsing and writing.",
        _ => "Saves the most. Apps feel slow.",
    }
}

fn scope_label(s: Scope) -> &'static str {
    match s {
        Scope::Battery => ", on battery",
        Scope::External => ", plugged in",
        Scope::Device => "",
    }
}

/// Editor for one setting. `None` is "Leave unchanged".
fn edit(ui: &mut Ui, d: &SettingDef, old: Option<Choice>, rates: &[u32]) -> Option<Choice> {
    let mut c = old;
    const LEAVE: &str = "Leave unchanged";
    let slider = |ui: &mut Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>| {
        ui.spacing_mut().interact_size.y = 22.0; // sets the size of the handle
        let r = ui.add(egui::Slider::new(v, range).suffix("%"));
        r.widget_info(|| WidgetInfo::labeled(Role::Slider, true, d.name));
    };
    match d.kind {
        Kind::Options(o) => {
            let mut opts: Options<Option<Choice>> = vec![(None, LEAVE.into())];
            opts.extend(o.iter().map(|(v, n)| (Some(Choice::Set(*v)), n.to_string())));
            choose(ui, d.name, &mut c, &opts);
        }
        Kind::RefreshRate => {
            let mut opts: Options<Option<Choice>> = vec![(None, LEAVE.into())];
            opts.extend(rates.iter().map(|v| (Some(Choice::Set(*v)), format!("{v} Hz"))));
            if let Some(x) = c.filter(|x| !rates.contains(&x.amount())) {
                opts.push((c, format!("{} Hz", x.amount())));
            }
            choose(ui, d.name, &mut c, &opts);
        }
        Kind::Seconds(s) => {
            let mut mode = c.map(|c| matches!(c, Choice::AtMost(_)));
            let was = mode;
            choose(ui, d.name, &mut mode, &[(None, LEAVE.into()), (Some(true), "At most".into()), (Some(false), "Exactly".into())]);
            let mut v = c.map_or(300, Choice::amount);
            if mode == Some(true) && was != Some(true) && v == 0 {
                v = 300;
            }
            if let Some(cap) = mode {
                let mut opts: Options<u32> = s.iter().filter(|x| !cap || **x > 0).map(|x| (*x, seconds_label(*x))).collect();
                if !opts.iter().any(|o| o.0 == v) {
                    opts.push((v, seconds_label(v)));
                }
                choose(ui, &format!("{}-value", d.name), &mut v, &opts);
                c = Some(if cap { Choice::AtMost(v) } else { Choice::Set(v) });
            } else {
                c = None;
            }
        }
        Kind::Percent(lo, hi, start) => {
            let mut on = c.is_some();
            choose(ui, d.name, &mut on, &[(false, LEAVE.into()), (true, "Set to".into())]);
            if on {
                let mut v = c.map_or(start, Choice::amount);
                slider(ui, &mut v, lo..=hi);
                c = Some(Choice::Set(v));
            } else {
                c = None;
            }
        }
        Kind::Brightness => {
            let mut mode = c.map(|c| match c {
                Choice::AtMost(_) => 0,
                Choice::Set(_) => 1,
                Choice::ReduceBy(_) => 2,
            });
            let was = mode;
            choose(ui, d.name, &mut mode, &[(None, LEAVE.into()), (Some(0), "At most".into()), (Some(1), "Exactly".into()), (Some(2), "Lower by".into())]);
            let mut v = c.map_or(50, Choice::amount);
            if mode != was {
                v = if mode == Some(2) { 30 } else { 50 };
            }
            c = match mode {
                Some(2) => {
                    slider(ui, &mut v, 5..=90);
                    Some(Choice::ReduceBy(v))
                }
                Some(m) => {
                    slider(ui, &mut v, 5..=100);
                    Some(if m == 0 { Choice::AtMost(v) } else { Choice::Set(v) })
                }
                None => None,
            };
        }
        Kind::Internal => {}
    }
    c
}

fn trigger(ui: &mut Ui, n: usize, t: &mut Trigger) -> bool {
    let names = ["On battery", "On external power", "Battery below", "Between times", "While an app runs", "While an app is closed", "Portable power mode is on"];
    let kind = |t: &Trigger| match t {
        Trigger::OnBattery => 0,
        Trigger::OnExternalPower => 1,
        Trigger::BatteryBelow(_) => 2,
        Trigger::Between(..) => 3,
        Trigger::AppRunning(_) => 4,
        Trigger::AppNotRunning(_) => 5,
        Trigger::PortablePower => 6,
    };
    let mut k = kind(t);
    let mut changed = choose(ui, &format!("trigger-{n}"), &mut k, &names.iter().enumerate().map(|(i, s)| (i, s.to_string())).collect::<Vec<_>>());
    if changed {
        *t = match k {
            0 => Trigger::OnBattery,
            1 => Trigger::OnExternalPower,
            2 => Trigger::BatteryBelow(30),
            3 => Trigger::Between(9 * 60, 17 * 60),
            4 => Trigger::AppRunning("example.exe".into()),
            5 => Trigger::AppNotRunning("example.exe".into()),
            _ => Trigger::PortablePower,
        };
    }
    match t {
        Trigger::BatteryBelow(p) => changed |= ui.add(egui::DragValue::new(p).range(5..=95).suffix("%")).changed(),
        Trigger::Between(a, b) => {
            for m in [a, b] {
                let r = egui::DragValue::new(m).range(0..=1439).speed(5).custom_formatter(|v, _| format!("{:02}:{:02}", v as u32 / 60, v as u32 % 60)).custom_parser(|s| {
                    let (h, m) = s.split_once(':')?;
                    Some(h.trim().parse::<f64>().ok()? * 60.0 + m.trim().parse::<f64>().ok()?)
                });
                changed |= ui.add(r).changed();
            }
        }
        Trigger::AppRunning(a) | Trigger::AppNotRunning(a) => {
            changed |= ui.add(egui::TextEdit::singleline(a).desired_width(140.0).margin(Margin::symmetric(8, 6))).changed();
        }
        _ => {}
    }
    changed
}
