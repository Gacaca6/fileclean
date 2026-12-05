// The app icon (ember tile with the white mark), drawn in plain Rust with
// no dependencies. It is shared by the library (the window icon) and by
// build.rs, which bakes it into the .exe for the taskbar, Start menu and
// Explorer.

// build.rs uses every function here; the library only some.
#![allow(dead_code)]

/// Is `(x, y)` inside the rectangle `[x0,x1]×[y0,y1]` with corner radii
/// `nw, ne, sw, se`?
#[allow(clippy::too_many_arguments)]
pub fn in_rrect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4]) -> bool {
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
pub fn mark_at(x: f32, y: f32) -> u8 {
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

/// The icon as `size`×`size` RGBA pixels (straight alpha), with 4×4
/// supersampling.
pub fn render(size: usize) -> Vec<u8> {
    let n = size as f32;
    let radius = n * 15.0 / 64.0;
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
    rgba
}

/// A Windows .ico file holding the icon at each of `sizes` (each ≤ 256),
/// stored as 32-bit bitmaps so every Windows version can read them.
pub fn ico(sizes: &[usize]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| dib(s, &render(s))).collect();
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes()); // reserved
    out.extend(1u16.to_le_bytes()); // type: icon
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (&s, img) in sizes.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 }; // 0 means 256
        out.extend([dim, dim, 0, 0]);
        out.extend(1u16.to_le_bytes()); // colour planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((img.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in images {
        out.extend(img);
    }
    out
}

/// One .ico image: BITMAPINFOHEADER, bottom-up BGRA rows, then an all-clear
/// AND mask (alpha does the masking).
fn dib(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mask_row = size.div_ceil(32) * 4;
    let mut v = Vec::with_capacity(40 + size * size * 4 + mask_row * size);
    v.extend(40u32.to_le_bytes());
    v.extend((size as i32).to_le_bytes());
    v.extend((size as i32 * 2).to_le_bytes()); // colour + mask
    v.extend(1u16.to_le_bytes());
    v.extend(32u16.to_le_bytes());
    v.extend([0u8; 24]); // no compression; sizes and palette unused
    for y in (0..size).rev() {
        for x in 0..size {
            let i = (y * size + x) * 4;
            v.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    v.resize(v.len() + mask_row * size, 0);
    v
}
