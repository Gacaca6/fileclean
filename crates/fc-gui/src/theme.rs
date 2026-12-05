//! "Midnight aurora" theme: deep navy surfaces, teal → violet accents.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
    Theme, ThemePreference, Visuals,
};
use fc_core::Kind;
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(9, 12, 20);
pub const SIDEBAR: Color32 = Color32::from_rgb(13, 17, 27);
pub const CARD: Color32 = Color32::from_rgb(19, 25, 38);
pub const CARD_HI: Color32 = Color32::from_rgb(26, 34, 51);
pub const BORDER: Color32 = Color32::from_rgb(36, 46, 66);
pub const TEXT: Color32 = Color32::from_rgb(230, 235, 245);
pub const MUTED: Color32 = Color32::from_rgb(136, 150, 175);
pub const FAINT: Color32 = Color32::from_rgb(88, 100, 124);
pub const TEAL: Color32 = Color32::from_rgb(52, 212, 194);
pub const VIOLET: Color32 = Color32::from_rgb(139, 124, 255);
pub const AMBER: Color32 = Color32::from_rgb(245, 184, 75);
pub const ROSE: Color32 = Color32::from_rgb(255, 92, 122);
pub const GREEN: Color32 = Color32::from_rgb(61, 220, 151);

pub const R_CARD: f32 = 16.0;
pub const R_CTRL: f32 = 10.0;

pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Installer => VIOLET,
        Kind::Screenshot => TEAL,
        Kind::BuildArtifact => AMBER,
    }
}

pub fn kind_icon(k: Kind) -> &'static str {
    match k {
        Kind::Installer => "📦",
        Kind::Screenshot => "🖼",
        Kind::BuildArtifact => "🔨",
    }
}

/// `color` at `alpha` (0–255), premultiplied correctly.
pub fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Use Segoe UI from Windows when available (native look, zero added bytes);
/// fall back to egui's bundled fonts elsewhere.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let mut load = |key: &str, file: &str| -> bool {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let has_regular = load("segoe", "segoeui.ttf");
    let has_semibold = load("segoe-sb", "seguisb.ttf");
    let has_bold = load("segoe-b", "segoeuib.ttf");

    let with = |first: Option<&str>| {
        let mut v: Vec<String> = first.map(|f| vec![f.to_string()]).unwrap_or_default();
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(
        FontFamily::Proportional,
        with(has_regular.then_some("segoe")),
    );
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        with(if has_semibold {
            Some("segoe-sb")
        } else {
            has_regular.then_some("segoe")
        }),
    );
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        with(if has_bold {
            Some("segoe-b")
        } else if has_semibold {
            Some("segoe-sb")
        } else {
            has_regular.then_some("segoe")
        }),
    );
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(ThemePreference::Dark);

    let mut style = (*ctx.style()).clone();
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(12, 16, 26);
    v.faint_bg_color = CARD;
    v.window_rounding = Rounding::same(R_CARD);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.selection.bg_fill = alpha(TEAL, 70);
    v.selection.stroke = Stroke::new(1.0_f32, TEAL);
    v.hyperlink_color = TEAL;
    v.override_text_color = None;

    let w = &mut v.widgets;
    for wv in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        wv.rounding = Rounding::same(R_CTRL);
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.noninteractive.bg_fill = CARD;
    w.inactive.bg_fill = CARD_HI;
    w.inactive.weak_bg_fill = CARD_HI;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.bg_fill = Color32::from_rgb(34, 45, 66);
    w.hovered.weak_bg_fill = Color32::from_rgb(34, 45, 66);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, alpha(TEAL, 140));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    w.active.bg_fill = Color32::from_rgb(42, 54, 80);
    w.active.weak_bg_fill = Color32::from_rgb(42, 54, 80);
    w.active.bg_stroke = Stroke::new(1.0_f32, TEAL);
    w.active.fg_stroke = Stroke::new(1.5_f32, TEXT);
    style.visuals = v;

    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.text_styles = [
        (TextStyle::Heading, semibold(26.0)),
        (TextStyle::Body, regular(14.5)),
        (TextStyle::Button, regular(14.5)),
        (TextStyle::Small, regular(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    ctx.set_style_of(Theme::Dark, style);
}
