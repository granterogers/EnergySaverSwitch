//! Colours, type and spacing.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

pub const ORANGE: Color32 = Color32::from_rgb(0xF9, 0x54, 0x11);

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub side: Color32,
    pub card: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Orange that stays readable as small text on this background.
    pub accent_text: Color32,
}
const LIGHT: Palette = Palette {
    page: Color32::WHITE,
    side: Color32::from_rgb(0xF2, 0xF1, 0xF7),
    card: Color32::from_rgb(0xF7, 0xF6, 0xFA),
    control: Color32::from_rgb(0xE6, 0xE5, 0xEF),
    hover: Color32::from_rgb(0xDC, 0xDB, 0xE8),
    text: Color32::from_rgb(0x33, 0x33, 0x45),
    muted: Color32::from_rgb(0x66, 0x65, 0x82),
    accent_text: Color32::from_rgb(0xC4, 0x3C, 0x06),
};
const DARK: Palette = Palette {
    page: Color32::from_rgb(0x33, 0x33, 0x45),
    side: Color32::from_rgb(0x2B, 0x2B, 0x3B),
    card: Color32::from_rgb(0x3D, 0x3D, 0x52),
    control: Color32::from_rgb(0x4C, 0x4C, 0x65),
    hover: Color32::from_rgb(0x5A, 0x5A, 0x76),
    text: Color32::WHITE,
    muted: Color32::from_rgb(0xBC, 0xBB, 0xD4),
    accent_text: Color32::from_rgb(0xFF, 0x8A, 0x57),
};

pub fn palette(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::empty();
    let faces: [(&str, &'static [u8]); 3] = [
        ("regular", include_bytes!("../../../assets/fonts/Poppins-Regular.ttf")),
        ("medium", include_bytes!("../../../assets/fonts/Poppins-Medium.ttf")),
        ("bold", include_bytes!("../../../assets/fonts/Poppins-SemiBold.ttf")),
    ];
    for (n, b) in faces {
        f.font_data.insert(n.into(), Arc::new(FontData::from_static(b)));
    }
    // Names of apps and profiles may use scripts that Poppins lacks.
    let mut fallback = vec![];
    if let Ok(b) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        f.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
        fallback.push("segoe".to_string());
    }
    let family = |n: &str| [vec![n.to_string()], fallback.clone()].concat();
    f.families.insert(FontFamily::Proportional, family("regular"));
    f.families.insert(FontFamily::Monospace, family("regular"));
    f.families.insert(FontFamily::Name("medium".into()), family("medium"));
    f.families.insert(FontFamily::Name("bold".into()), family("bold"));
    ctx.set_fonts(f);

    for (theme, p, mut v) in [(egui::Theme::Light, LIGHT, Visuals::light()), (egui::Theme::Dark, DARK, Visuals::dark())] {
        v.panel_fill = p.page;
        v.window_fill = p.card;
        v.window_stroke = Stroke::new(1.0, p.control);
        v.popup_shadow = egui::Shadow::NONE;
        v.window_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = p.control;
        v.faint_bg_color = p.card;
        v.selection.bg_fill = ORANGE;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = p.accent_text;
        v.slider_trailing_fill = true;
        v.menu_corner_radius = CornerRadius::same(8);
        for (w, bg) in [
            (&mut v.widgets.noninteractive, p.card),
            (&mut v.widgets.inactive, p.control),
            (&mut v.widgets.hovered, p.hover),
            (&mut v.widgets.active, p.hover),
            (&mut v.widgets.open, p.hover),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.5, p.text);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        // Keyboard users need to see where they are.
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.muted);
        v.widgets.active.bg_stroke = Stroke::new(2.0, ORANGE);
        ctx.set_visuals_of(theme, v);
    }
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, bold(26.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, medium(13.5)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.slider_width = 170.0;
        s.spacing.slider_rail_height = 5.0;
        s.spacing.combo_width = 170.0;
        s.animation_time = 0.12;
    });
}
