//! Shared building blocks.
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Role, WidgetInfo};

/// Rounded rectangle filled with a diagonal blend.
pub fn gradient(paint: &egui::Painter, rect: Rect, radius: f32, from: Color32, to: Color32) {
    let color = |p: Pos2| from.lerp_to_gamma(to, (((p.x - rect.left()) / rect.width() + (p.y - rect.top()) / rect.height()) / 2.0).clamp(0.0, 1.0));
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.center(), color(rect.center()));
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let corners = [(rect.right() - r, rect.bottom() - r), (rect.left() + r, rect.bottom() - r), (rect.left() + r, rect.top() + r), (rect.right() - r, rect.top() + r)];
    for (c, (cx, cy)) in corners.into_iter().enumerate() {
        for k in 0..=10 {
            let a = (c as f32 + k as f32 / 10.0) * std::f32::consts::FRAC_PI_2;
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
        let a = k as f32 / 48.0 * std::f32::consts::TAU;
        m.colored_vertex(center + vec2(a.cos(), a.sin()) * radius, Color32::TRANSPARENT);
        m.add_triangle(0, 1 + k, 1 + (k + 1) % 48);
    }
    paint.add(m);
}

/// Blue banner with a highlight, the backdrop for headline information.
pub fn banner(ui: &Ui, rect: Rect, radius: f32) {
    let p = palette(ui);
    gradient(ui.painter(), rect, radius, p.accent, p.accent2);
    let clip = ui.painter().with_clip_rect(rect.shrink(1.0));
    let size = rect.height() * 1.1;
    glow(&clip, pos2(rect.right() - size * 0.75, rect.top() + size * 0.15), size, Color32::from_white_alpha(34));
}

/// A page section on a rounded card.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    let r = Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).shadow(p.shadow).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    ui.add_space(2.0);
    r.inner
}

/// Small blue tile that holds an icon at the start of a row.
fn tile(ui: &Ui, rect: Rect, ic: Icon) {
    let p = palette(ui);
    let color = if ui.is_enabled() { p.accent_text } else { p.muted };
    ui.painter().rect_filled(rect, 9.0, p.tint);
    icon(ui, Rect::from_center_size(rect.center(), vec2(20.0, 20.0)), ic, color);
}

/// One setting on its own card: icon, name, a short line, and the control.
pub fn setting_card<R>(ui: &mut Ui, ic: Icon, label: &str, text: &str, more: &str, problem: Option<&str>, control: impl FnOnce(&mut Ui) -> R) -> R {
    card(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        tile(ui, Rect::from_center_size(rect.left_center() + vec2(19.0, 0.0), vec2(38.0, 38.0)), ic);
        let words = Rect::from_min_max(rect.min + vec2(54.0, 1.0), pos2(rect.right() - 60.0, rect.bottom()));
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(words), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            name(ui, label);
            help(ui, problem.unwrap_or(text));
        });
        if !more.is_empty() {
            r.response.on_hover_text(more);
        }
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), control).inner
    })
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
    let c = palette(ui).alert;
    ui.label(RichText::new(text).font(medium(12.5)).color(c));
}

/// The main action on a surface.
pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let width = ui.painter().layout_no_wrap(text.into(), bold(14.0), Color32::WHITE).size().x;
    primary_sized(ui, text, vec2(width + 32.0, 34.0))
}
pub fn primary_sized(ui: &mut Ui, text: &str, size: egui::Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let p = palette(ui);
    if ui.is_enabled() {
        let lift = if r.hovered() { 0.12 } else { 0.0 };
        gradient(ui.painter(), rect, 8.0, p.accent.lerp_to_gamma(Color32::WHITE, lift), p.accent2.lerp_to_gamma(Color32::WHITE, lift));
    } else {
        ui.painter().rect_filled(rect, 8.0, p.control);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 10.0, Stroke::new(2.0, p.text), egui::StrokeKind::Middle);
    }
    let color = if ui.is_enabled() { Color32::WHITE } else { p.muted };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, bold(14.0), color);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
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
        ui.painter().rect_filled(rect, 12.0, off.lerp_to_gamma(p.accent, t));
        let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
        ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
        if r.has_focus() {
            ui.painter().rect_stroke(rect.expand(3.0), 15.0, Stroke::new(2.0, p.text), egui::StrokeKind::Middle);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A full-width row with a tick box, a name and a short detail at the end.
pub fn tick_row(ui: &mut Ui, label: &str, detail: &str, on: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *on, label));
    let p = palette(ui);
    if r.hovered() && enabled {
        ui.painter().rect_filled(rect, 8.0, p.hover.gamma_multiply(0.5));
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), vec2(20.0, 20.0));
    if *on && enabled {
        gradient(ui.painter(), square, 5.0, p.accent, p.accent2);
        let c = square.center();
        ui.painter().line(vec![c + vec2(-4.5, 0.3), c + vec2(-1.3, 3.6), c + vec2(4.8, -3.4)], Stroke::new(2.0, Color32::WHITE));
    } else {
        ui.painter().rect_stroke(square, 5.0, Stroke::new(1.5, p.muted.gamma_multiply(if enabled { 0.8 } else { 0.4 })), egui::StrokeKind::Inside);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 8.0, Stroke::new(2.0, p.accent_text), egui::StrokeKind::Middle);
    }
    let color = if enabled { p.text } else { p.muted };
    ui.painter().text(rect.left_center() + vec2(42.0, 0.0), egui::Align2::LEFT_CENTER, label, medium(14.0), color);
    ui.painter().text(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, detail, egui::FontId::proportional(12.5), p.muted);
    let clicked = r.clicked();
    r.on_hover_cursor(egui::CursorIcon::PointingHand);
    clicked
}

