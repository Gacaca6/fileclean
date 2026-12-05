mod fixtures;

use fc_core::journal::undo_moves;
use fc_core::*;
use fixtures::*;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

fn apps() -> InstalledApps {
    InstalledApps::from_list(vec![
        ("Acme Studio".into(), Some("4.2".into())),
        ("Node.js".into(), Some("20.10.0".into())),
    ])
}

fn run_scan(root: &Path) -> ScanReport {
    let cancel = AtomicBool::new(false);
    scan(
        &ScanOptions::new(vec![root.to_path_buf()]),
        &apps(),
        &cancel,
        |_| {},
    )
}

fn names(r: &ScanReport, kind: Kind) -> Vec<String> {
    let mut v: Vec<String> = r
        .candidates
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| c.file_name())
        .collect();
    v.sort();
    v
}

#[test]
fn finds_screenshots_but_not_photos() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    assert_eq!(
        names(&r, Kind::Screenshot),
        vec![
            "Screenshot 2026-01-04 101010.png",
            "Screenshot 2026-11-30 090000.png",
            "image (3).png"
        ]
    );
    let s = r
        .candidates
        .iter()
        .find(|c| c.file_name().starts_with("Screenshot 2026-01"))
        .unwrap();
    assert_eq!(s.dimensions, Some((1920, 1080)));
    assert!(s.confidence > 0.9);
}

#[test]
fn finds_installers_and_checks_installed_apps() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    assert_eq!(
        names(&r, Kind::Installer),
        vec![
            "AcmeStudioSetup-x64.exe",
            "OtherToolInstaller.exe",
            "node-v20.10.0-x64.msi"
        ]
    );
    let get = |n: &str| r.candidates.iter().find(|c| c.file_name() == n).unwrap();

    let acme = get("AcmeStudioSetup-x64.exe");
    assert_eq!(acme.install_status, Some(InstallStatus::InstalledAlready));
    assert_eq!(acme.title.as_deref(), Some("Acme Studio"));
    assert!(acme.reasons.iter().any(|r| r.contains("NSIS")));

    assert_eq!(
        get("OtherToolInstaller.exe").install_status,
        Some(InstallStatus::NotInstalled)
    );
    assert_eq!(
        get("node-v20.10.0-x64.msi").install_status,
        Some(InstallStatus::InstalledAlready)
    );
}

#[test]
fn finds_build_artifacts_and_projects() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    assert_eq!(
        names(&r, Kind::BuildArtifact),
        vec!["node_modules", "target"]
    );
    let nm = r
        .candidates
        .iter()
        .find(|c| c.file_name() == "node_modules")
        .unwrap();
    assert_eq!(nm.size, 4096);
    assert!(nm.is_dir);

    let mut projects: Vec<&str> = r.projects.iter().map(|p| p.name.as_str()).collect();
    projects.sort();
    assert_eq!(projects, vec!["rusty", "todo-app", "todo-app-v2"]);
    let todo = r.projects.iter().find(|p| p.name == "todo-app").unwrap();
    assert!(todo.has_git);
    assert_eq!(todo.artifact_bytes, 4096);

    let sprawl = find_sprawl(&r.projects);
    assert_eq!(sprawl.len(), 1);
    assert_eq!(sprawl[0].base, "todo-app");
    assert_eq!(sprawl[0].older.len(), 1);
}

#[test]
fn never_follows_junctions_out_of_the_root() {
    let t = standard_tree();
    if cfg!(windows) {
        assert!(t.junction_made, "test setup: mklink /J failed");
        let md = fs::symlink_metadata(t.root.join("Desktop/link-to-outside")).unwrap();
        println!(
            "junction file_type: {:?}, is_symlink={}",
            md.file_type(),
            md.file_type().is_symlink()
        );
    }
    let r = run_scan(&t.root);
    for c in &r.candidates {
        assert!(
            !c.path.to_string_lossy().contains("link-to-outside"),
            "followed a junction: {}",
            c.path.display()
        );
        assert!(!c.path.starts_with(&t.outside));
    }
    if cfg!(windows) {
        assert!(
            r.stats.links_skipped >= 1,
            "junction was not seen as a link"
        );
    }
}

#[test]
fn policy_recommends_only_what_it_should() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    let p = Policy::default();
    let now = SystemTime::now();
    let d = |n: &str| {
        let c = r.candidates.iter().find(|c| c.file_name() == n).unwrap();
        decide(c, &p, now, false)
    };
    assert!(d("Screenshot 2026-01-04 101010.png").is_recommended());
    assert!(
        !d("Screenshot 2026-11-30 090000.png").is_visible(),
        "2-day-old screenshot hidden"
    );
    assert!(matches!(d("image (3).png"), Decision::Review(_)));
    assert!(d("AcmeStudioSetup-x64.exe").is_recommended());
    assert!(matches!(d("OtherToolInstaller.exe"), Decision::Review(_)));
    assert!(
        matches!(d("node_modules"), Decision::Review(_)),
        "project just touched"
    );
}

