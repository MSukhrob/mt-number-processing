//! Colours, fonts and widget styling. The look is a lab notebook: warm paper,
//! black ink, thin rules, one signal colour, and one colour per worker thread.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme,
    Visuals, vec2,
};

pub const PAPER: Color32 = Color32::from_rgb(0xF2, 0xEF, 0xE8);
pub const SHEET: Color32 = Color32::from_rgb(0xFA, 0xF8, 0xF4);
pub const FIELD: Color32 = Color32::from_rgb(0xFF, 0xFE, 0xFB);
pub const INK: Color32 = Color32::from_rgb(0x1B, 0x1A, 0x17);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x5E, 0x5B, 0x53);
pub const INK_FAINT: Color32 = Color32::from_rgb(0x96, 0x91, 0x86);
pub const RULE: Color32 = Color32::from_rgb(0xD9, 0xD4, 0xC8);
pub const RULE_SOFT: Color32 = Color32::from_rgb(0xE8, 0xE4, 0xDB);
pub const ACCENT: Color32 = Color32::from_rgb(0xD9, 0x48, 0x0F);
pub const GOOD: Color32 = Color32::from_rgb(0x2F, 0x7D, 0x46);
pub const BAD: Color32 = Color32::from_rgb(0xB4, 0x2A, 0x2A);

/// One colour per worker, reused after eight.
const THREAD_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x1F, 0x5F, 0xA8),
    Color32::from_rgb(0xC2, 0x3B, 0x5C),
    Color32::from_rgb(0x2F, 0x85, 0x4A),
    Color32::from_rgb(0xC9, 0x84, 0x10),
    Color32::from_rgb(0x5B, 0x44, 0xB8),
    Color32::from_rgb(0x13, 0x80, 0x8A),
    Color32::from_rgb(0x7A, 0x8B, 0x1F),
    Color32::from_rgb(0x9C, 0x3F, 0xA8),
];

pub fn thread_color(index: usize) -> Color32 {
    THREAD_COLORS[index % THREAD_COLORS.len()]
}

/// `color` mixed into the paper colour; `amount` 0 = paper, 1 = colour.
pub fn tint(color: Color32, amount: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
    Color32::from_rgb(mix(SHEET.r(), color.r()), mix(SHEET.g(), color.g()), mix(SHEET.b(), color.b()))
}

pub fn sans(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn sans_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("sans-bold".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}
pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono-bold".into()))
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(Theme::Light);
    ctx.style_mut_of(Theme::Light, |style| {
        style.text_styles = [
            (TextStyle::Heading, sans_bold(20.0)),
            (TextStyle::Body, sans(14.0)),
            (TextStyle::Button, sans(14.0)),
            (TextStyle::Small, sans(12.0)),
            (TextStyle::Monospace, mono(13.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.slider_rail_height = 4.0;
        style.visuals = visuals();
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("plex-sans", include_bytes!("../assets/fonts/ibm-plex-sans-400.ttf"));
    add("plex-sans-600", include_bytes!("../assets/fonts/ibm-plex-sans-600.ttf"));
    add("plex-mono", include_bytes!("../assets/fonts/ibm-plex-mono-400.ttf"));
    add("plex-mono-600", include_bytes!("../assets/fonts/ibm-plex-mono-600.ttf"));

    // Plex first; egui's bundled fonts stay behind it for symbols Plex lacks.
    let fallback_sans = fonts.families[&FontFamily::Proportional].clone();
    let fallback_mono = fonts.families[&FontFamily::Monospace].clone();
    let with = |first: &str, rest: &[String]| -> Vec<String> {
        std::iter::once(first.to_owned()).chain(rest.iter().cloned()).collect()
    };
    fonts.families.insert(FontFamily::Proportional, with("plex-sans", &fallback_sans));
    fonts.families.insert(FontFamily::Monospace, with("plex-mono", &fallback_mono));
    fonts.families.insert(FontFamily::Name("sans-bold".into()), with("plex-sans-600", &fallback_sans));
    fonts.families.insert(FontFamily::Name("mono-bold".into()), with("plex-mono-600", &fallback_mono));
    ctx.set_fonts(fonts);
}

fn visuals() -> Visuals {
    let mut v = Visuals::light();
    let radius = CornerRadius::same(2);

    v.panel_fill = PAPER;
    v.window_fill = SHEET;
    v.window_stroke = Stroke::new(1.0, RULE);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow { offset: [0, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(24) };
    v.extreme_bg_color = FIELD;
    v.text_edit_bg_color = Some(FIELD);
    v.faint_bg_color = RULE_SOFT;
    v.code_bg_color = RULE_SOFT;
    v.hyperlink_color = ACCENT;
    v.error_fg_color = BAD;
    v.warn_fg_color = ACCENT;
    v.selection.bg_fill = tint(ACCENT, 0.22);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = SHEET;
    w.noninteractive.weak_bg_fill = SHEET;
    w.noninteractive.bg_stroke = Stroke::new(1.0, RULE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = Color32::from_rgb(0xE2, 0xDE, 0xD4);
    w.inactive.weak_bg_fill = Color32::from_rgb(0xEC, 0xE9, 0xE1);
    w.inactive.bg_stroke = Stroke::new(1.0, RULE);
    w.inactive.fg_stroke = Stroke::new(1.0, INK);
    w.inactive.corner_radius = radius;

    w.hovered.bg_fill = Color32::from_rgb(0xD6, 0xD1, 0xC5);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xE3, 0xDF, 0xD5);
    w.hovered.bg_stroke = Stroke::new(1.0, INK_SOFT);
    w.hovered.fg_stroke = Stroke::new(1.5, INK);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = INK;
    w.active.weak_bg_fill = Color32::from_rgb(0xD6, 0xD1, 0xC5);
    w.active.bg_stroke = Stroke::new(1.0, INK);
    w.active.fg_stroke = Stroke::new(1.5, INK);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open = w.hovered;
    v
}
