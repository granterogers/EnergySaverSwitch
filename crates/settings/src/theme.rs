//! Colours, type and spacing, after the look of Windows 11.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub side: Color32,
    pub card: Color32,
    pub border: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Solid blue that carries white text.
    pub accent: Color32,
    /// Lighter end of gradients.
    pub accent2: Color32,
    /// Blue for text and icons on this background.
    pub accent_text: Color32,
    /// Soft blue behind icons and selected rows.
    pub tint: Color32,
    /// Problems.
    pub alert: Color32,
    pub shadow: egui::Shadow,
}
const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
const LIGHT: Palette = Palette {
    page: hex(0xF4F7FC),
    side: hex(0xE9EFF8),
    card: hex(0xFFFFFF),
    border: hex(0xDDE5F1),
    control: hex(0xF0F4FA),
    hover: hex(0xE1EAF7),
    text: hex(0x0E1A31),
    muted: hex(0x55637D),
    accent: hex(0x1463E0),
    accent2: hex(0x0A84D6),
    accent_text: hex(0x0F5BD0),
    tint: hex(0xE3EEFF),
    alert: hex(0xA84B00),
    shadow: egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_rgba_premultiplied(1, 3, 6, 16) },
};
const DARK: Palette = Palette {
    page: hex(0x0D1424),
    side: hex(0x0A101D),
    card: hex(0x151E33),
    border: hex(0x24304B),
    control: hex(0x1F2A44),
    hover: hex(0x2A3858),
    text: hex(0xF3F6FD),
    muted: hex(0xA3B0CC),
    accent: hex(0x2468E8),
    accent2: hex(0x0E86D4),
    accent_text: hex(0x74AEFF),
    tint: hex(0x1B2C50),
    alert: hex(0xFFB65C),
    shadow: egui::Shadow::NONE,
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
    // The typeface of Windows itself comes first. Poppins stands in for it.
    let folder = if cfg!(windows) { "C:\\Windows\\Fonts\\" } else { "/usr/share/fonts/opentype/inter/" };
    let files = if cfg!(windows) { ["segoeui.ttf", "seguisb.ttf"] } else { ["Inter-Regular.otf", "Inter-SemiBold.otf"] };
    let mut system = vec![];
    for n in files {
        if let Ok(b) = std::fs::read(format!("{folder}{n}")) {
            f.font_data.insert(n.into(), Arc::new(FontData::from_owned(b)));
            system.push(n.to_string());
        }
    }
    let family = |n: &str, own: usize| [system.get(own).cloned().into_iter().collect(), vec![n.to_string()], system.clone()].concat();
    f.families.insert(FontFamily::Proportional, family("regular", 0));
    f.families.insert(FontFamily::Monospace, family("regular", 0));
    f.families.insert(FontFamily::Name("medium".into()), family("medium", 1));
    f.families.insert(FontFamily::Name("bold".into()), family("bold", 1));
    ctx.set_fonts(f);

    for (theme, p, mut v) in [(egui::Theme::Light, LIGHT, Visuals::light()), (egui::Theme::Dark, DARK, Visuals::dark())] {
        v.panel_fill = p.page;
        v.window_fill = p.card;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(60) };
        v.window_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = p.control;
        v.faint_bg_color = p.card;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = p.accent_text;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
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
            w.bg_stroke = Stroke::new(1.0, p.border);
            w.fg_stroke = Stroke::new(1.5, p.text);
            w.corner_radius = CornerRadius::same(7);
            w.expansion = 0.0;
        }
        // Keyboard users need to see where they are.
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent_text);
        v.widgets.active.bg_stroke = Stroke::new(2.0, p.accent_text);
        ctx.set_visuals_of(theme, v);
    }
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, bold(28.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, medium(13.5)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(10.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.slider_width = 130.0;
        s.spacing.slider_rail_height = 5.0;
        s.spacing.combo_width = 150.0;
        s.animation_time = 0.12;
    });
}
