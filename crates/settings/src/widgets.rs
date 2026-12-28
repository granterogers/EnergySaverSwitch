//! Shared building blocks.
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Role, WidgetInfo};

/// A page section on a rounded card.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    let r = Frame::new().fill(p.card).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(20, 16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    ui.add_space(6.0);
    r.inner
}

pub fn title(ui: &mut Ui, text: &str) {
    let c = palette(ui).text;
    ui.label(RichText::new(text).font(bold(16.0)).color(c));
}
pub fn name(ui: &mut Ui, text: &str) {
    let c = palette(ui).text;
    ui.label(RichText::new(text).font(medium(14.0)).color(c));
}
pub fn help(ui: &mut Ui, text: &str) {
    let c = palette(ui).muted;
    ui.label(RichText::new(text).small().color(c));
}
pub fn warn(ui: &mut Ui, text: &str) {
    let c = palette(ui).accent_text;
    ui.label(RichText::new(text).font(medium(12.5)).color(c));
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).font(bold(14.0)).color(Color32::WHITE)).fill(ORANGE).corner_radius(CornerRadius::same(6)))
}

/// Explanation on the left, control on the right.
pub fn row<R>(ui: &mut Ui, label: &str, text: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    row_with(ui, label, text, None, control)
}
pub fn row_with<R>(ui: &mut Ui, label: &str, text: &str, problem: Option<&str>, control: impl FnOnce(&mut Ui) -> R) -> R {
    const CONTROL: f32 = 260.0;
    ui.horizontal_top(|ui| {
        let left = (ui.available_width() - CONTROL - 24.0).max(200.0);
        ui.allocate_ui_with_layout(vec2(left, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(left);
            ui.spacing_mut().item_spacing.y = 2.0;
            name(ui, label);
            help(ui, text);
            if let Some(p) = problem {
                warn(ui, p);
            }
        });
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), control).inner
    })
    .inner
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));
    if ui.is_rect_visible(rect) {
        let p = palette(ui);
        let t = ui.ctx().animate_bool_responsive(r.id, *on);
        let off = p.muted.gamma_multiply(0.7);
        ui.painter().rect_filled(rect, 12.0, off.lerp_to_gamma(ORANGE, t));
        let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
        ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
        if r.has_focus() {
            ui.painter().rect_stroke(rect.expand(3.0), 15.0, Stroke::new(2.0, p.text), egui::StrokeKind::Middle);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn toggle_row(ui: &mut Ui, label: &str, text: &str, on: &mut bool) -> bool {
    row(ui, label, text, |ui| toggle(ui, on, label).changed())
}

/// Compact row for a switch, using the full width for its text.
pub fn switch_row(ui: &mut Ui, label: &str, text: &str, on: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let split = rect.right() - 60.0;
    let words = Rect::from_min_max(rect.min, pos2(split, rect.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(words), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        name(ui, label);
        help(ui, text);
    });
    let side = Rect::from_min_max(pos2(split, rect.top()), rect.max);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(side).layout(layout), |ui| toggle(ui, on, label).changed()).inner
}

/// Drop-down whose entries are values.
pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, String)]) -> bool {
    let mut changed = false;
    let current = options.iter().find(|o| o.0 == *value).map_or("Choose", |o| o.1.as_str());
    egui::ComboBox::from_id_salt(id).selected_text(current).truncate().show_ui(ui, |ui| {
        for (v, text) in options {
            changed |= ui.selectable_value(value, v.clone(), text).changed();
        }
    });
    changed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Profiles,
    Processor,
    Graphics,
    Display,
    Connectivity,
    Apps,
    Peripherals,
    Sleep,
    Source,
    Monitoring,
    Automation,
    General,
    Advanced,
    Diagnostics,
}

