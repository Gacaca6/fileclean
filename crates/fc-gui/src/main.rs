// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fc_gui::{egui, FileCleanApp};
use std::sync::Arc;

/// Usable screen area (work area minus the title bar) in logical points, if
/// known. The process is not DPI-aware yet when this runs, so Windows reports
/// scaled values, which is what egui sizes are measured in.
fn work_area() -> Option<(f32, f32)> {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn GetSystemMetrics(index: i32) -> i32;
        }
        const SM_CXFULLSCREEN: i32 = 16;
        const SM_CYFULLSCREEN: i32 = 17;
        // SAFETY: GetSystemMetrics has no preconditions.
        let (w, h) = unsafe {
            (
                GetSystemMetrics(SM_CXFULLSCREEN),
                GetSystemMetrics(SM_CYFULLSCREEN),
            )
        };
        if w > 0 && h > 0 {
            return Some((w as f32, h as f32));
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let demo = std::env::args().any(|a| a == "--demo");
    // 1320×840 on screens with room for it; on smaller screens (such as a
    // 1366×768 laptop) open maximised so nothing is cut off.
    let preferred = egui::vec2(1320.0, 840.0);
    let min = egui::vec2(960.0, 600.0);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if demo {
            "FileClean (demo)"
        } else {
            "FileClean"
        })
        .with_inner_size(preferred)
        .with_min_inner_size(min)
        .with_icon(Arc::new(fc_gui::app_icon()));
    if let Some((w, h)) = work_area() {
        if preferred.x + 40.0 > w || preferred.y + 20.0 > h {
            let fit = egui::vec2((w - 40.0).max(min.x), (h - 20.0).max(min.y));
            viewport = viewport.with_inner_size(fit).with_maximized(true);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "FileClean",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(if demo {
                FileCleanApp::new_demo()
            } else {
                FileCleanApp::new()
            }))
        }),
    )
}
