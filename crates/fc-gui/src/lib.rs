//! FileClean desktop app (egui).

pub mod app;
pub mod demo;
mod icon_art;
pub mod theme;
mod thumbs;
pub mod widgets;

pub use app::FileCleanApp;
pub use eframe::egui;

/// Window icon: the ember tile with the white mark (see `icon_art`).
pub fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: icon_art::render(64),
        width: 64,
        height: 64,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mark_geometry() {
        assert_eq!(super::icon_art::mark_at(8.0, 8.0), 1); // top bar
        assert_eq!(super::icon_art::mark_at(20.0, 32.0), 1); // middle bar
        assert_eq!(super::icon_art::mark_at(4.0, 58.0), 1); // cut foot
        assert_eq!(super::icon_art::mark_at(13.0, 61.0), 0); // outside the cut
        assert_eq!(super::icon_art::mark_at(50.0, 8.0), 2); // drifting tile
        assert_eq!(super::icon_art::mark_at(25.0, 20.0), 0); // gap between bars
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

    #[test]
    fn ico_file_lists_every_size() {
        let sizes = [16, 32, 256];
        let ico = super::icon_art::ico(&sizes);
        let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]) as usize;
        let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((u16_at(0), u16_at(2), u16_at(4)), (0, 1, 3));
        let mut end = 6 + 16 * sizes.len();
        for (k, &s) in sizes.iter().enumerate() {
            let e = 6 + 16 * k;
            assert_eq!(ico[e] as usize, s % 256, "width byte");
            let (len, off) = (u32_at(e + 8), u32_at(e + 12));
            assert_eq!(off, end, "images are packed in order");
            assert_eq!(len, 40 + s * s * 4 + s.div_ceil(32) * 4 * s);
            assert_eq!(u32_at(off), 40, "BITMAPINFOHEADER");
            assert_eq!(u32_at(off + 8), s * 2, "height counts the mask");
            end = off + len;
        }
        assert_eq!(end, ico.len());
    }
}