pub fn toggle_row(ui: &mut Ui, label: &str, text: &str, on: &mut bool) -> bool {
    row(ui, label, text, |ui| toggle(ui, on, label).changed())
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
    Cog,
    Processor,
    Display,
    Connectivity,
    Bluetooth,
    Sleep,
    Battery,
    Clock,
    Sun,
    Profiles,
    Graphics,
    Apps,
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
        Icon::Cog => {
            ring(12.0, 12.0, 3.2);
            ring(12.0, 12.0, 7.0);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                line(&[(12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin()), (12.0 + 9.8 * a.cos(), 12.0 + 9.8 * a.sin())]);
            }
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
        Icon::Sleep => {
            arc(11.0, 13.0, 8.0, 0.0, 270.0);
            line(&[(11.0, 5.0), (10.6, 9.5), (13.8, 13.2), (19.0, 13.0)]);
        }
        Icon::Bluetooth => line(&[(7.0, 8.0), (17.0, 16.0), (12.0, 20.5), (12.0, 3.5), (17.0, 8.0), (7.0, 16.0)]),
        Icon::Battery => {
            boxed(3.0, 7.0, 19.0, 17.0, 2.5);
            line(&[(21.5, 10.5), (21.5, 13.5)]);
            line(&[(7.0, 10.5), (7.0, 13.5)]);
            line(&[(11.0, 10.5), (11.0, 13.5)]);
        }
        Icon::Clock => {
            ring(12.0, 12.0, 8.5);
            line(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
        }
        Icon::Sun => {
            ring(12.0, 12.0, 4.0);
            for k in 0..8 {
                let (y, x) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                line(&[(12.0 + 7.0 * x, 12.0 + 7.0 * y), (12.0 + 9.2 * x, 12.0 + 9.2 * y)]);
            }
        }
        Icon::Profiles => {
            boxed(4.0, 4.0, 20.0, 10.0, 2.0);
            boxed(4.0, 14.0, 20.0, 20.0, 2.0);
        }
        Icon::Graphics => {
            boxed(3.0, 6.0, 21.0, 17.0, 2.0);
            ring(12.0, 11.5, 3.0);
            line(&[(6.0, 17.0), (6.0, 20.0)]);
        }
        Icon::Apps => {
            for (x, y) in [(4.0, 4.0), (13.5, 4.0), (4.0, 13.5), (13.5, 13.5)] {
                boxed(x, y, x + 6.5, y + 6.5, 1.5);
            }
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
    let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a - 5.0, y - 5.0), pos2(b + 5.0, y + 5.0));
    ui.painter().rect_filled(bar(left, right), 5.0, p.control);
    ui.painter().rect_stroke(bar(left, right), 5.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    if at > 0.01 {
        gradient(ui.painter(), bar(left, x(at)), 5.0, p.accent2, p.accent);
    }
    for (i, n) in names.iter().enumerate() {
        let c = pos2(x(i as f32), y);
        let passed = i as f32 <= at && at > 0.01;
        ui.painter().circle_filled(c, 2.5, if passed { Color32::WHITE } else { p.muted });
        let on = at.round() as usize == i;
        let (font, color) = if on { (bold(14.0), p.accent_text) } else { (medium(13.0), p.muted) };
        ui.painter().text(pos2(c.x, y + 34.0), egui::Align2::CENTER_CENTER, n, font, color);
    }
    let c = pos2(x(at), y);
    if at > 0.5 {
        glow(ui.painter(), c, 34.0, p.accent.gamma_multiply(0.55));
    }
    ui.painter().circle_filled(c + vec2(0.0, 1.5), 14.0, Color32::from_black_alpha(50));
    ui.painter().circle_filled(c, 13.0, Color32::WHITE);
    ui.painter().circle_filled(c, if r.dragged() || r.hovered() { 8.5 } else { 7.0 }, if at > 0.5 { p.accent } else { Color32::from_rgb(0x8A, 0x97, 0xB0) });
    if r.has_focus() {
        ui.painter().circle_stroke(c, 16.5, Stroke::new(2.0, p.accent_text));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand);
    chosen.filter(|c| *c != value)
}

/// Equal-width tabs. Returns a newly chosen one.
pub fn tabs(ui: &mut Ui, names: &[&str], current: usize) -> Option<usize> {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, p.control);
    ui.painter().rect_stroke(rect, 10.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let width = rect.width() / names.len() as f32;
    let mut chosen = None;
    for (i, n) in names.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(width * i as f32, 0.0), vec2(width, rect.height())).shrink(4.0);
        let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
        let on = i == current;
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *n));
        if on {
            gradient(ui.painter(), r, 7.0, p.accent, p.accent2);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7.0, p.hover);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 7.0, Stroke::new(2.0, p.text), egui::StrokeKind::Middle);
        }
        let (font, color) = if on { (bold(14.0), Color32::WHITE) } else { (medium(14.0), p.text) };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, font, color);
        if resp.clicked() && !on {
            chosen = Some(i);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    chosen
}
