//! The small panel behind a click on the tray icon: pick a stop, see what it
//! changes, confirm. Nothing happens before that.
use crate::theme::{self, palette};
use crate::widgets::*;
use crate::App;
use eframe::egui::{self, vec2, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui, ViewportCommand};
use tm_core::battery::{duration_label, Runtime};
use tm_core::catalog::seconds_label;
use tm_core::command::Command;
use tm_core::config::*;
use tm_core::SettingId;

/// Differs from the tray's hidden window, which is called "Travel Mode".
pub const TITLE: &str = "Travel Mode panel";
pub const SIZE: [f32; 2] = [440.0, 560.0];

/// What a profile changes, in everyday words, strongest effect first.
fn summary(c: &Config, level: u8, has: impl Fn(SettingId) -> bool) -> Vec<String> {
    use Choice::*;
    use SettingId::*;
    let p = c.level_profile(level);
    let mut out = vec![];
    let mut add = |id: SettingId, text: Option<String>| out.extend(text.filter(|_| has(id)));
    add(WifiRadio, (p.get(&WifiRadio) == Some(&Set(0))).then(|| "Wi-Fi off".into()));
    add(BluetoothRadio, (p.get(&BluetoothRadio) == Some(&Set(0))).then(|| "Bluetooth off".into()));
    add(Brightness, p.get(&Brightness).map(|b| match b {
        AtMost(v) => format!("Screen {v}% or dimmer"),
        Set(v) => format!("Screen at {v}%"),
        ReduceBy(v) => format!("Screen {v}% dimmer"),
    }));
    add(DisplayTimeout, p.get(&DisplayTimeout).map(|t| format!("Screen off after {}", seconds_label(t.amount()))));
    add(RefreshRate, p.get(&RefreshRate).map(|r| format!("Screen at {} Hz", r.amount())));
    add(ProcessorMax, p.get(&ProcessorMax).filter(|v| v.amount() < 100).map(|v| format!("Processor limited to {}%", v.amount())));
    add(ProcessorBoost, (p.get(&ProcessorBoost) == Some(&Set(0))).then(|| "Processor boost off".into()));
    add(PowerMode, (p.get(&PowerMode) == Some(&Set(0))).then(|| "Best power efficiency".into()));
    let known = [WifiRadio, BluetoothRadio, Brightness, DisplayTimeout, RefreshRate, ProcessorMax, ProcessorBoost, PowerMode];
    let rest = p.keys().filter(|k| !known.contains(k) && has(**k)).count();
    if rest > 0 {
        out.push(format!("{rest} more"));
    }
    out
}

fn chip(ui: &mut Ui, text: &str) {
    let p = palette(ui);
    let text = ui.painter().layout_no_wrap(text.into(), theme::medium(12.5), p.text);
    let (rect, r) = ui.allocate_exact_size(text.size() + vec2(22.0, 10.0), egui::Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text.text()));
    ui.painter().rect_filled(rect, rect.height() / 2.0, p.tint);
    ui.painter().galley(rect.min + vec2(11.0, 5.5), text, p.text);
}

