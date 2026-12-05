// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fc_gui::{egui, FileCleanApp};
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    let demo = std::env::args().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if demo {
                "FileClean (demo)"
            } else {
                "FileClean"
            })
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([1040.0, 660.0])
            .with_icon(Arc::new(fc_gui::app_icon())),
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
