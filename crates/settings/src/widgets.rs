//! Hand-drawn controls.
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

/// Rectangle filled with a diagonal blend.
pub fn gradient(paint: &egui::Painter, rect: Rect, radius: f32, from: Color32, to: Color32) {
    let color = |p: Pos2| from.lerp_to_gamma(to, (((p.x - rect.left()) / rect.width() + (p.y - rect.top()) / rect.height()) / 2.0).clamp(0.0, 1.0));
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.center(), color(rect.center()));
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let corners = [(rect.right() - r, rect.bottom() - r), (rect.left() + r, rect.bottom() - r), (rect.left() + r, rect.top() + r), (rect.right() - r, rect.top() + r)];
    for (c, (cx, cy)) in corners.into_iter().enumerate() {
        for k in 0..=10 {
            let a = (c as f32 + k as f32 / 10.0) * FRAC_PI_2;
            let at = |d: f32| pos2(cx + (r + d) * a.cos(), cy + (r + d) * a.sin());
            m.colored_vertex(at(-0.5), color(at(0.0)));
            m.colored_vertex(at(0.5), Color32::TRANSPARENT); // soft edge
        }
    }
    let n = 44;
    for k in 0..n {
        let (a, b) = (1 + 2 * k, 1 + 2 * ((k + 1) % n));
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(b, a + 1, b + 1);
    }
    paint.add(m);
}

/// Light that fades out from a point.
pub fn glow(paint: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(center, color);
    for k in 0..48u32 {
        let a = k as f32 / 48.0 * TAU;
        m.colored_vertex(center + vec2(a.cos(), a.sin()) * radius, Color32::TRANSPARENT);
        m.add_triangle(0, 1 + k, 1 + (k + 1) % 48);
    }
    paint.add(m);
}

/// The main switch. `t` is how far it has travelled, from 0 to 1.
pub fn switch(ui: &mut Ui, rect: Rect, on: bool, t: f32) -> Response {
    let p = palette(ui);
    let r = ui.interact(rect, egui::Id::unique("switch"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), on, "Power saving"));
    let radius = rect.height() / 2.0;
    let off = p.muted.gamma_multiply(if r.hovered() { 0.75 } else { 0.6 });
    ui.painter().rect_filled(rect, radius, off.lerp_to_gamma(Color32::WHITE, t));
    let c = pos2(egui::lerp(rect.left() + radius..=rect.right() - radius, t), rect.center().y);
    ui.painter().circle_filled(c, radius - 4.0, Color32::WHITE.lerp_to_gamma(p.accent, t));
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(4.0), radius + 4.0, Stroke::new(2.0, p.text.lerp_to_gamma(Color32::WHITE, t)), StrokeKind::Middle);
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// The gear, which turns as the settings roll up.
pub fn gear(ui: &mut Ui, rect: Rect, open: bool, turn: f32, color: Color32) -> Response {
    let r = ui.interact(rect, egui::Id::unique("gear"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, "Settings"));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 9.0, color.gamma_multiply(0.16));
    }
    let (c, stroke) = (rect.center(), Stroke::new(1.6, color));
    ui.painter().circle_stroke(c, 3.2, stroke);
    ui.painter().circle_stroke(c, 7.0, stroke);
    for k in 0..8 {
        let a = k as f32 * FRAC_PI_4 + turn * FRAC_PI_2;
        let d = vec2(a.cos(), a.sin());
        ui.painter().line_segment([c + d * 7.0, c + d * 10.0], Stroke::new(2.6, color));
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Height of a row.
pub const ROW: f32 = 30.0;

/// A full-width row with a tick box, a name and a short detail at the end.
pub fn tick_row(ui: &mut Ui, label: &str, detail: &str, on: &mut bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *on, label));
    let p = palette(ui);
    if r.hovered() && enabled {
        ui.painter().rect_filled(rect, 8.0, p.hover.gamma_multiply(0.5));
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(19.0, 0.0), vec2(18.0, 18.0));
    if *on && enabled {
        gradient(ui.painter(), square, 5.0, p.accent, p.accent2);
        let c = square.center();
        ui.painter().line(vec![c + vec2(-4.5, 0.3), c + vec2(-1.3, 3.6), c + vec2(4.8, -3.4)], Stroke::new(2.0, Color32::WHITE));
    } else {
        ui.painter().rect_stroke(square, 5.0, Stroke::new(1.5, p.muted.gamma_multiply(if enabled { 0.8 } else { 0.4 })), StrokeKind::Inside);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 8.0, Stroke::new(2.0, p.accent_text), StrokeKind::Middle);
    }
    let color = if enabled { p.text } else { p.muted };
    ui.painter().text(rect.left_center() + vec2(37.0, 0.0), egui::Align2::LEFT_CENTER, label, medium(13.0), color);
    ui.painter().text(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, detail, FontId::proportional(12.0), p.muted);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn text_button(ui: &mut Ui, label: &str) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let p = palette(ui);
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 8.0, p.hover.gamma_multiply(0.5));
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, medium(12.5), p.accent_text);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// The one button that does something.
pub fn main_button(ui: &mut Ui, rect: Rect, label: &str) -> Response {
    let r = ui.interact(rect, egui::Id::unique("main button"), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let p = palette(ui);
    let fade = if enabled { 1.0 } else { 0.35 };
    gradient(ui.painter(), rect, 9.0, p.accent.gamma_multiply(fade), p.accent2.gamma_multiply(fade));
    if enabled && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, 9.0, Color32::from_white_alpha(28));
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, medium(13.0), Color32::WHITE);
    r.on_hover_cursor(CursorIcon::PointingHand)
}
