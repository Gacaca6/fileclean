//! Operating-system specifics: registry, file attributes, known folders.

use std::fs::Metadata;
use std::path::PathBuf;

/// `FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`
#[cfg(windows)]
const CLOUD_ATTRS: u32 = 0x0000_1000 | 0x0004_0000 | 0x0040_0000;

/// True for OneDrive-style placeholders whose bytes are not on disk.
/// Reading them would trigger a download, so classifiers only use the name.
pub fn is_cloud_only(md: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & CLOUD_ATTRS != 0
    }
    #[cfg(not(windows))]
    {
        let _ = md;
        false
    }
}

/// True for junctions and other link-like reparse points (but not OneDrive
/// placeholders, which `read_link` cannot resolve).
pub fn is_reparse_link(path: &std::path::Path, md: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & 0x400 != 0 && std::fs::read_link(path).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (path, md);
        false
    }
}

/// `(DisplayName, DisplayVersion)` of every program in the Uninstall keys.
pub fn installed_programs() -> Vec<(String, Option<String>)> {
    #[cfg(windows)]
    {
        use winreg::enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        };
        use winreg::RegKey;

        let path = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        let mut out = Vec::new();
        for (hive, flags) in [
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
            (HKEY_CURRENT_USER, KEY_READ),
        ] {
            let root = RegKey::predef(hive);
            let Ok(key) = root.open_subkey_with_flags(path, flags) else {
                continue;
            };
            for name in key.enum_keys().flatten() {
                let Ok(sub) = key.open_subkey_with_flags(&name, flags) else {
                    continue;
                };
                let Ok(display) = sub.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                let version = sub.get_value::<String, _>("DisplayVersion").ok();
                out.push((display, version));
            }
        }
        out.sort();
        out.dedup();
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Whether NTFS records last-access times on this machine.
/// `None` when unknown (non-Windows, or the registry value is missing).
pub fn last_access_tracking() -> Option<bool> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let key = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\FileSystem")
            .ok()?;
        let v: u32 = key.get_value("NtfsDisableLastAccessUpdate").ok()?;
        // Low bit set = updates disabled (0x80000001 = system-managed, disabled).
        Some(v & 1 == 0)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Downloads, Desktop and the Screenshots folder (Windows known folders).
pub fn default_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(u) = directories::UserDirs::new() {
        if let Some(d) = u.download_dir() {
            out.push(d.to_path_buf());
        }
        if let Some(d) = u.desktop_dir() {
            out.push(d.to_path_buf());
        }
        if let Some(p) = u.picture_dir() {
            let shots = p.join("Screenshots");
            if shots.is_dir() {
                out.push(shots);
            }
        }
    }
    out.retain(|p| p.is_dir());
    out.dedup();
    out
}

/// Open Explorer with the file selected.
pub fn reveal_in_explorer(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// Open a file with its default application.
pub fn open_file(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}
