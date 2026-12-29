//! Colours and type, after the look of Windows 11.
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub card: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Solid blue that carries white text.
    pub accent: Color32,
    /// Lighter end of gradients.
    pub accent2: Color32,
    /// Blue for text and icons on this background.
    pub accent_text: Color32,
    /// Problems.
    pub alert: Color32,
}
const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
const LIGHT: Palette = Palette {
    page: hex(0xF4F7FC),
    card: hex(0xFFFFFF),
    hover: hex(0xE1EAF7),
    text: hex(0x0E1A31),
    muted: hex(0x55637D),
    accent: hex(0x1463E0),
    accent2: hex(0x0A84D6),
    accent_text: hex(0x0F5BD0),
    alert: hex(0xA84B00),
};
const DARK: Palette = Palette {
    page: hex(0x0D1424),
    card: hex(0x151E33),
    hover: hex(0x2A3858),
    text: hex(0xF3F6FD),
    muted: hex(0xA3B0CC),
    accent: hex(0x2468E8),
    accent2: hex(0x0E86D4),
    accent_text: hex(0x74AEFF),
    alert: hex(0xFFB65C),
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
        ctx.set_visuals_of(theme, v);
    }
}
