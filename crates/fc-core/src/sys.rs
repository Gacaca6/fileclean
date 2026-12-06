//! Operating-system specifics: registry, file attributes, known folders.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};

/// Open a file for reading without changing its last-access time.
///
/// Windows updates "last opened" whenever a file is read, so reading a
/// screenshot's header during a scan would make the next scan think the user
/// had just opened it. `SetFileTime` with an all-ones access time tells NTFS
/// not to update it for reads through this handle. Falls back to a plain
/// open where that is not allowed.
pub fn open_quiet(path: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        #[repr(C)]
        struct FileTime {
            low: u32,
            high: u32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn SetFileTime(
                file: *mut std::ffi::c_void,
                creation: *const FileTime,
                access: *const FileTime,
                write: *const FileTime,
            ) -> i32;
        }
        const GENERIC_READ: u32 = 0x8000_0000;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
        const SHARE_ALL: u32 = 0x7;
        if let Ok(f) = std::fs::OpenOptions::new()
            .access_mode(GENERIC_READ | FILE_WRITE_ATTRIBUTES)
            .share_mode(SHARE_ALL)
            .open(path)
        {
            let keep = FileTime {
                low: u32::MAX,
                high: u32::MAX,
            };
            // SAFETY: the handle is open for the lifetime of `f`, and the
            // null pointers mean "leave this time unchanged".
            unsafe {
                SetFileTime(f.as_raw_handle(), std::ptr::null(), &keep, std::ptr::null());
            }
            return Ok(f);
        }
    }
    File::open(path)
}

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

/// A local fixed disk and its space.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Drive {
    /// `C:\`
    pub root: PathBuf,
    pub total: u64,
    pub free: u64,
}

/// Space on the disk holding `path`, as `(total, free)` bytes.
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                dir: *const u16,
                free_to_caller: *mut u64,
                total: *mut u64,
                total_free: *mut u64,
            ) -> i32;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        // SAFETY: `wide` is NUL-terminated and the out-pointers are valid.
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
        (ok != 0).then_some((total, avail))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Every local fixed disk (no USB sticks, network or optical drives).
pub fn fixed_drives() -> Vec<Drive> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        const DRIVE_FIXED: u32 = 3;
        // SAFETY: no arguments; returns a bitmask of drive letters.
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .filter_map(|i| {
                let root = PathBuf::from(format!("{}:\\", (b'A' + i) as char));
                let wide: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
                // SAFETY: `wide` is a NUL-terminated root path.
                if unsafe { GetDriveTypeW(wide.as_ptr()) } != DRIVE_FIXED {
                    return None;
                }
                let (total, free) = disk_space(&root)?;
                Some(Drive { root, total, free })
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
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