/// Line icons on a 24-unit grid with one stroke weight and rounded joints.
pub fn icon(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width() / 24.0;
    let stroke = Stroke::new(1.5 * s.max(0.8), color);
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let paint = ui.painter();
    let line = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|p| at(p.0, p.1)).collect();
        for p in &v {
            paint.circle_filled(*p, stroke.width / 2.0, color);
        }
        paint.line(v, stroke);
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        paint.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), r * s, stroke, egui::StrokeKind::Middle);
    };
    let ring = |x: f32, y: f32, r: f32| {
        paint.circle_stroke(at(x, y), r * s, stroke);
    };
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let v = (0..=16).map(|i| egui::lerp(from..=to, i as f32 / 16.0).to_radians()).map(|a| at(x + r * a.cos(), y + r * a.sin())).collect();
        paint.line(v, stroke);
    };
    match icon {
        Icon::Overview => {
            line(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)]);
            line(&[(6.0, 9.8), (6.0, 20.0), (18.0, 20.0), (18.0, 9.8)]);
        }
        Icon::Profiles => {
            boxed(4.0, 4.0, 20.0, 10.0, 2.0);
            boxed(4.0, 14.0, 20.0, 20.0, 2.0);
        }
        Icon::Processor => {
            boxed(6.0, 6.0, 18.0, 18.0, 2.0);
            boxed(10.0, 10.0, 14.0, 14.0, 1.0);
            for v in [9.0, 15.0] {
                line(&[(v, 3.0), (v, 6.0)]);
                line(&[(v, 18.0), (v, 21.0)]);
                line(&[(3.0, v), (6.0, v)]);
                line(&[(18.0, v), (21.0, v)]);
            }
        }
        Icon::Graphics => {
            boxed(3.0, 6.0, 21.0, 17.0, 2.0);
            ring(12.0, 11.5, 3.0);
            line(&[(6.0, 17.0), (6.0, 20.0)]);
        }
        Icon::Display => {
            boxed(3.0, 4.0, 21.0, 16.0, 2.0);
            line(&[(12.0, 16.0), (12.0, 20.0)]);
            line(&[(8.0, 20.0), (16.0, 20.0)]);
        }
        Icon::Connectivity => {
            for r in [5.0, 9.5, 14.0] {
                arc(12.0, 19.0, r, -135.0, -45.0);
            }
            paint.circle_filled(at(12.0, 19.0), 1.4 * s, color);
        }
        Icon::Apps => {
            for (x, y) in [(4.0, 4.0), (13.5, 4.0), (4.0, 13.5), (13.5, 13.5)] {
                boxed(x, y, x + 6.5, y + 6.5, 1.5);
            }
        }
        Icon::Peripherals => {
            boxed(7.0, 3.0, 17.0, 21.0, 5.0);
            line(&[(12.0, 7.0), (12.0, 10.0)]);
        }
        Icon::Sleep => {
            arc(11.0, 13.0, 8.0, 0.0, 270.0);
            line(&[(11.0, 5.0), (10.6, 9.5), (13.8, 13.2), (19.0, 13.0)]);
        }
        Icon::Source => {
            boxed(6.0, 10.0, 18.0, 17.0, 2.0);
            line(&[(9.0, 5.0), (9.0, 10.0)]);
            line(&[(15.0, 5.0), (15.0, 10.0)]);
            line(&[(12.0, 17.0), (12.0, 21.0)]);
        }
        Icon::Monitoring => line(&[(3.0, 13.0), (7.5, 13.0), (10.0, 6.0), (14.0, 19.0), (16.5, 13.0), (21.0, 13.0)]),
        Icon::Automation => {
            ring(12.0, 12.0, 8.5);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::General => {
            for (y, x) in [(6.0, 15.0), (12.0, 8.0), (18.0, 14.0)] {
                line(&[(4.0, y), (x - 2.2, y)]);
                line(&[(x + 2.2, y), (20.0, y)]);
                ring(x, y, 2.2);
            }
        }
        Icon::Advanced => {
            line(&[(8.0, 6.0), (3.0, 12.0), (8.0, 18.0)]);
            line(&[(16.0, 6.0), (21.0, 12.0), (16.0, 18.0)]);
        }
        Icon::Diagnostics => {
            ring(10.5, 10.5, 6.5);
            line(&[(15.3, 15.3), (20.5, 20.5)]);
        }
    }
}

/// Slider with named stops. Returns the new stop once the user lets go, so
/// dragging across does not apply every stop on the way.
pub fn stops(ui: &mut Ui, label: &str, value: usize, names: &[&str]) -> Option<usize> {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::click_and_drag());
    let last = names.len() - 1;
    let (left, right, y) = (rect.left() + 30.0, rect.right() - 30.0, rect.top() + 26.0);
    let x = |i: f32| egui::lerp(left..=right, i / last as f32);
    let near = |p: Pos2| ((p.x - left) / (right - left) * last as f32).clamp(0.0, last as f32);

    let mut chosen = None;
    if r.clicked() || r.drag_stopped() {
        r.request_focus();
        chosen = r.interact_pointer_pos().map(|p| near(p).round() as usize);
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let step = ui.input(|i| {
            i.num_presses(egui::Key::ArrowRight) as i64 - i.num_presses(egui::Key::ArrowLeft) as i64
        });
        if step != 0 {
            chosen = Some((value as i64 + step).clamp(0, last as i64) as usize);
        }
    }
    r.widget_info(|| {
        let mut w = WidgetInfo::slider(ui.is_enabled(), value as f64, label);
        w.current_text_value = Some(names[value].to_string());
        w
    });

    let p = palette(ui);
    let at = match r.interact_pointer_pos().filter(|_| r.dragged()) {
        Some(p) => near(p),
        None => ui.ctx().animate_value_with_time(r.id, chosen.unwrap_or(value) as f32, 0.12),
    };
    let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a - 6.0, y - 6.0), pos2(b + 6.0, y + 6.0));
    ui.painter().rect_filled(bar(left, right), 6.0, p.control);
    if at > 0.01 {
        ui.painter().rect_filled(bar(left, x(at)), 6.0, ORANGE);
    }
    for (i, n) in names.iter().enumerate() {
        let c = pos2(x(i as f32), y);
        let passed = i as f32 <= at && at > 0.01;
        ui.painter().circle_filled(c, 3.0, if passed { Color32::WHITE } else { p.muted });
        let on = at.round() as usize == i;
        let (font, color) = if on { (bold(14.0), p.text) } else { (medium(13.0), p.muted) };
        ui.painter().text(pos2(c.x, y + 38.0), egui::Align2::CENTER_CENTER, n, font, color);
    }
    let c = pos2(x(at), y);
    ui.painter().circle_filled(c, 15.0, if at > 0.5 { ORANGE } else { p.muted });
    ui.painter().circle_filled(c, 6.0, Color32::WHITE);
    if r.has_focus() {
        ui.painter().circle_stroke(c, 18.0, Stroke::new(2.0, p.text));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand);
    chosen.filter(|c| *c != value)
}
