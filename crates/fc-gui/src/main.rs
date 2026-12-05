// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::App as _;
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

/// Opens the window maximised on its first frame. `with_maximized` on the
/// viewport builder is not applied on every Windows setup; a viewport
/// command after the window exists is.
struct Launch {
    app: FileCleanApp,
    maximize: bool,
}

impl eframe::App for Launch {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.maximize) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        self.app.update(ctx, frame);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }
}

fn main() -> eframe::Result<()> {
    let demo = std::env::args().any(|a| a == "--demo");
    // 1320×840 on screens with room for it. On smaller screens (such as a
    // 1366×768 laptop) open maximised, with a restored size that also fits.
    let preferred = egui::vec2(1320.0, 840.0);
    let min = egui::vec2(960.0, 600.0);
    let mut maximize = false;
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
            let fit = egui::vec2((w - 80.0).max(min.x), (h - 60.0).max(min.y));
            viewport = viewport
                .with_inner_size(fit)
                .with_position([20.0, 10.0])
                .with_maximized(true);
            maximize = true;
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
            let app = if demo {
                FileCleanApp::new_demo()
            } else {
                FileCleanApp::new()
            };
            Ok(Box::new(Launch { app, maximize }))
        }),
    )
}
