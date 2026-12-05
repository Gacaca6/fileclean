//! FileClean design system: ink neutrals, one ember brand colour (logo only)
//! and muted category hues. Sora for headings and figures, Inter for text,
//! JetBrains Mono for paths. Tokens match the design canvas.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
    Theme, ThemePreference, Visuals,
};
use fc_core::Kind;
use std::sync::Arc;

// Ink scale (dark theme).
pub const BG: Color32 = Color32::from_rgb(15, 17, 21); // ink-900
pub const SURFACE: Color32 = Color32::from_rgb(22, 25, 32); // ink-850
pub const RAISED: Color32 = Color32::from_rgb(28, 32, 41); // ink-800
pub const RAISED_HI: Color32 = Color32::from_rgb(35, 40, 51);
pub const BORDER: Color32 = Color32::from_rgb(39, 44, 55); // ink-700
pub const BORDER_HI: Color32 = Color32::from_rgb(58, 64, 77); // ink-600
pub const TEXT: Color32 = Color32::from_rgb(233, 235, 239); // ink-100
pub const TEXT_2: Color32 = Color32::from_rgb(183, 188, 199); // ink-300
pub const MUTED: Color32 = Color32::from_rgb(138, 145, 161); // ink-400
pub const FAINT: Color32 = Color32::from_rgb(91, 98, 114); // ink-500

/// Brand colour. Used for the logo only.
pub const EMBER: Color32 = Color32::from_rgb(242, 85, 29);

// Muted category and status hues (dark-theme values).
pub const INSTALLER: Color32 = Color32::from_rgb(184, 138, 116);
pub const SCREENSHOT: Color32 = Color32::from_rgb(138, 157, 189);
pub const BUILD: Color32 = Color32::from_rgb(134, 175, 162);
pub const WARN: Color32 = Color32::from_rgb(184, 160, 106);
pub const DANGER: Color32 = Color32::from_rgb(217, 163, 165);
pub const DANGER_LINE: Color32 = Color32::from_rgb(74, 52, 54);

pub const R_PANEL: f32 = 20.0;
pub const R_CARD: f32 = 14.0;
pub const R_CTRL: f32 = 10.0;
pub const R_CHIP: f32 = 6.0;

pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Installer => INSTALLER,
        Kind::Screenshot => SCREENSHOT,
        Kind::BuildArtifact => BUILD,
    }
}

/// `color` with alpha `a` (0–255).
pub fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

/// Inter 400.
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Inter 500.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, family("medium"))
}

/// Inter 600.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, family("semibold"))
}

/// Sora 600: titles, section headings and figures.
pub fn heading(size: f32) -> FontId {
    FontId::new(size, family("heading"))
}

/// Sora 700: the wordmark and the one large figure per screen.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, family("bold"))
}

/// JetBrains Mono 400: paths, counts, versions.
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Fonts are embedded (OFL, see assets/fonts), so the app looks the same on
/// every machine. egui's own fonts stay as fallbacks for rare glyphs.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let embedded: [(&str, &'static [u8]); 6] = [
        ("inter", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        (
            "inter-m",
            include_bytes!("../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            "inter-sb",
            include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            "sora-sb",
            include_bytes!("../assets/fonts/Sora-SemiBold.ttf"),
        ),
        ("sora-b", include_bytes!("../assets/fonts/Sora-Bold.ttf")),
        (
            "jbmono",
            include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
        ),
    ];
    for (key, bytes) in embedded {
        fonts
            .font_data
            .insert(key.to_string(), Arc::new(FontData::from_static(bytes)));
    }

    let chain = |first: &str, rest: &[String]| {
        let mut v = vec![first.to_string()];
        v.extend(rest.iter().cloned());
        v
    };
    fonts
        .families
        .insert(FontFamily::Proportional, chain("inter", &fallback_prop));
    fonts
        .families
        .insert(FontFamily::Monospace, chain("jbmono", &fallback_mono));
    fonts
        .families
        .insert(family("medium"), chain("inter-m", &fallback_prop));
    fonts
        .families
        .insert(family("semibold"), chain("inter-sb", &fallback_prop));
    fonts
        .families
        .insert(family("heading"), chain("sora-sb", &fallback_prop));
    fonts
        .families
        .insert(family("bold"), chain("sora-b", &fallback_prop));
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(ThemePreference::Dark);

    let mut style = (*ctx.style()).clone();
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURFACE;
    v.code_bg_color = RAISED;
    v.window_rounding = Rounding::same(R_PANEL);
    v.window_stroke = Stroke::new(1.0_f32, BORDER_HI);
    v.menu_rounding = Rounding::same(R_CTRL);
    v.selection.bg_fill = alpha(TEXT, 50);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.hyperlink_color = TEXT_2;
    v.override_text_color = None;
    v.text_cursor.stroke = Stroke::new(1.5_f32, TEXT);
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    for wv in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        wv.rounding = Rounding::same(R_CTRL);
        wv.expansion = 0.0;
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_2);
    w.noninteractive.bg_fill = SURFACE;
    w.noninteractive.weak_bg_fill = SURFACE;
    w.inactive.bg_fill = RAISED;
    w.inactive.weak_bg_fill = RAISED;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HI);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.hovered.bg_fill = RAISED_HI;
    w.hovered.weak_bg_fill = RAISED_HI;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, MUTED);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.active.bg_fill = BORDER_HI;
    w.active.weak_bg_fill = BORDER_HI;
    w.active.bg_stroke = Stroke::new(1.0_f32, TEXT_2);
    w.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.open = w.active;
    style.visuals = v;

    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 32.0;
    style.text_styles = [
        (TextStyle::Heading, heading(26.0)),
        (TextStyle::Body, regular(14.0)),
        (TextStyle::Button, medium(13.5)),
        (TextStyle::Small, regular(12.0)),
        (TextStyle::Monospace, mono(12.0)),
    ]
    .into();
    ctx.set_style_of(Theme::Dark, style);
}
