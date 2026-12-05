//! End-to-end: run the real `fileclean` binary against a temp folder.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fileclean"))
}

#[test]
fn scan_json_and_dry_run_change_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let shots = tmp.path().join("Screenshots");
    std::fs::create_dir_all(&shots).unwrap();
    let file = shots.join("Screenshot 2020-01-01 000000.png");
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    png.extend(b"IHDR");
    png.extend(1920u32.to_be_bytes());
    png.extend(1080u32.to_be_bytes());
    png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&file, &png).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 86_400);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let out = bin()
        .args(["scan", "--json", "--root"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let items = v.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["candidate"]["kind"], "screenshot");
    assert_eq!(items[0]["decision"]["decision"], "recommend");

    let out = bin()
        .args(["clean", "--root"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Dry run"));
    assert!(file.exists(), "dry run must not delete");

    let out = bin()
        .args(["clean", "--execute", "--permanent", "--yes", "--root"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!file.exists(), "execute must delete");
}

#[test]
fn doctor_runs() {
    let out = bin().arg("doctor").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Installed apps"));
}
