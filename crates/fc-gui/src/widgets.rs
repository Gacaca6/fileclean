//! Custom-painted building blocks: buttons, checkboxes, icons and the logo,
//! drawn to the design system (no emoji, 1.75 px stroke icons on a 20 px grid).

use crate::theme::*;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response, Rounding,
    Sense, Shape, Stroke, Ui, Vec2,
};
use std::f32::consts::TAU;

/// The standard card: surface fill, hairline border, 14 px radius.
pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(R_CARD)
        .inner_margin(20.0_f32)
}

// ---------- icons ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Grid,
    Download,
    Image,
    Cube,
    Folder,
    Clock,
    Sliders,
    Refresh,
    Search,
    Shield,
    Trash,
    Check,
    ChevronRight,
    ArrowRight,
    Archive,
}

pub fn kind_icon(k: fc_core::Kind) -> Icon {
    match k {
        fc_core::Kind::Installer => Icon::Download,
        fc_core::Kind::Screenshot => Icon::Image,
        fc_core::Kind::BuildArtifact => Icon::Cube,
    }
}

/// Paint `icon` centred in `rect`. Geometry is authored on a 20×20 grid.
pub fn paint_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 20.0;
    let o = rect.center() - vec2(10.0, 10.0) * s;
    let at = |x: f32, y: f32| o + vec2(x, y) * s;
    let stroke = Stroke::new((1.75 * s).max(1.2), color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let rrect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        p.rect_stroke(
            Rect::from_min_size(at(x, y), vec2(w, h) * s),
            Rounding::same(r * s),
            stroke,
        );
    };
    match icon {
        Icon::Grid => {
            rrect(3.0, 3.0, 6.0, 6.0, 1.5);
            rrect(11.0, 3.0, 6.0, 6.0, 1.5);
            rrect(3.0, 11.0, 6.0, 6.0, 1.5);
            rrect(11.0, 11.0, 6.0, 6.0, 1.5);
        }
        Icon::Download => {
            line(&[(10.0, 3.0), (10.0, 12.0)]);
            line(&[(6.5, 8.5), (10.0, 12.0), (13.5, 8.5)]);
            line(&[(4.0, 15.5), (16.0, 15.5)]);
        }
        Icon::Image => {
            rrect(2.5, 4.0, 15.0, 12.0, 2.0);
            line(&[
                (2.5, 13.0),
                (6.5, 9.5),
                (9.5, 12.0),
                (12.5, 9.0),
                (17.0, 13.0),
            ]);
        }
        Icon::Cube => {
            line(&[
                (10.0, 2.5),
                (16.5, 6.25),
                (16.5, 13.75),
                (10.0, 17.5),
                (3.5, 13.75),
                (3.5, 6.25),
                (10.0, 2.5),
            ]);
            line(&[(3.5, 6.25), (10.0, 10.0), (16.5, 6.25)]);
            line(&[(10.0, 10.0), (10.0, 17.5)]);
        }
        Icon::Folder => {
            line(&[
                (2.5, 15.0),
                (2.5, 5.5),
                (3.2, 4.5),
                (8.2, 4.5),
                (10.0, 6.5),
                (16.8, 6.5),
                (17.5, 7.5),
                (17.5, 15.5),
                (16.5, 16.5),
                (3.5, 16.5),
                (2.5, 15.0),
            ]);
        }
        Icon::Clock => {
            p.circle_stroke(at(10.0, 10.0), 7.5 * s, stroke);
            line(&[(10.0, 6.0), (10.0, 10.0), (12.5, 12.5)]);
        }
        Icon::Sliders => {
            line(&[(3.0, 6.0), (11.75, 6.0)]);
            line(&[(15.25, 6.0), (17.0, 6.0)]);
            line(&[(3.0, 14.0), (4.75, 14.0)]);
            line(&[(8.25, 14.0), (17.0, 14.0)]);
            p.circle_stroke(at(13.5, 6.0), 1.75 * s, stroke);
            p.circle_stroke(at(6.5, 14.0), 1.75 * s, stroke);
        }
        Icon::Refresh => {
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = (-0.12 + 0.8 * i as f32 / 20.0) * TAU;
                    at(10.0, 10.0) + vec2(a.cos(), a.sin()) * 6.0 * s
                })
                .collect();
            p.add(Shape::line(pts, stroke));
            line(&[(16.0, 3.5), (16.0, 7.0), (12.5, 7.0)]);
        }
        Icon::Search => {
            p.circle_stroke(at(9.0, 9.0), 5.5 * s, stroke);
            line(&[(13.0, 13.0), (17.0, 17.0)]);
        }
        Icon::Shield => {
            line(&[
                (10.0, 2.5),
                (16.0, 5.0),
                (16.0, 9.5),
                (14.8, 13.4),
                (10.0, 17.5),
                (5.2, 13.4),
                (4.0, 9.5),
                (4.0, 5.0),
                (10.0, 2.5),
            ]);
            line(&[(7.3, 10.0), (9.2, 11.9), (12.8, 8.1)]);
        }
        Icon::Trash => {
            line(&[(3.5, 5.5), (16.5, 5.5)]);
            line(&[(8.0, 5.5), (8.0, 3.0), (12.0, 3.0), (12.0, 5.5)]);
            line(&[(5.0, 5.5), (5.9, 17.0), (14.1, 17.0), (15.0, 5.5)]);
        }
        Icon::Check => {
            line(&[(4.5, 10.3), (8.2, 14.0), (15.5, 6.3)]);
        }
        Icon::ChevronRight => {
            line(&[(7.5, 4.0), (13.5, 10.0), (7.5, 16.0)]);
        }
        Icon::ArrowRight => {
            line(&[(3.5, 10.0), (16.5, 10.0)]);
            line(&[(11.5, 5.0), (16.5, 10.0), (11.5, 15.0)]);
        }
        Icon::Archive => {
            rrect(2.5, 3.5, 15.0, 4.0, 1.0);
            line(&[(4.0, 7.5), (4.0, 16.5), (16.0, 16.5), (16.0, 7.5)]);
            line(&[(8.0, 11.0), (12.0, 11.0)]);
        }
    }
}