fn confirm(plan: ExecutionPlan) -> ConfirmedPlan {
    plan.confirm(UserConfirmation::from_user_input())
}

fn journal(t: &Tree) -> Journal {
    Journal::create_in(&t.root.parent().unwrap().join("journal")).unwrap()
}

#[test]
fn permanent_delete_removes_files_and_journals_them() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    let shot = r
        .candidates
        .iter()
        .find(|c| c.kind == Kind::Screenshot)
        .unwrap()
        .clone();
    let nm = r
        .candidates
        .iter()
        .find(|c| c.file_name() == "node_modules")
        .unwrap()
        .clone();
    // A read-only file inside the folder must not block deletion.
    let ro = t.root.join("dev/todo-app/node_modules/left-pad/index.js");
    let mut perms = fs::metadata(&ro).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro, perms).unwrap();

    let mut plan = ExecutionPlan::new(vec![t.root.clone()]);
    plan.push(PlannedAction::delete(&shot, DeleteMode::Permanent));
    plan.push(PlannedAction::delete(&nm, DeleteMode::Permanent));
    let mut j = journal(&t);
    let out = execute(confirm(plan), &mut j, |_, _, _| {});

    assert_eq!(out.failed, vec![]);
    assert_eq!(out.done.len(), 2);
    assert!(!shot.path.exists());
    assert!(!nm.path.exists());
    assert!(
        t.root.join("dev/todo-app/package.json").exists(),
        "project itself untouched"
    );
    let lines = Journal::read(j.path()).unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|e| e.ok && e.op == "delete"));
}

#[test]
fn skips_files_changed_since_the_scan() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    let shot = r
        .candidates
        .iter()
        .find(|c| c.file_name().starts_with("Screenshot 2026-01"))
        .unwrap()
        .clone();
    fs::write(&shot.path, png_bytes(1920, 1080).repeat(2)).unwrap();

    let mut plan = ExecutionPlan::new(vec![t.root.clone()]);
    plan.push(PlannedAction::delete(&shot, DeleteMode::Permanent));
    let out = execute(confirm(plan), &mut journal(&t), |_, _, _| {});
    assert_eq!(out.done.len(), 0);
    assert_eq!(out.skipped.len(), 1);
    assert!(shot.path.exists());
}

#[test]
fn refuses_targets_outside_the_roots_and_links() {
    let t = standard_tree();
    let secret = t.outside.join("Screenshot secret.png");
    let md = fs::metadata(&secret).unwrap();
    let mut plan = ExecutionPlan::new(vec![t.root.clone()]);
    plan.push(PlannedAction {
        path: secret.clone(),
        is_dir: false,
        expected_size: md.len(),
        expected_modified: md.modified().ok(),
        action: ActionKind::Delete(DeleteMode::Permanent),
    });
    let link = t.root.join("Desktop/link-to-outside");
    if fs::symlink_metadata(&link).is_ok() {
        plan.push(PlannedAction {
            path: link.clone(),
            is_dir: true,
            expected_size: 0,
            expected_modified: None,
            action: ActionKind::Delete(DeleteMode::Permanent),
        });
    }
    plan.push(PlannedAction {
        path: t.root.clone(),
        is_dir: true,
        expected_size: 0,
        expected_modified: None,
        action: ActionKind::Delete(DeleteMode::Permanent),
    });
    let out = execute(confirm(plan), &mut journal(&t), |_, _, _| {});
    assert!(
        out.done.is_empty(),
        "nothing may be deleted: {:?}",
        out.done
    );
    assert!(secret.exists());
    assert!(t.root.exists());
}

#[test]
fn archive_moves_can_be_undone() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    let group = &find_sprawl(&r.projects)[0];
    let old = &group.older[0];
    let archive = old.path.parent().unwrap().join(projects::ARCHIVE_DIR);

    let mut plan = ExecutionPlan::new(vec![t.root.clone()]);
    plan.push(PlannedAction::move_into(
        old.path.clone(),
        true,
        0,
        archive.clone(),
    ));
    let mut j = journal(&t);
    let out = execute(confirm(plan), &mut j, |_, _, _| {});
    assert_eq!(out.done.len(), 1, "{:?}", out);
    assert!(!old.path.exists());
    assert!(archive.join(&old.name).join("package.json").exists());

    // Archived copies are no longer reported as sprawl.
    assert!(find_sprawl(&run_scan(&t.root).projects).is_empty());

    let entries = Journal::read(j.path()).unwrap();
    let (restored, errors) = undo_moves(&entries, &mut j);
    assert_eq!((restored, errors.len()), (1, 0));
    assert!(old.path.join("package.json").exists());
}

