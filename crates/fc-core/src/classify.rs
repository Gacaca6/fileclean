//! Classifiers: decide whether a single file is an installer or a screenshot,
//! and record the evidence.

use crate::installed::InstalledApps;
use crate::model::{Candidate, InstallStatus, Kind};
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

/// What the walker knows about a file before any content is read.
#[derive(Debug, Clone)]
pub struct FileEntry<'a> {
    pub path: &'a Path,
    /// Lower-case file name.
    pub lower: String,
    /// Lower-case extension without the dot.
    pub ext: String,
    pub size: u64,
    pub created: SystemTime,
    pub modified: SystemTime,
    pub accessed: Option<SystemTime>,
    pub cloud_only: bool,
}

impl<'a> FileEntry<'a> {
    pub fn new(path: &'a Path, md: &std::fs::Metadata) -> Self {
        let lower = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let modified = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        Self {
            path,
            lower,
            ext,
            size: md.len(),
            created: md.created().unwrap_or(modified),
            modified,
            accessed: md.accessed().ok(),
            cloud_only: crate::sys::is_cloud_only(md),
        }
    }

    fn stem(&self) -> String {
        self.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn candidate(&self, kind: Kind, confidence: f32, reasons: Vec<String>) -> Candidate {
        Candidate {
            path: self.path.to_path_buf(),
            kind,
            is_dir: false,
            size: self.size,
            created: self.created,
            modified: self.modified,
            accessed: self.accessed,
            confidence: confidence.clamp(0.0, 1.0),
            reasons,
            title: None,
            install_status: None,
            dimensions: None,
            cloud_only: self.cloud_only,
        }
    }
}

fn read_head(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let f = crate::sys::open_quiet(path).ok()?;
    let mut buf = Vec::new();
    f.take(limit).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    memchr::memmem::find(hay, needle).is_some()
}

/// Read a string such as `ProductName` from a PE's VS_VERSIONINFO resource.
///
/// Each entry is a `String` structure: `wLength`, `wValueLength`, `wType`
/// (u16 each), then `key\0` in UTF-16LE, padding, and the value. Installers
/// often contain the same key elsewhere (Advanced Installer's property table
/// has `ProductName` next to `ReallySuppress`), so only an occurrence whose
/// header matches its own length is accepted.
pub fn version_string(bytes: &[u8], key: &str) -> Option<String> {
    let mut needle = utf16le(key);
    needle.extend_from_slice(&[0, 0]);
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
    let pos = memchr::memmem::find_iter(bytes, &needle).find(|&pos| {
        if pos < 6 {
            return false;
        }
        let (len, value_len, kind) = (u16_at(pos - 6), u16_at(pos - 4), u16_at(pos - 2));
        if kind > 1 || value_len == 0 || value_len > 512 {
            return false;
        }
        // wValueLength counts UTF-16 units (or, for some writers, bytes);
        // allow a few bytes of alignment padding either way.
        let fixed = 6 + needle.len();
        [2 * value_len, value_len]
            .iter()
            .any(|v| len >= fixed + v && len <= fixed + v + 6)
    })?;
    let mut i = pos + needle.len();
    let mut padding = 0;
    while i + 1 < bytes.len() && bytes[i] == 0 && bytes[i + 1] == 0 && padding < 4 {
        i += 2;
        padding += 1;
    }
    let mut units = Vec::new();
    while i + 1 < bytes.len() && units.len() < 200 {
        let u = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    let s = String::from_utf16_lossy(&units).trim().to_string();
    (!s.is_empty() && s.chars().all(|c| !c.is_control())).then_some(s)
}

const INSTALLER_EXTS: &[&str] = &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle"];
const INSTALLER_NAME_HINTS: &[&str] = &[
    "setup",
    "install",
    "-x64",
    "_x64",
    "x86_64",
    "win64",
    "amd64",
    "-win",
    "_win",
    "bootstrapper",
];
const INSTALLER_ENGINES: &[(&str, &str)] = &[
    ("Inno Setup", "Inno Setup"),
    ("Nullsoft", "NSIS"),
    (".wixburn", "WiX"),
    ("InstallShield", "InstallShield"),
    ("Squirrel", "Squirrel"),
    ("Advanced Installer", "Advanced Installer"),
    ("7zS.sfx", "7-Zip SFX"),
];

/// Installer detection: extension, name, embedded installer engine,
/// version info, then "is this app already installed?".
pub fn classify_installer(e: &FileEntry, apps: &InstalledApps) -> Option<Candidate> {
    if !INSTALLER_EXTS.contains(&e.ext.as_str()) || e.size < 64 * 1024 {
        return None;
    }
    let mut conf = 0.0f32;
    let mut reasons = Vec::new();
    let mut product: Option<String> = None;

    if e.ext == "exe" {
        if INSTALLER_NAME_HINTS.iter().any(|h| e.lower.contains(h)) {
            conf += 0.35;
            reasons.push("File name looks like a setup program".to_string());
        }
        if !e.cloud_only {
            let bytes = read_head(e.path, 8 * 1024 * 1024)?;
            if !bytes.starts_with(b"MZ") {
                return None; // not a Windows program at all
            }
            if let Some((_, engine)) = INSTALLER_ENGINES.iter().find(|(sig, _)| {
                contains(&bytes, sig.as_bytes()) || contains(&bytes, &utf16le(sig))
            }) {
                conf += 0.5;
                reasons.push(format!("Built with the {engine} installer engine"));
            }
            let desc = version_string(&bytes, "FileDescription");
            product = version_string(&bytes, "ProductName");
            let describes_setup = [&desc, &product].iter().any(|v| {
                v.as_deref()
                    .map(|s| {
                        let l = s.to_lowercase();
                        l.contains("setup") || l.contains("install")
                    })
                    .unwrap_or(false)
            });
            if describes_setup {
                conf += 0.3;
                reasons.push(format!(
                    "Describes itself as “{}”",
                    desc.clone().or(product.clone()).unwrap_or_default()
                ));
            }
        }
    } else {
        conf += 0.7;
        reasons.push(format!("Windows installer package (.{})", e.ext));
    }

    if conf < 0.3 {
        return None;
    }

    let query = product.clone().unwrap_or_else(|| e.stem());
    let status = match apps.find(&query).or_else(|| apps.find(&e.stem())) {
        Some(app) => {
            reasons.insert(
                0,
                match &app.version {
                    Some(v) => format!("Already installed: {} {v}", app.name),
                    None => format!("Already installed: {}", app.name),
                },
            );
            InstallStatus::InstalledAlready
        }
        None => InstallStatus::NotInstalled,
    };

    let mut c = e.candidate(Kind::Installer, conf, reasons);
    c.title = product;
    c.install_status = Some(status);
    Some(c)
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
const SCREENSHOT_DIRS: &[&str] = &[
    "screenshots",
    "screen captures",
    "sharex",
    "greenshot",
    "lightshot",
];
const SCREENSHOT_PREFIXES: &[&str] = &[
    "screenshot",
    "screen shot",
    "screen_shot",
    "screencapture",
    "screen capture",
    "capture",
    "snip",
    "cleanshot",
    "scr_",
    "snapshot",
];

/// Resolutions of common displays (and their 125/150 % scaled sizes).
const DISPLAY_SIZES: &[(u32, u32)] = &[
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (1366, 768),
    (1536, 864),
    (1440, 900),
    (1280, 720),
    (1600, 900),
    (1280, 800),
    (1680, 1050),
    (1920, 1200),
    (2560, 1600),
    (2880, 1800),
    (3440, 1440),
    (2736, 1824),
    (2256, 1504),
    (3000, 2000),
    (2160, 1440),
    (2496, 1664),
    (1280, 1024),
    (1024, 768),
    (2048, 1152),
    (3024, 1964),
    (3456, 2234),
];

/// Pasted images in chat tools are saved as `image.png`, `image (3).png`, `image_12.png`.
fn generic_pasted_name(stem: &str) -> bool {
    let s = stem.trim();
    if s == "image" || s == "pasted image" || s.starts_with("pasted image ") {
        return true;
    }
    for prefix in ["image (", "image_", "image-", "image "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            let digits = rest.trim_end_matches(')');
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

/// Screenshot detection: folder, name, pixel size, absence of camera data.
/// Below this a picture is not listed as a screenshot at all.
const SCREENSHOT_MIN_CONF: f32 = 0.3;
/// Added when the image is exactly a common screen resolution.
const SCREEN_SIZE_BONUS: f32 = 0.2;

pub fn classify_screenshot(e: &FileEntry) -> Option<Candidate> {
    if !IMAGE_EXTS.contains(&e.ext.as_str()) {
        return None;
    }
    let mut conf = 0.0f32;
    let mut reasons = Vec::new();

    let in_shot_dir = e.path.parent().is_some_and(|p| {
        p.components().any(|c| {
            let s = c.as_os_str().to_string_lossy().to_lowercase();
            SCREENSHOT_DIRS.contains(&s.as_str())
        })
    });
    if in_shot_dir {
        conf += 0.45;
        reasons.push("Saved in a screenshots folder".to_string());
    }

    let stem = e.stem().to_lowercase();
    if SCREENSHOT_PREFIXES.iter().any(|p| stem.starts_with(p)) {
        conf += 0.45;
        reasons.push("Named like a screenshot".to_string());
    } else if generic_pasted_name(&stem) {
        conf += 0.35;
        reasons.push("Generic pasted-image name (common with AI chats)".to_string());
    }

    let parent_name = e
        .path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if parent_name == "desktop" || parent_name == "downloads" {
        conf += 0.05;
    }

    // Reading the header can add at most SCREEN_SIZE_BONUS. If the name and
    // folder alone cannot reach the threshold even with it, stop here and
    // skip the read: project folders hold thousands of web images.
    if conf + SCREEN_SIZE_BONUS < SCREENSHOT_MIN_CONF {
        return None;
    }

    let mut dims = None;
    if !e.cloud_only {
        // One read of the first 128 KB gives both the image size and any
        // EXIF block, without touching the file's last-access time.
        if let Some(head) = read_head(e.path, 128 * 1024) {
            if let Ok(sz) = imagesize::blob_size(&head) {
                let (w, h) = (sz.width as u32, sz.height as u32);
                dims = Some((w, h));
                if DISPLAY_SIZES.contains(&(w, h)) {
                    conf += SCREEN_SIZE_BONUS;
                    reasons.push(format!("Exactly a screen resolution ({w}×{h})"));
                }
            }
            let camera = match e.ext.as_str() {
                "jpg" | "jpeg" => contains(&head, b"Exif\0\0"),
                "png" => contains(&head, b"eXIf"),
                _ => false,
            };
            if camera {
                conf -= 0.35;
                reasons.push("Has camera EXIF data (probably a photo)".to_string());
            }
        }
    }

    if conf < SCREENSHOT_MIN_CONF {
        return None;
    }
    let mut c = e.candidate(Kind::Screenshot, conf, reasons);
    c.dimensions = dims;
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_version_strings() {
        // An Advanced Installer-style property table: the key appears with
        // no String header in front of it. This must be ignored.
        let mut blob = vec![0u8; 16];
        blob.extend(utf16le("ProductName"));
        blob.extend([0, 0]);
        blob.extend(utf16le("ReallySuppress"));
        blob.extend([0, 0]);
        assert_eq!(version_string(&blob, "ProductName"), None);

        // The real VS_VERSIONINFO entry later in the file.
        blob.extend(version_entry("ProductName", "Acme Studio"));
        assert_eq!(
            version_string(&blob, "ProductName").as_deref(),
            Some("Acme Studio")
        );
        assert_eq!(version_string(&blob, "FileDescription"), None);
    }

    /// A `String` structure as the resource compiler writes it.
    fn version_entry(key: &str, value: &str) -> Vec<u8> {
        let mut body = utf16le(key);
        body.extend([0, 0, 0, 0]); // terminator + padding
        body.extend(utf16le(value));
        body.extend([0, 0]);
        let value_units = value.encode_utf16().count() + 1;
        let mut v = Vec::new();
        v.extend(((6 + body.len()) as u16).to_le_bytes());
        v.extend((value_units as u16).to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(body);
        v
    }

    #[test]
    fn pasted_names() {
        assert!(generic_pasted_name("image"));
        assert!(generic_pasted_name("image (3)"));
        assert!(generic_pasted_name("image_12"));
        assert!(!generic_pasted_name("imagery"));
        assert!(!generic_pasted_name("image of cat"));
    }
}
