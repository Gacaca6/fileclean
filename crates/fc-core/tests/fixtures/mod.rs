//! Builds realistic fixture trees on disk for the integration tests.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const DAY: u64 = 86_400;

/// A minimal PNG: signature + IHDR with the given size (enough for header parsers).
pub fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    v.extend(13u32.to_be_bytes());
    v.extend(b"IHDR");
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    v.extend([8, 6, 0, 0, 0]);
    v.extend([0, 0, 0, 0]); // CRC (not checked by header readers)
    v.resize(v.len() + 512, 0);
    v
}

/// JPEG start with an EXIF block, like a phone photo.
pub fn camera_jpeg() -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x20];
    v.extend(b"Exif\0\0");
    v.extend(b"MM\0*Canon EOS");
    v.resize(v.len() + 256, 0);
    v.extend([0xFF, 0xD9]);
    v
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

/// Fake Windows program: MZ header, optional installer-engine marker, version info.
pub fn exe_bytes(engine_marker: Option<&str>, product: Option<&str>, size: usize) -> Vec<u8> {
    let mut v = b"MZ".to_vec();
    v.resize(v.len() + 1024, 0);
    if let Some(m) = engine_marker {
        v.extend(m.as_bytes());
        v.resize(v.len() + 64, 0);
    }
    if let Some(p) = product {
        // A VS_VERSIONINFO `String` entry: wLength, wValueLength, wType=1,
        // key, terminator + padding, value, terminator.
        let mut body = utf16("ProductName");
        body.extend([0, 0, 0, 0]);
        body.extend(utf16(p));
        body.extend([0, 0]);
        v.extend(((6 + body.len()) as u16).to_le_bytes());
        v.extend(((p.encode_utf16().count() + 1) as u16).to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(body);
    }
    if v.len() < size {
        v.resize(size, 0xAB);
    }
    v
}

pub fn write(path: &Path, bytes: &[u8]) -> PathBuf {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

/// Set the modification time `days` in the past.
pub fn age(path: &Path, days: u64) {
    let t = SystemTime::now() - Duration::from_secs(days * DAY);
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(t).unwrap();
}

/// Create a directory junction (Windows) — returns false where unsupported.
pub fn junction(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    {
        // mklink only understands backslashes.
        let win = |p: &Path| p.to_string_lossy().replace('/', "\\");
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(win(link))
            .arg(win(target))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

pub struct Tree {
    pub _tmp: tempfile::TempDir,
    pub root: PathBuf,
    pub outside: PathBuf,
    pub junction_made: bool,
}

/// The standard fixture: a fake user folder with every kind of clutter.
pub fn standard_tree() -> Tree {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("user");
    let outside = tmp.path().join("outside");

    // Screenshots
    let s1 = write(
        &root.join("Screenshots/Screenshot 2026-01-04 101010.png"),
        &png_bytes(1920, 1080),
    );
    age(&s1, 40);
    let s2 = write(
        &root.join("Desktop/Screenshot 2026-11-30 090000.png"),
        &png_bytes(2560, 1440),
    );
    age(&s2, 2); // too recent
    let s3 = write(&root.join("Downloads/image (3).png"), &png_bytes(800, 600));
    age(&s3, 30);
    let photo = write(&root.join("Pictures/IMG_1234.jpg"), &camera_jpeg());
    age(&photo, 90);
    let shot_photo = write(&root.join("Screenshots/holiday.jpg"), &camera_jpeg());
    age(&shot_photo, 90);

    // Installers
    let i1 = write(
        &root.join("Downloads/AcmeStudioSetup-x64.exe"),
        &exe_bytes(
            Some("Nullsoft Install System"),
            Some("Acme Studio"),
            128 * 1024,
        ),
    );
    age(&i1, 20);
    let i2 = write(
        &root.join("Downloads/OtherToolInstaller.exe"),
        &exe_bytes(Some("Inno Setup"), Some("Other Tool"), 100 * 1024),
    );
    age(&i2, 90);
    let i3 = write(
        &root.join("Downloads/node-v20.10.0-x64.msi"),
        &filled(0xD0, 80 * 1024),
    );
    age(&i3, 10);
    write(
        &root.join("Downloads/portable-tool.exe"),
        &exe_bytes(None, Some("Portable Tool"), 100 * 1024),
    );
    write(
        &root.join("Downloads/fake-setup.exe"),
        &filled(b'x', 100 * 1024),
    ); // not a PE
    write(
        &root.join("Downloads/tiny-setup.exe"),
        &exe_bytes(Some("Inno Setup"), None, 2048),
    );

    // Projects
    write(&root.join("dev/todo-app/package.json"), b"{}");
    write(
        &root.join("dev/todo-app/node_modules/left-pad/index.js"),
        &filled(b'a', 4096),
    );
    write(
        &root.join("dev/todo-app/.git/HEAD"),
        b"ref: refs/heads/main",
    );
    write(&root.join("dev/todo-app-v2/package.json"), b"{}");
    write(&root.join("dev/todo-app-v2/src/index.ts"), b"export {}");
    write(&root.join("dev/rusty/Cargo.toml"), b"[package]");
    write(
        &root.join("dev/rusty/target/debug/rusty.exe"),
        &filled(0u8, 8192),
    );
    write(
        &root.join("dev/notes/target/readme.txt"),
        b"not a rust project",
    );

    // Something outside the root, reachable only through a junction.
    write(
        &outside.join("Screenshot secret.png"),
        &png_bytes(1920, 1080),
    );
    let junction_made = junction(&root.join("Desktop/link-to-outside"), &outside);

    Tree {
        _tmp: tmp,
        root,
        outside,
        junction_made,
    }
}

pub fn filled(byte: u8, len: usize) -> Vec<u8> {
    vec![byte; len]
}