/// Allocate `size` and paint an icon in it.
pub fn icon(ui: &mut Ui, size: f32, which: Icon, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_icon(ui.painter(), rect, which, color);
    resp
}

/// Square raised tile holding a tinted icon (category cards, rows, dialogs).
pub fn icon_tile(ui: &mut Ui, size: f32, which: Icon, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(size * 0.27), RAISED);
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(size * 0.5)),
        which,
        color,
    );
    resp
}

// ---------- logo ----------

/// The FileClean mark (geometric F with drifting tiles), drawn into `rect`
/// with the mark's own 58×64 proportions. `fg` is the F, `tile` the tiles.
pub fn paint_mark(p: &Painter, rect: Rect, fg: Color32, tile: Color32, small: bool) {
    let s = (rect.width() / 58.0).min(rect.height() / 64.0);
    let o = rect.center() - vec2(29.0, 32.0) * s;
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(o + vec2(x0, y0) * s, o + vec2(x1, y1) * s)
    };
    let rad = |nw: f32, ne: f32, sw: f32, se: f32| Rounding {
        nw: nw * s,
        ne: ne * s,
        sw: sw * s,
        se: se * s,
    };
    // Stem, top bar and middle bar overlap; one colour, so the union is clean.
    p.rect_filled(r(2.0, 2.0, 38.0, 14.0), rad(4.0, 4.0, 0.0, 4.0), fg);
    p.rect_filled(r(2.0, 10.0, 14.0, 52.5), rad(0.0, 0.0, 0.0, 0.0), fg);
    p.rect_filled(r(12.0, 26.0, 32.0, 38.0), rad(0.0, 4.0, 0.0, 4.0), fg);
    p.add(Shape::convex_polygon(
        vec![
            o + vec2(2.0, 52.0) * s,
            o + vec2(14.0, 52.0) * s,
            o + vec2(2.0, 62.0) * s,
        ],
        fg,
        Stroke::NONE,
    ));
    p.rect_filled(r(44.0, 2.0, 56.0, 14.0), Rounding::same(3.0 * s), tile);
    if !small {
        p.rect_filled(
            r(38.0, 29.0, 46.0, 37.0),
            Rounding::same(2.0 * s),
            tile.gamma_multiply(0.55),
        );
    }
}

/// App-icon tile: ember square with a white mark.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(size * 0.25), EMBER);
    let inner = Rect::from_center_size(rect.center(), vec2(size * 0.53, size * 0.59));
    paint_mark(
        ui.painter(),
        inner,
        Color32::WHITE,
        alpha(Color32::WHITE, 158),
        size < 48.0,
    );
    resp
}

