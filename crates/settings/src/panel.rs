//! The small panel behind a click on the tray icon: a slider, tick boxes for
//! the chosen stop, and Confirm. Nothing happens before that.
use crate::theme::{self, palette};
use crate::widgets::*;
use crate::App;
use eframe::egui::{self, vec2, RichText, Ui, ViewportCommand};
use tm_core::battery::{duration_label, Runtime};
use tm_core::catalog::seconds_label;
use tm_core::command::Command;
use tm_core::config::*;
use tm_core::SettingId;

pub use tm_core::command::PANEL_TITLE as TITLE;
pub const SIZE: [f32; 2] = [420.0, 476.0];

/// The amount behind a tick box, where there is one worth knowing.
fn detail(c: &Config, level: u8, tick: &Tick) -> String {
    let p = c.level_profile(level);
    match (tick.ids[0], p.get(&tick.ids[0])) {
        (SettingId::Brightness, Some(Choice::ReduceBy(v))) => format!("by {v}%"),
        (SettingId::Brightness, Some(v)) => format!("to {}%", v.amount()),
        (SettingId::DisplayTimeout, Some(v)) => format!("after {}", seconds_label(v.amount())),
        _ => String::new(),
    }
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
        let current = if self.live.state.active != NORMAL_ID { self.config.level } else { 0 };
        let mut pick = self.pick.unwrap_or(current);
        let (escape, enter) = ui.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Enter)));

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new("Power saving").font(theme::bold(20.0)).color(p.text));
                let r = &self.live.reading;
                let left = match self.runtime() {
                    Runtime::Estimate { minutes, .. } => format!(", {} left", duration_label(minutes)),
                    _ if r.on_external_power == Some(true) => ", plugged in".into(),
                    _ => String::new(),
                };
                help(ui, &r.percent.map(|v| format!("{v}% battery{left}")).unwrap_or_else(|| " ".into()));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (rect, r) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Advanced settings"));
                if r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 8.0, p.hover);
                }
                icon(ui, rect.shrink(7.0), Icon::Cog, p.muted);
                if r.on_hover_text("Advanced settings").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("profiles").arg(pick.max(1).to_string()).spawn();
                    }
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
        ui.add_space(8.0);
        let mut names = vec!["Off"];
        names.extend(LEVELS);
        if let Some(v) = stops(ui, "Power saving", pick as usize, &names) {
            pick = v as u8;
            self.pick = Some(pick);
        }
        ui.add_space(4.0);
        // Ticks apply to the chosen stop and are saved by Confirm.
        let mut shown = self.config.clone();
        self.apply_ticks(&mut shown);
        let area = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 38.0 * TICKS.len() as f32));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.set_min_size(area.size());
            ui.spacing_mut().item_spacing.y = 0.0;
            if pick == 0 {
                ui.add_space(20.0);
                name(ui, "Everything goes back to how you had it.");
                ui.add_space(4.0);
                help(ui, "Wi-Fi, Bluetooth, brightness and speed all return to your own settings.");
                return;
            }
            for (i, t) in TICKS.iter().enumerate() {
                let missing = t.ids.iter().all(|id| matches!(self.capabilities.get(id), Some(Capability::Unavailable(_))));
                let mut on = shown.is_ticked(pick, t);
                let text = if missing { "not available".into() } else { detail(&shown, pick, t) };
                if ui.add_enabled_ui(!missing, |ui| tick_row(ui, t.label, &text, &mut on)).inner {
                    self.ticks.insert((pick, i), on);
                }
            }
        });
        if let Some((text, _)) = &self.notice {
            warn(ui, text);
        }
        let ready = self.loaded && (pick != current || !self.ticks.is_empty() || self.live.state.boost.is_some());
        let mut confirm = false;
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_enabled_ui(ready, |ui| {
                let size = vec2(ui.available_width(), 42.0);
                confirm = primary_sized(ui, "Confirm", size).clicked() || (enter && ready);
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

    fn apply_ticks(&self, c: &mut Config) {
        for ((level, i), on) in &self.ticks {
            c.set_tick(*level, &TICKS[*i], *on);
        }
    }

    fn confirm(&mut self, pick: u8, ctx: &egui::Context) {
        let save = pick > 0 || !self.ticks.is_empty();
        if save {
            // The advanced window may have saved since this opened.
            let mut c = Config::load(&self.paths.config()).unwrap_or_else(|_| self.config.clone());
            self.apply_ticks(&mut c);
            if pick > 0 {
                c.set_level(pick);
            }
            if let Err(e) = c.save(&self.paths.config()) {
                self.notice = Some((format!("Your choice could not be saved. {e}"), true));
                return;
            }
            self.config = c;
            self.ticks.clear();
        }
        let reload = || !save || tm_win::send_command(&Command::Reload);
        let sent = if pick == 0 {
            // Off first, so edits are not applied on the way.
            tm_win::send_command(&Command::Activate(NORMAL_ID.into())) && reload()
        } else {
            reload() && tm_win::send_command(&Command::Activate(POWER_SAVING_ID.into()))
        };
        if sent || tm_win::is_simulated() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.notice = Some(("The tray icon is not responding, so nothing changed.".into(), true));
        }
    }
}
