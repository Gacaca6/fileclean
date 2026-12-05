//! Custom-painted building blocks used across the app.

use crate::theme::*;
use eframe::egui::{
    self, epaint::Mesh, pos2, vec2, Align2, Color32, Pos2, Rect, Response, Rounding, Sense, Shape,
    Stroke, Ui, Vec2,
};
use std::f32::consts::TAU;

/// A rounded card with the standard surface colour.
pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(R_CARD)
        .inner_margin(20.0_f32)
}

/// Rectangle filled with a horizontal gradient from `a` to `b`.
pub fn gradient_rect(ui: &Ui, rect: Rect, a: Color32, b: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), b);
    mesh.colored_vertex(rect.right_bottom(), b);
    mesh.colored_vertex(rect.left_bottom(), a);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// Diagonal gradient (top-left `a` → bottom-right `b`) clipped to a rounded rect.
pub fn gradient_rounded(ui: &Ui, rect: Rect, rounding: f32, a: Color32, b: Color32) {
    // Approximate rounded corners with a polygon fan coloured per-vertex.
    let r = rounding.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut pts: Vec<Pos2> = Vec::new();
    let corners = [
        (rect.right_bottom() - vec2(r, r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 0.25),
        (rect.left_top() + vec2(r, r), 0.5),
        (rect.right_top() + vec2(-r, r), 0.75),
    ];
    for (c, start) in corners {
        for i in 0..=6 {
            let t = (start + i as f32 / 6.0 * 0.25) * TAU;
            pts.push(c + vec2(t.cos(), t.sin()) * r);
        }
    }
    let mut mesh = Mesh::default();
    let center = rect.center();
    let color_at = |p: Pos2| {
        let t = (((p.x - rect.left()) / rect.width()) * 0.6
            + ((p.y - rect.top()) / rect.height()) * 0.4)
            .clamp(0.0, 1.0);
        lerp_color(a, b, t)
    };
    mesh.colored_vertex(center, color_at(center));
    for p in &pts {
        mesh.colored_vertex(*p, color_at(*p));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    ui.painter().add(Shape::mesh(mesh));
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// A thick arc from angle `from` to `to` (radians, 0 = 12 o'clock, clockwise).
pub fn arc(ui: &Ui, center: Pos2, radius: f32, from: f32, to: f32, width: f32, color: Color32) {
    if to <= from {
        return;
    }
    let steps = ((to - from) / TAU * 96.0).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32 - TAU / 4.0;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    ui.painter()
        .add(Shape::line(pts, Stroke::new(width, color)));
}

/// Donut chart of `(value, color)` segments.
pub fn donut(ui: &Ui, center: Pos2, radius: f32, width: f32, segments: &[(f64, Color32)]) {
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(width, alpha(BORDER, 180)));
    let total: f64 = segments.iter().map(|s| s.0).sum();
    if total <= 0.0 {
        return;
    }
    let gap = 0.035;
    let mut start = 0.0f32;
    for (value, color) in segments {
        let sweep = (*value / total) as f32 * TAU;
        if sweep > gap * 2.0 {
            arc(
                ui,
                center,
                radius,
                start + gap,
                start + sweep - gap,
                width,
                *color,
            );
        } else if sweep > 0.0 {
            arc(ui, center, radius, start, start + sweep, width, *color);
        }
        start += sweep;
    }
}

/// Small rounded label.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(11.5), fg);
    let size = galley.size() + vec2(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(size.y / 2.0), bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

/// Rounded checkbox drawn in the accent colour. Returns true if toggled.
pub fn check(ui: &mut Ui, checked: &mut bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    paint_check(ui, rect, *checked, resp.hovered(), accent);
    if resp.clicked() {
        *checked = !*checked;
        return true;
    }
    false
}

pub fn paint_check(ui: &Ui, rect: Rect, checked: bool, hovered: bool, accent: Color32) {
    let p = ui.painter();
    if checked {
        p.rect_filled(rect, Rounding::same(6.0), accent);
        let a = rect.left_center() + vec2(4.5, 0.5);
        let b = rect.center_bottom() + vec2(-1.5, -5.0);
        let c = rect.right_top() + vec2(-4.5, 5.0);
        p.add(Shape::line(vec![a, b, c], Stroke::new(2.2_f32, BG)));
    } else {
        p.rect_filled(rect, Rounding::same(6.0), alpha(BG, 200));
        p.rect_stroke(
            rect,
            Rounding::same(6.0),
            Stroke::new(1.5_f32, if hovered { accent } else { FAINT }),
        );
    }
}

/// Gradient call-to-action button.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(14.5), BG);
    let size = vec2(galley.size().x + 36.0, 40.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let lift = if resp.hovered() && enabled { 1.0 } else { 0.0 };
    let rect = rect.translate(vec2(0.0, -lift));
    if enabled {
        ui.painter().rect_filled(
            rect.translate(vec2(0.0, 4.0)).expand(1.0),
            Rounding::same(12.0),
            alpha(TEAL, 40),
        );
        gradient_rounded(ui, rect, 12.0, TEAL, VIOLET);
    } else {
        ui.painter()
            .rect_filled(rect, Rounding::same(12.0), CARD_HI);
    }
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        if enabled { BG } else { FAINT },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Outlined secondary button.
pub fn ghost_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), semibold(14.0), color);
    let size = vec2(galley.size().x + 32.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        alpha(color, 36)
    } else {
        alpha(color, 18)
    };
    ui.painter().rect_filled(rect, Rounding::same(12.0), fill);
    ui.painter().rect_stroke(
        rect,
        Rounding::same(12.0),
        Stroke::new(1.0_f32, alpha(color, 120)),
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Round icon tile: tinted background with a glyph.
pub fn icon_tile(ui: &mut Ui, size: f32, icon: &str, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(size * 0.3), alpha(color, 34));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        regular(size * 0.48),
        color,
    );
    resp
}

/// Thin rounded progress bar. `t` in 0..1, or `None` for an animated sweep.
pub fn progress_bar(ui: &mut Ui, width: f32, t: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(4.0), CARD_HI);
    match t {
        Some(t) => {
            let mut fill = rect;
            fill.set_width(rect.width() * t.clamp(0.0, 1.0));
            if fill.width() > 1.0 {
                gradient_rounded(ui, fill, 4.0, TEAL, VIOLET);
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
                gradient_rounded(ui, seg, 4.0, TEAL, VIOLET);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// The FileClean logo mark: gradient tile with a sparkle.
pub fn logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    gradient_rounded(ui, rect, size * 0.3, TEAL, VIOLET);
    let c = rect.center();
    let r = size * 0.28;
    let star: Vec<Pos2> = (0..8)
        .map(|i| {
            let a = i as f32 / 8.0 * TAU - TAU / 4.0;
            let rr = if i % 2 == 0 { r } else { r * 0.3 };
            c + vec2(a.cos(), a.sin()) * rr
        })
        .collect();
    // A star is not convex, so fill it as a triangle fan from the centre.
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, BG);
    for p in &star {
        mesh.colored_vertex(*p, BG);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Label text truncated to fit `max_width`, with the full text on hover.
pub fn elided(
    ui: &mut Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    max_width: f32,
) -> Response {
    let mut shown = text.to_string();
    let fits = |s: &str, ui: &Ui| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), color)
            .size()
            .x
            <= max_width
    };
    if !fits(&shown, ui) {
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let cand: String = chars[..mid].iter().collect::<String>() + "…";
            if fits(&cand, ui) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        shown = chars[..lo].iter().collect::<String>() + "…";
    }
    let truncated = shown != text;
    let resp = ui.label(egui::RichText::new(shown).font(font).color(color));
    if truncated {
        resp.on_hover_text(text)
    } else {
        resp
    }
}
