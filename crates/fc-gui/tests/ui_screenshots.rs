//! Renders every main screen of the app (with demo data) to PNG files using a
//! software GPU renderer. CI uploads them so the UI can be checked without
//! installing anything. Output: `target/ui-screenshots/*.png`.

use egui_kittest::Harness;
use fc_core::{DeleteMode, Kind};
use fc_gui::app::{Modal, View};
use fc_gui::{egui, FileCleanApp};
use std::path::PathBuf;

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-screenshots");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The software GPU (WARP) is not safe to drive from several test threads at
/// once: parallel device creation crashed the process with an access
/// violation. Render one screen at a time.
static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn shoot(name: &str, setup: impl FnOnce(&mut FileCleanApp)) {
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut app = FileCleanApp::new_demo();
    setup(&mut app);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(1.0)
        .build_state(|ctx, app: &mut FileCleanApp| app.ui(ctx), app);
    for _ in 0..8 {
        harness.step();
    }
    let image = egui_kittest::wgpu::TestRenderer::new().render(&harness);
    let path = out_dir().join(format!("{name}.png"));
    image.save(&path).unwrap();

    // Sanity: the frame is not blank and uses the theme's background.
    let mut colors = std::collections::HashSet::new();
    for p in image.pixels().step_by(97) {
        colors.insert(p.0);
    }
    assert!(
        colors.len() > 40,
        "{name}: looks blank ({} colours)",
        colors.len()
    );
    println!("wrote {}", path.display());
}

#[test]
fn screenshot_overview() {
    shoot("01-overview", |_| {});
}

#[test]
fn screenshot_installers() {
    shoot("02-installers", |a| a.view = View::Kind(Kind::Installer));
}

#[test]
fn screenshot_screenshots_grid() {
    shoot("03-screenshots", |a| a.view = View::Kind(Kind::Screenshot));
}

#[test]
fn screenshot_build_artifacts() {
    shoot("04-build-artifacts", |a| {
        a.view = View::Kind(Kind::BuildArtifact)
    });
}

#[test]
fn screenshot_projects() {
    shoot("05-projects", |a| a.view = View::Projects);
}

#[test]
fn screenshot_confirm_permanent() {
    shoot("06-confirm-delete", |a| {
        a.view = View::Kind(Kind::Screenshot);
        a.modal = Some(Modal::ConfirmDelete(DeleteMode::Permanent));
        a.hold_preview = Some(0.62);
    });
}

#[test]
fn screenshot_confirm_recycle() {
    shoot("08-confirm-recycle", |a| {
        a.modal = Some(Modal::ConfirmDelete(DeleteMode::RecycleBin));
    });
}

#[test]
fn screenshot_settings() {
    shoot("07-settings", |a| a.view = View::Settings);
}

#[test]
fn screenshot_space() {
    shoot("09-space", |a| a.view = View::Space);
}

#[test]
fn screenshot_dev_caches() {
    shoot("10-dev-caches", |a| a.view = View::Caches);
}

#[test]
fn screenshot_confirm_caches() {
    shoot("11-confirm-caches", |a| {
        a.view = View::Caches;
        a.modal = Some(Modal::ConfirmCaches);
        a.hold_preview = Some(0.4);
    });
}