#[test]
fn recycle_bin_mode_removes_the_file() {
    let t = standard_tree();
    let r = run_scan(&t.root);
    let inst = r
        .candidates
        .iter()
        .find(|c| c.file_name() == "OtherToolInstaller.exe")
        .unwrap()
        .clone();
    let mut plan = ExecutionPlan::new(vec![t.root.clone()]);
    plan.push(PlannedAction::delete(&inst, DeleteMode::RecycleBin));
    let out = execute(confirm(plan), &mut journal(&t), |_, _, _| {});
    assert_eq!(out.failed, vec![]);
    assert!(!inst.path.exists());
}

#[test]
fn cancelling_stops_the_scan() {
    let t = standard_tree();
    let cancel = AtomicBool::new(true);
    let r = scan(
        &ScanOptions::new(vec![t.root.clone()]),
        &apps(),
        &cancel,
        |_| {},
    );
    assert!(r.stats.cancelled);
    assert!(r.candidates.is_empty());
}

/// Reading a screenshot's header must not count as the user opening it,
/// otherwise every scan would hide what the previous scan recommended.
#[test]
fn scanning_does_not_change_last_opened() {
    let t = standard_tree();
    let shots: Vec<_> = [
        "Screenshots/Screenshot 2026-01-04 101010.png",
        "Downloads/image (3).png",
        "Downloads/AcmeStudioSetup-x64.exe",
    ]
    .iter()
    .map(|p| t.root.join(p))
    .collect();
    let long_ago = SystemTime::now() - std::time::Duration::from_secs(60 * DAY);
    for p in &shots {
        let f = fs::OpenOptions::new().write(true).open(p).unwrap();
        f.set_times(fs::FileTimes::new().set_accessed(long_ago))
            .unwrap();
    }
    let before: Vec<_> = shots
        .iter()
        .map(|p| fs::metadata(p).unwrap().accessed().unwrap())
        .collect();
    run_scan(&t.root);
    run_scan(&t.root);
    for (p, b) in shots.iter().zip(before) {
        let after = fs::metadata(p).unwrap().accessed().unwrap();
        assert_eq!(after, b, "scan changed last-access time of {}", p.display());
    }
}

/// Removing a build folder changes the project folder's own time; that must
/// not make an old copy look like the one worked on most recently.
#[test]
fn removing_build_folders_is_not_project_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("dev/todo-app");
    let new = tmp.path().join("dev/todo-app-v2");
    age(&write(&old.join("package.json"), b"{}"), 60);
    write(&old.join("node_modules/x/index.js"), b"x");
    age(&write(&new.join("package.json"), b"{}"), 5);
    fs::remove_dir_all(old.join("node_modules")).unwrap();

    let idle = |p: &Path| {
        SystemTime::now()
            .duration_since(projects::last_activity(p))
            .unwrap()
            .as_secs()
            / DAY
    };
    assert_eq!(idle(&old), 60);
    assert_eq!(idle(&new), 5);

    let r = run_scan(&tmp.path().join("dev"));
    let sprawl = find_sprawl(&r.projects);
    assert_eq!(sprawl.len(), 1);
    assert_eq!(sprawl[0].keep.name, "todo-app-v2", "keeps the newer copy");
}

/// Screenshots that live inside a code project (PWA manifest images, store
/// listings) are part of it and must never be listed as clutter.
#[test]
fn screenshots_inside_projects_are_not_clutter() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Downloads");
    write(&root.join("aubibook/package.json"), b"{}");
    let manifest_shot = write(
        &root.join("aubibook/public/screenshots/wide-1-discover.png"),
        &png_bytes(1920, 1080),
    );
    age(&manifest_shot, 40);
    let loose = write(
        &root.join("Screenshot 2026-09-01 101010.png"),
        &png_bytes(1920, 1080),
    );
    age(&loose, 40);
    let r = run_scan(&root);
    assert_eq!(
        names(&r, Kind::Screenshot),
        vec!["Screenshot 2026-09-01 101010.png"]
    );
}

/// A stray marker file directly in a scanned folder must not hide the
/// projects inside it.
#[test]
fn marker_in_scanned_folder_does_not_hide_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Downloads");
    write(&root.join("pubspec.yaml"), b"name: stray");
    write(&root.join("shop/package.json"), b"{}");
    write(&root.join("tool/Cargo.toml"), b"[package]");
    let r = run_scan(&root);
    let mut names: Vec<&str> = r.projects.iter().map(|p| p.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["shop", "tool"]);
}