impl App {
    /// Sits above the clock like other Windows pop-ups.
    pub fn place_panel(ctx: &egui::Context) {
        let Some([_, _, right, bottom]) = tm_win::work_area() else { return };
        let scale = ctx.pixels_per_point();
        let at = |edge: i32, size: f32| edge as f32 / scale - size - 12.0;
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(at(right, SIZE[0]), at(bottom, SIZE[1]).max(0.0))));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        tm_win::round_corners(TITLE);
    }

    pub fn panel(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let on = self.live.state.active != NORMAL_ID;
        let current = if on { self.config.level } else { 0 };
        let mut pick = self.pick.unwrap_or(current);
        let (escape, enter) = ui.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter)));

        // The headline runs to the edges of the panel.
        let edge = ui.max_rect().expand(24.0);
        let head = egui::Rect::from_min_size(edge.min, vec2(edge.width(), 148.0));
        banner(ui, head, 0.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(head.shrink(24.0)), |ui| {
            ui.horizontal(|ui| {
                let r = self.live.reading.clone();
                self.gauge(ui, r.percent, 100.0, true);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add_space(12.0);
                    let (big, small) = match (self.runtime(), r.on_external_power) {
                        (Runtime::Estimate { minutes, .. }, _) => (duration_label(minutes), "left on battery"),
                        (_, Some(true)) => ("Plugged in".into(), "Time left shows on battery"),
                        _ if !self.loaded => ("Reading…".into(), ""),
                        _ => ("On battery".into(), "Time left shows after two minutes"),
                    };
                    ui.label(RichText::new(big).font(theme::bold(25.0)).color(Color32::WHITE));
                    ui.label(RichText::new(small).color(Color32::WHITE));
                    let now = if self.live.state.boost.is_some() { "Boost on".into() } else { format!("Now: {}", self.active_name()) };
                    let watts = r.discharge_mw().map(|m| format!("Using {:.1} W   ", f64::from(m) / 1000.0)).unwrap_or_default();
                    ui.label(RichText::new(format!("{watts}{now}")).font(theme::medium(13.0)).color(Color32::from_rgb(0xE4, 0xF0, 0xFF)));
                });
            });
        });
        ui.add_space(38.0);
        let mut names = vec!["Off"];
        names.extend(LEVELS);
        if let Some(v) = stops(ui, "Power saving", pick as usize, &names) {
            pick = v as u8;
            self.pick = Some(pick);
        }
        ui.add_space(6.0);
        Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).shadow(p.shadow).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(150.0);
            if pick == 0 {
                title(ui, "Off");
                help(ui, "Everything goes back to your own settings, including Wi-Fi, Bluetooth and brightness.");
            } else {
                title(ui, level_name(pick));
                help(ui, crate::pages::level_purpose(pick));
                ui.add_space(8.0);
                let list = summary(&self.config, pick, |id| !matches!(self.capabilities.get(&id), Some(Capability::Unavailable(_))));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for t in &list {
                        chip(ui, t);
                    }
                });
            }
        });
        ui.add_space(14.0);
        if let Some((text, _)) = &self.notice {
            warn(ui, text);
        }
        let changed = pick != current || self.live.state.boost.is_some();
        let mut confirm = false;
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.horizontal(|ui| {
                let half = vec2((ui.available_width() - 10.0) / 2.0, 42.0);
                if ui.add_sized(half, egui::Button::new("Edit profiles").corner_radius(CornerRadius::same(8))).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("profiles").arg(pick.max(1).to_string()).spawn();
                    }
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.add_enabled_ui(changed && self.loaded, |ui| {
                    confirm = primary_sized(ui, "Confirm", half).clicked() || (enter && changed && self.loaded);
                });
            });
        });
        if confirm {
            self.confirm(pick, ui.ctx());
        }
        // Closes like other pop-ups once something else is clicked.
        // Only a real change of focus counts: a window that is still opening
        // has none yet.
        let (gained, lost) = ui.input(|i| {
            let has = |v| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(f) if *f == v));
            (has(true), has(false))
        });
        self.had_focus |= gained;
        if escape || (self.had_focus && lost && !gained) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn confirm(&mut self, pick: u8, ctx: &egui::Context) {
        let mode = if pick == 0 { NORMAL_ID } else { POWER_SAVING_ID };
        if pick > 0 {
            // The configuration window may have saved since this opened.
            if let Ok(c) = Config::load(&self.paths.config()) {
                self.config = c;
            }
            self.config.set_level(pick);
            if let Err(e) = self.config.save(&self.paths.config()) {
                self.notice = Some((format!("Your choice could not be saved. {e}"), true));
                return;
            }
        }
        // Reload first, so the tray switches with the settings just saved.
        let sent = (pick == 0 || tm_win::send_command(&Command::Reload)) && tm_win::send_command(&Command::Activate(mode.into()));
        if sent || tm_win::is_simulated() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.notice = Some(("The tray icon is not responding, so nothing changed.".into(), true));
        }
    }
}