// ---------- controls ----------

fn button_core(
    ui: &mut Ui,
    text: &str,
    trailing: Option<Icon>,
    enabled: bool,
    height: f32,
    paint: impl FnOnce(&Painter, Rect, bool) -> Color32,
) -> Response {
    let font = semibold(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let icon_w = if trailing.is_some() { 24.0 } else { 0.0 };
    let size = vec2(galley.size().x + 32.0 + icon_w, height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fg = paint(ui.painter(), rect, resp.hovered() && enabled);
    let text_pos = pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text_pos, galley.clone(), fg);
    if let Some(ic) = trailing {
        let r = Rect::from_center_size(
            pos2(text_pos.x + galley.size().x + 8.0 + 8.0, rect.center().y),
            Vec2::splat(16.0),
        );
        paint_icon(ui.painter(), r, ic, fg);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            Rounding::same(R_CTRL + 3.0),
            Stroke::new(2.0_f32, TEXT_2),
        );
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Main call to action: light fill, ink text.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    primary_button_icon(ui, text, None, enabled)
}

pub fn primary_button_icon(
    ui: &mut Ui,
    text: &str,
    trailing: Option<Icon>,
    enabled: bool,
) -> Response {
    button_core(ui, text, trailing, enabled, 38.0, |p, rect, hovered| {
        if !enabled {
            p.rect_filled(rect, Rounding::same(R_CTRL), BORDER);
            return FAINT;
        }
        p.rect_filled(
            rect,
            Rounding::same(R_CTRL),
            if hovered { Color32::WHITE } else { TEXT },
        );
        BG
    })
}

/// Raised button with a hairline edge.
pub fn secondary_button(ui: &mut Ui, text: &str) -> Response {
    secondary_button_icon(ui, text, None)
}

pub fn secondary_button_icon(ui: &mut Ui, text: &str, leading: Option<Icon>) -> Response {
    let font = semibold(13.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, TEXT);
    let icon_w = if leading.is_some() { 24.0 } else { 0.0 };
    let size = vec2(galley.size().x + 32.0 + icon_w, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(
        rect,
        Rounding::same(R_CTRL),
        if resp.hovered() { RAISED_HI } else { RAISED },
    );
    p.rect_stroke(
        rect,
        Rounding::same(R_CTRL),
        Stroke::new(1.0_f32, BORDER_HI),
    );
    let mut x = rect.left() + 16.0;
    if let Some(ic) = leading {
        paint_icon(
            p,
            Rect::from_center_size(pos2(x + 8.0, rect.center().y), Vec2::splat(16.0)),
            ic,
            TEXT,
        );
        x += icon_w;
    }
    p.galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Text-only button (Skip, Delete permanently…).
pub fn text_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(13.5), color);
    let size = vec2(galley.size().x + 20.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(R_CTRL), RAISED);
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Segmented control. Returns the index clicked, if any.
pub fn segmented(ui: &mut Ui, options: &[(String, usize)], selected: usize) -> Option<usize> {
    let pad = 4.0;
    let label_font = medium(13.0);
    let count_font = mono(11.0);
    let parts: Vec<_> = options
        .iter()
        .map(|(label, n)| {
            let g = ui.painter().layout_no_wrap(
                label.clone(),
                label_font.clone(),
                Color32::PLACEHOLDER,
            );
            let c = ui
                .painter()
                .layout_no_wrap(n.to_string(), count_font.clone(), MUTED);
            (g, c)
        })
        .collect();
    let widths: Vec<f32> = parts
        .iter()
        .map(|(g, c)| g.size().x + 8.0 + c.size().x + 24.0)
        .collect();
    let total = widths.iter().sum::<f32>() + pad * 2.0 + 2.0 * (widths.len() as f32 - 1.0);
    let (outer, _) = ui.allocate_exact_size(vec2(total, 40.0), Sense::hover());
    ui.painter()
        .rect_filled(outer, Rounding::same(R_CTRL), SURFACE);
    ui.painter()
        .rect_stroke(outer, Rounding::same(R_CTRL), Stroke::new(1.0_f32, BORDER));
    let mut x = outer.left() + pad;
    let mut clicked = None;
    for (i, ((g, c), w)) in parts.into_iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.top() + pad), vec2(w, 32.0));
        let resp = ui.interact(r, ui.id().with(("seg", i)), Sense::click());
        let on = i == selected;
        if on {
            ui.painter().rect_filled(r, Rounding::same(8.0), BORDER);
        }
        let fg = if on || resp.hovered() { TEXT } else { TEXT_2 };
        let gy = r.center().y - g.size().y / 2.0;
        let gx = r.left() + 12.0;
        let gw = g.size().x;
        ui.painter().galley(pos2(gx, gy), g, fg);
        ui.painter().galley(
            pos2(gx + gw + 8.0, r.center().y - c.size().y / 2.0),
            c,
            MUTED,
        );
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
        x += w + 2.0;
    }
    clicked
}

