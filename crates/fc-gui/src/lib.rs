//! FileClean desktop app (egui).

pub mod app;
pub mod demo;
pub mod theme;
mod thumbs;
pub mod widgets;

pub use eframe::egui;
pub use app::FileCleanApp;

/// Window/taskbar icon drawn in code: teal→violet tile with a sparkle.
pub fn app_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let radius = 14.0f32;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded-rect mask.
            let cx = fx.clamp(radius, size as f32 - radius);
            let cy = fy.clamp(radius, size as f32 - radius);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let a = (radius - d + 0.5).clamp(0.0, 1.0);
            let t = (fx + fy) / (2.0 * size as f32);
            let (r1, g1, b1) = (52.0, 212.0, 194.0);
            let (r2, g2, b2) = (139.0, 124.0, 255.0);
            let mut px = [
                r1 + (r2 - r1) * t,
                g1 + (g2 - g1) * t,
                b1 + (b2 - b1) * t,
            ];
            // Four-point sparkle in the middle.
            let (dx, dy) = ((fx - 32.0).abs(), (fy - 32.0).abs());
            if dx * dy < 18.0 && dx + dy < 22.0 {
                px = [9.0, 12.0, 20.0];
            }
            let i = (y * size + x) * 4;
            rgba[i] = px[0] as u8;
            rgba[i + 1] = px[1] as u8;
            rgba[i + 2] = px[2] as u8;
            rgba[i + 3] = (a * 255.0) as u8;
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
