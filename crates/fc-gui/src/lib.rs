//! FileClean desktop app (egui).

pub mod app;
pub mod demo;
pub mod theme;
mod thumbs;
pub mod widgets;

pub use app::FileCleanApp;
pub use eframe::egui;

/// Is `(x, y)` inside the rectangle `[x0,x1]×[y0,y1]` with corner radii
/// `nw, ne, sw, se`?
#[allow(clippy::too_many_arguments)]
fn in_rrect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4]) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let [nw, ne, sw, se] = r;
    let corner = |cx: f32, cy: f32, rad: f32| (x - cx).powi(2) + (y - cy).powi(2) <= rad * rad;
    if nw > 0.0 && x < x0 + nw && y < y0 + nw {
        return corner(x0 + nw, y0 + nw, nw);
    }
    if ne > 0.0 && x > x1 - ne && y < y0 + ne {
        return corner(x1 - ne, y0 + ne, ne);
    }
    if sw > 0.0 && x < x0 + sw && y > y1 - sw {
        return corner(x0 + sw, y1 - sw, sw);
    }
    if se > 0.0 && x > x1 - se && y > y1 - se {
        return corner(x1 - se, y1 - se, se);
    }
    true
}

/// Coverage of the mark at a point in its own 58×64 space:
/// 0 = outside, 1 = the F, 2 = the drifting tile.
fn mark_at(x: f32, y: f32) -> u8 {
    let f = in_rrect(x, y, 2.0, 2.0, 38.0, 14.0, [4.0, 4.0, 0.0, 4.0])
        || in_rrect(x, y, 2.0, 10.0, 14.0, 52.5, [0.0; 4])
        || in_rrect(x, y, 12.0, 26.0, 32.0, 38.0, [0.0, 4.0, 0.0, 4.0])
        // Cut foot: triangle (2,52) (14,52) (2,62).
        || (x >= 2.0 && y >= 52.0 && (x - 2.0) / 12.0 + (y - 52.0) / 10.0 <= 1.0);
    if f {
        1
    } else if in_rrect(x, y, 44.0, 2.0, 56.0, 14.0, [3.0; 4]) {
        2
    } else {
        0
    }
}

/// Window/taskbar icon: the ember tile with the white mark, rendered in code
/// with 4×4 supersampling.
pub fn app_icon() -> egui::IconData {
    let size = 64usize;
    let n = size as f32;
    let radius = 15.0f32;
    let ember = [242.0f32, 85.0, 29.0];
    // Mark box inside the tile, same proportions as widgets::logo.
    let s = (n * 0.53 / 58.0).min(n * 0.59 / 64.0);
    let ox = n / 2.0 - 29.0 * s;
    let oy = n / 2.0 - 32.0 * s;
    let mut rgba = vec![0u8; size * size * 4];
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                    let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                    if !in_rrect(x, y, 0.0, 0.0, n, n, [radius; 4]) {
                        continue;
                    }
                    let c = match mark_at((x - ox) / s, (y - oy) / s) {
                        1 => [255.0, 255.0, 255.0],
                        2 => {
                            let t = 0.62;
                            [
                                ember[0] + (255.0 - ember[0]) * t,
                                ember[1] + (255.0 - ember[1]) * t,
                                ember[2] + (255.0 - ember[2]) * t,
                            ]
                        }
                        _ => ember,
                    };
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                    acc[3] += 1.0;
                }
            }
            let i = (py * size + px) * 4;
            if acc[3] > 0.0 {
                rgba[i] = (acc[0] / acc[3]) as u8;
                rgba[i + 1] = (acc[1] / acc[3]) as u8;
                rgba[i + 2] = (acc[2] / acc[3]) as u8;
                rgba[i + 3] = (acc[3] / 16.0 * 255.0) as u8;
            }
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mark_geometry() {
        assert_eq!(super::mark_at(8.0, 8.0), 1); // top bar
        assert_eq!(super::mark_at(20.0, 32.0), 1); // middle bar
        assert_eq!(super::mark_at(4.0, 58.0), 1); // cut foot
        assert_eq!(super::mark_at(13.0, 61.0), 0); // outside the cut
        assert_eq!(super::mark_at(50.0, 8.0), 2); // drifting tile
        assert_eq!(super::mark_at(25.0, 20.0), 0); // gap between bars
    }

    #[test]
    fn icon_has_ember_and_white() {
        let icon = super::app_icon();
        let px = |x: usize, y: usize| {
            let i = (y * 64 + x) * 4;
            [
                icon.rgba[i],
                icon.rgba[i + 1],
                icon.rgba[i + 2],
                icon.rgba[i + 3],
            ]
        };
        assert_eq!(px(0, 0)[3], 0, "rounded corner is transparent");
        assert_eq!(px(6, 32), [242, 85, 29, 255], "tile is ember");
        let stem = px(19, 30);
        assert!(stem[0] > 250 && stem[1] > 250, "stem is white: {stem:?}");
    }
}