/// Small rounded label.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(11.5), fg);
    let size = galley.size() + vec2(16.0, 9.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(R_CHIP), bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

/// Monospace chip with a hairline border (scan roots, shortcuts).
pub fn path_chip(ui: &mut Ui, text: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), mono(12.0), TEXT_2);
    let size = galley.size() + vec2(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(R_CHIP), SURFACE);
    ui.painter()
        .rect_stroke(rect, Rounding::same(R_CHIP), Stroke::new(1.0_f32, BORDER));
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, TEXT_2);
    resp
}

/// Small coloured square used as a category marker.
pub fn swatch(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(2.0), color);
}

pub fn paint_check(ui: &Ui, rect: Rect, checked: bool, hovered: bool) {
    let p = ui.painter();
    if checked {
        p.rect_filled(rect, Rounding::same(5.0), TEXT);
        paint_icon(p, rect.shrink(3.0), Icon::Check, BG);
    } else {
        p.rect_filled(rect, Rounding::same(5.0), alpha(BG, 190));
        p.rect_stroke(
            rect,
            Rounding::same(5.0),
            Stroke::new(1.5_f32, if hovered { TEXT_2 } else { FAINT }),
        );
    }
}

/// A checkbox in the design's style: an 18px box, then the label.
pub fn check_row(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let font = regular(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let size = vec2(18.0 + 10.0 + galley.size().x, 24.0_f32.max(galley.size().y));
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    let boxr = Rect::from_min_size(
        rect.left_center() - vec2(0.0, 9.0),
        vec2(18.0, 18.0),
    );
    paint_check(ui, boxr, *value, resp.hovered());
    let text_pos = egui::pos2(boxr.right() + 10.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text_pos, galley, if resp.hovered() { TEXT } else { TEXT_2 });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Thin rounded progress bar. `t` in 0..1, or `None` for an indeterminate sweep.
pub fn progress_bar(ui: &mut Ui, width: f32, t: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(3.0), BORDER);
    match t {
        Some(t) => {
            let mut fill = rect;
            fill.set_width(rect.width() * t.clamp(0.0, 1.0));
            if fill.width() > 1.0 {
                p.rect_filled(fill, Rounding::same(3.0), TEXT);
            }
        }
        None => {
            let time = ui.input(|i| i.time) as f32;
            let w = rect.width() * 0.3;
            let x = rect.left() + ((time * 0.6).fract() * (rect.width() + w)) - w;
            let seg = Rect::from_min_max(
                pos2(x.max(rect.left()), rect.top()),
                pos2((x + w).min(rect.right()), rect.bottom()),
            );
            if seg.width() > 1.0 {
                p.rect_filled(seg, Rounding::same(3.0), TEXT);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// Fit `text` into `max_w` with a trailing ellipsis.
pub fn ellipsize(ui: &Ui, text: &str, font: FontId, max_w: f32) -> String {
    let fits = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), TEXT)
            .size()
            .x
            <= max_w
    };
    if fits(text) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if fits(&cand) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Label text truncated to fit `max_width`, with the full text on hover.
pub fn elided(ui: &mut Ui, text: &str, font: FontId, color: Color32, max_width: f32) -> Response {
    let shown = ellipsize(ui, text, font.clone(), max_width);
    let truncated = shown != text;
    let resp = ui.label(egui::RichText::new(shown).font(font).color(color));
    if truncated {
        resp.on_hover_text(text)
    } else {
        resp
    }
}

/// Paint left-aligned text and return its width.
pub fn text_at(p: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, c: Color32) -> f32 {
    p.text(pos, align, text, font, c).width()
}
