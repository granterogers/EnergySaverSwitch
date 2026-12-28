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
            Icon::Overview => self.overview(ui),
            Icon::Profiles => self.profiles(ui),
            Icon::Processor => self.category(ui, Category::Processor),
            Icon::Graphics => self.graphics(ui),
            Icon::Display => self.category(ui, Category::Display),
            Icon::Connectivity => self.category(ui, Category::Connectivity),
            Icon::Apps => self.background(ui),
            Icon::Peripherals => self.category(ui, Category::Peripherals),
            Icon::Sleep => self.category(ui, Category::Sleep),
            Icon::Source => self.source(ui),
            Icon::Monitoring => self.monitoring(ui),
            Icon::Automation => self.automation(ui),
            Icon::General => self.general(ui),
            Icon::Advanced => self.advanced(ui),
            Icon::Diagnostics => self.diagnostics(ui),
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
                row(ui, "Travel Mode is not running", "Start the tray icon to switch profiles and see live figures.", |ui| {
                    if primary(ui, "Start Travel Mode").clicked() {
                        tm_win::start_tray();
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

    fn runtime(&self) -> Runtime {
        self.live.reading.runtime_from(self.live.average_mw, self.config.reserve_percent)
    }

    fn overview(&mut self, ui: &mut Ui) {
        let r = self.live.reading.clone();
        let state = self.live.state.clone();
        let boosting = state.boost.is_some();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                self.gauge(ui, r.percent);
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    let (text, muted) = (palette(ui).text, palette(ui).muted);
                    let mode = if boosting { "Performance boost".into() } else { self.config.display_name(&state.active) };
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
        let unresolved = state.unresolved();
        if unresolved > 0 {
            card(ui, |ui| {
                row(ui, &format!("{unresolved} original setting{} still to restore", if unresolved == 1 { "" } else { "s" }),
                    "Travel Mode keeps trying. Reconnect any display or adapter that was removed, or see the details.", |ui| {
                    if ui.button("Show details").clicked() {
                        self.page = Icon::Diagnostics;
                    }
                });
            });
        }
        ui.add_space(6.0);
        title(ui, "Switch profile");
        let mut options = vec![(NORMAL_ID.to_string(), "Normal Mode".to_string(), "Your own settings".to_string())];
        for p in &self.config.profiles {
            let n = p.settings.len() + p.efficient_apps.len();
            options.push((p.id.clone(), p.name.clone(), format!("{n} change{}", if n == 1 { "" } else { "s" })));
        }
        let width = ((ui.available_width() - 20.0) / 3.0).max(180.0);
        ui.horizontal_wrapped(|ui| {
            for (id, label, sub) in options {
                if self.tile(ui, width, &label, &sub, !boosting && state.active == id) {
                    self.live.state.active = id.clone(); // confirmed by the next reading
                    self.live.state.boost = None;
                    self.send(Command::Activate(id));
                }
            }
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            if boosting {
                row(ui, "Performance boost is on", "Your original settings are back for now. The profile returns when the boost ends.", |ui| {
                    if ui.button("End boost").clicked() {
                        self.send(Command::EndBoost);
                    }
                });
            } else {
                row(ui, "Performance boost", "Bring back your original settings for a while, then return to the current profile.", |ui| {
                    ui.add_enabled_ui(state.active != NORMAL_ID, |ui| {
                        egui::ComboBox::from_id_salt("boost").selected_text("Boost for…").show_ui(ui, |ui| {
                            for (m, t) in [(5, "5 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour"), (0, "Until I end it")] {
                                if ui.selectable_label(false, t).clicked() {
                                    self.send(Command::BoostMinutes(m));
                                }
                            }
                        });
                    });
                });
            }
            ui.add_space(8.0);
            self.portable_row(ui);
        });
    }

    fn portable_row(&mut self, ui: &mut Ui) {
        let mut on = self.live.state.portable;
        if toggle_row(ui, "Portable power mode", "Keep saving energy when plugged in. Use this with a power bank, which Windows treats like a wall charger.", &mut on) {
            self.live.state.portable = on;
            self.send(Command::Portable(on));
        }
    }

    fn gauge(&self, ui: &mut Ui, percent: Option<u32>) {
        let (rect, r) = ui.allocate_exact_size(vec2(124.0, 124.0), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, percent.map_or("Battery level not reported".into(), |p| format!("Battery {p}%"))));
        let p = palette(ui);
        let (c, radius) = (rect.center(), 52.0);
        ui.painter().circle_stroke(c, radius, Stroke::new(9.0, p.control));
        if let Some(v) = percent.filter(|v| *v > 0) {
            let sweep = v as f32 / 100.0 * std::f32::consts::TAU;
            let pts: Vec<_> = (0..=72).map(|i| i as f32 / 72.0 * sweep - std::f32::consts::FRAC_PI_2).map(|a| c + vec2(a.cos(), a.sin()) * radius).collect();
            for end in [pts[0], pts[72]] {
                ui.painter().circle_filled(end, 4.5, theme::ORANGE);
            }
            ui.painter().line(pts, Stroke::new(9.0, theme::ORANGE));
        }
        let text = percent.map_or("–".into(), |v| format!("{v}%"));
        ui.painter().text(c + vec2(0.0, 1.0), egui::Align2::CENTER_CENTER, text, theme::bold(27.0), p.text);
    }

    fn tile(&self, ui: &mut Ui, width: f32, label: &str, sub: &str, on: bool) -> bool {
        let (rect, r) = ui.allocate_exact_size(vec2(width, 68.0), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, label));
        let p = palette(ui);
        let fill = if r.hovered() { p.hover } else { p.control };
        ui.painter().rect_filled(rect, 9.0, fill);
        if on {
            ui.painter().rect_stroke(rect, 9.0, Stroke::new(2.5, theme::ORANGE), egui::StrokeKind::Inside);
            ui.painter().circle_filled(rect.right_top() + vec2(-20.0, 20.0), 5.0, theme::ORANGE);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), 11.0, Stroke::new(2.0, p.text), egui::StrokeKind::Middle);
        }
        let (c, m) = (p.text, p.muted);
        let text = |s: &str, font: egui::FontId, color: Color32, y: f32| {
            let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width - 50.0);
            let g = ui.fonts_mut(|f| f.layout_job(job));
            ui.painter().galley(rect.left_top() + vec2(16.0, y), g, color);
        };
        text(label, theme::bold(15.0), c, 12.0);
        text(sub, theme::medium(12.5), m, 36.0);
        r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn index(&self) -> usize {
        self.config.profiles.iter().position(|p| p.id == self.editing).unwrap_or(0)
    }

    fn profile_options(&self, normal: bool) -> Options<String> {
        let mut v: Options<String> = self.config.profiles.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        if normal {
            v.insert(0, (NORMAL_ID.into(), "Normal Mode".into()));
        }
        v
    }

    fn picker(&mut self, ui: &mut Ui) {
        let options = self.profile_options(false);
        ui.horizontal(|ui| {
            let c = palette(ui).muted;
            ui.label(RichText::new("Settings for profile").color(c));
            choose(ui, "editing", &mut self.editing, &options);
            if self.live.state.active == self.editing {
                warn(ui, "Active now");
            }
        });
        ui.add_space(6.0);
    }

    fn category(&mut self, ui: &mut Ui, category: Category) {
        self.picker(ui);
        for d in CATALOG.iter().filter(|d| d.category == category && d.kind != Kind::Internal) {
            card(ui, |ui| self.setting(ui, d));
        }
        self.guided(ui, category);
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

    fn setting(&mut self, ui: &mut Ui, d: &SettingDef) {
        let problem = match self.capabilities.get(&d.id) {
            Some(Capability::Unavailable(e)) => Some(e.to_string()),
            _ => None,
        };
        let i = self.index();
        let old = self.config.profiles[i].settings.get(&d.id).copied();
        let rates = self.rates.clone();
        // An unavailable setting can still be cleared, but not newly chosen.
        let usable = problem.is_none() || old.is_some();
        let new = row_with(ui, d.name, d.help, problem.as_deref(), |ui| {
            ui.add_enabled_ui(usable, |ui| edit(ui, d, old, &rates)).inner
        });
        if new != old {
            match new {
                Some(c) => self.config.profiles[i].settings.insert(d.id, c),
                None => self.config.profiles[i].settings.remove(&d.id),
            };
            self.touch();
        }
    }

    fn profiles(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if primary(ui, "New profile").clicked() {
                let p = Profile { id: String::new(), name: "New profile".into(), settings: Default::default(), external_power: true, efficient_apps: vec![] };
                self.add(p);
            }
            #[cfg(windows)]
            if ui.button("Import…").clicked() {
                self.import();
            }
        });
        ui.add_space(8.0);
        for i in 0..self.config.profiles.len() {
            let Some(p) = self.config.profiles.get(i).cloned() else { break };
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    if p.is_built_in() {
                        title(ui, &p.name);
                    } else {
                        let mut n = p.name.clone();
                        let r = ui.add(egui::TextEdit::singleline(&mut n).char_limit(40).font(theme::bold(16.0)).desired_width(240.0).margin(Margin::symmetric(8, 6)));
                        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Profile name"));
                        if r.changed() && !n.trim().is_empty() {
                            self.config.profiles[i].name = n;
                            self.touch();
                        }
                    }
                    if self.live.state.active == p.id {
                        warn(ui, "Active now");
                    }
                    if self.config.default_travel == p.id {
                        help(ui, "Default");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !p.is_built_in() {
                            let asking = self.confirm_delete.as_deref() == Some(&p.id);
                            if ui.button(if asking { "Confirm delete" } else { "Delete" }).clicked() {
                                if asking {
                                    self.config.delete_profile(&p.id);
                                    self.confirm_delete = None;
                                    self.save_now();
                                } else {
                                    self.confirm_delete = Some(p.id.clone());
                                }
                            }
                        }
                        #[cfg(windows)]
                        if ui.button("Export…").clicked() {
                            self.export(&p);
                        }
                        if ui.button("Duplicate").clicked() {
                            self.add(p.clone());
                        }
                        if ui.button("Edit").clicked() {
                            self.editing = p.id.clone();
                            self.page = Icon::Display;
                        }
                    });
                });
                let list: Vec<String> = CATALOG.iter().filter_map(|d| p.settings.get(&d.id).map(|c| format!("{}: {}", d.name, describe(d.id, *c)))).collect();
                if list.is_empty() && p.efficient_apps.is_empty() {
                    help(ui, "Changes nothing yet. Choose Edit to add settings.");
                }
                for l in &list {
                    help(ui, l);
                }
                if !p.efficient_apps.is_empty() {
                    help(ui, &format!("Efficiency mode for {}", p.efficient_apps.join(", ")));
                }
            });
        }
        card(ui, |ui| {
            let options = self.profile_options(false);
            let changed = row(ui, "Default Travel profile", "Used when you toggle Travel Mode before having chosen a profile.", |ui| choose(ui, "default", &mut self.config.default_travel, &options));
            if changed {
                self.touch();
            }
        });
    }

    fn add(&mut self, p: Profile) {
        match self.config.add_profile(p) {
            Ok(id) => {
                self.editing = id;
                self.save_now();
            }
            Err(e) => self.notice = Some((e, true)),
        }
    }

    #[cfg(windows)]
    fn import(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Travel Mode profile", &["json"]).pick_file() else { return };
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() < 1 << 20);
        match std::fs::read_to_string(path).ok().filter(|_| small).ok_or("The file could not be read.".into()).and_then(|t| import_profile(&t)) {
            Ok(p) => self.add(p),
            Err(e) => self.notice = Some((e, true)),
        }
    }
    #[cfg(windows)]
    fn export(&mut self, p: &Profile) {
        let Some(path) = rfd::FileDialog::new().add_filter("Travel Mode profile", &["json"]).set_file_name("Travel Mode profile.json").save_file() else { return };
        self.notice = Some(match std::fs::write(path, export_profile(p)) {
            Ok(()) => ("Profile exported.".into(), false),
            Err(e) => (format!("The profile could not be exported. {e}"), true),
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
        self.picker(ui);
        let i = self.index();
        card(ui, |ui| {
            title(ui, "Efficiency mode");
            help(ui, "While this profile is active, Windows runs these apps on efficient cores and at lower speeds. They keep working. Suits sync tools, launchers and updaters, but not apps you are waiting on.");
            ui.add_space(6.0);
            let mut remove = None;
            for (n, a) in self.config.profiles[i].efficient_apps.iter().enumerate() {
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
                self.config.profiles[i].efficient_apps.remove(n);
                self.touch();
            }
            if let Some(a) = self.app_input(ui, "eco") {
                let list = &mut self.config.profiles[i].efficient_apps;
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
        self.picker(ui);
        let i = self.index();
        card(ui, |ui| {
            let mut on = self.config.profiles[i].external_power;
            if toggle_row(ui, "Also apply when plugged in", "Windows keeps separate settings for battery and external power. When this is off, the plugged-in ones stay as they are unless portable power mode is on.", &mut on) {
                self.config.profiles[i].external_power = on;
                self.touch();
            }
        });
        for d in CATALOG.iter().filter(|d| d.category == Category::Power) {
            card(ui, |ui| self.setting(ui, d));
        }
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
        card(ui, |ui| {
            title(ui, "Average use by profile");
            help(ui, "Measured on battery. A figure appears after 30 minutes in a profile. Workload, screen content, network and temperature all affect it, so compare similar days.");
            ui.add_space(4.0);
            let mut rows: Vec<(String, String)> = vec![];
            for (id, label) in self.profile_options(true) {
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
        help(ui, "Rules switch profiles for you. The first matching rule wins. When none matches any more, the earlier profile returns. A profile you choose yourself stays until something changes.");
        ui.add_space(6.0);
        let mut paused = self.live.state.automation_paused;
        card(ui, |ui| {
            if toggle_row(ui, "Pause automatic switching", "Keeps your rules but ignores them.", &mut paused) {
                self.live.state.automation_paused = paused;
                self.send(Command::PauseAutomation(paused));
            }
        });
        let profiles = self.profile_options(true);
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
            self.config.rules.push(Rule { enabled: false, trigger: Trigger::OnBattery, profile: BALANCED_ID.into() });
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
        card(ui, |ui| changed |= toggle_row(ui, "Restore my settings on exit", "Choosing Exit from the tray menu returns to Normal Mode first.", &mut c.restore_on_exit));
        card(ui, |ui| changed |= toggle_row(ui, "Notify when the profile changes", "Problems are always reported.", &mut c.notify_on_switch));
        card(ui, |ui| {
            let o = vec![(LeftClick::Menu, "Shows the menu".into()), (LeftClick::Toggle, "Toggles Travel Mode".into()), (LeftClick::Settings, "Opens this window".into())];
            changed |= row(ui, "Clicking the tray icon", "Right-click always shows the menu.", |ui| choose(ui, "click", &mut c.left_click, &o));
        });
        card(ui, |ui| {
            let o = vec![(Theme::System, "Same as Windows".into()), (Theme::Light, "Light".into()), (Theme::Dark, "Dark".into())];
            changed |= row(ui, "Appearance", "Colours of this window. The tray icon follows the taskbar.", |ui| choose(ui, "theme", &mut c.theme, &o));
        });
        if changed {
            self.apply_theme(ui.ctx());
            self.touch();
        }
        help(ui, &format!("Travel Mode {}. Works offline and sends nothing anywhere.", env!("CARGO_PKG_VERSION")));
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
            row(ui, "Restore original settings", "Returns to Normal Mode and retries anything still outstanding. Changes you made yourself are kept.", |ui| {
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
                            Status::Unresolved => ui.label(RichText::new("Not restored yet").color(palette(ui).accent_text)),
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

fn scope_label(s: Scope) -> &'static str {
    match s {
        Scope::Battery => ", on battery",
        Scope::External => ", plugged in",
        Scope::Device => "",
    }
}

fn describe(id: SettingId, c: Choice) -> String {
    match c {
        Choice::Set(v) => id.describe(v),
        Choice::AtMost(v) => format!("at most {}", id.describe(v)),
        Choice::ReduceBy(v) => format!("{v}% lower"),
    }
}

/// Editor for one setting. `None` is "Leave unchanged".
fn edit(ui: &mut Ui, d: &SettingDef, old: Option<Choice>, rates: &[u32]) -> Option<Choice> {
    let mut c = old;
    const LEAVE: &str = "Leave unchanged";
    let slider = |ui: &mut Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>| {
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
