//! The rules that decide which paths FileClean may never touch.

use std::path::{Component, Path, PathBuf};

/// Case-insensitive, separator-normalised form of a path used for comparisons.
/// `C:\Users\A` → `c:/users/a`, `C:\` → `c:/`.
pub fn norm(p: &Path) -> String {
    let mut s = String::new();
    for c in p.components() {
        match c {
            Component::Prefix(pre) => s.push_str(&pre.as_os_str().to_string_lossy().to_lowercase()),
            Component::RootDir => s.push('/'),
            Component::CurDir => {}
            Component::ParentDir => {
                if !s.ends_with('/') {
                    s.push('/');
                }
                s.push_str("..");
            }
            Component::Normal(x) => {
                if !s.is_empty() && !s.ends_with('/') {
                    s.push('/');
                }
                s.push_str(&x.to_string_lossy().to_lowercase());
            }
        }
    }
    // Windows verbatim prefixes (\\?\C:) normalise to the same thing as C:.
    s.trim_start_matches(r"\\?\").to_string()
}

/// True if `child` is `parent` or lies inside it.
pub fn is_within(child: &Path, parent: &Path) -> bool {
    let c = norm(child);
    let mut p = norm(parent);
    if c == p {
        return true;
    }
    if !p.ends_with('/') {
        p.push('/');
    }
    c.starts_with(&p)
}

/// System locations that are never scanned into and never acted on.
pub fn default_protected() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        for var in [
            "SystemRoot",
            "windir",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "ProgramData",
        ] {
            if let Some(v) = std::env::var_os(var) {
                out.push(PathBuf::from(v));
            }
        }
        for (var, sub) in [("APPDATA", "Microsoft"), ("LOCALAPPDATA", "Microsoft")] {
            if let Some(v) = std::env::var_os(var) {
                out.push(PathBuf::from(v).join(sub));
            }
        }
    }
    #[cfg(not(windows))]
    {
        for p in [
            "/bin", "/boot", "/etc", "/lib", "/sbin", "/usr", "/System", "/Library",
        ] {
            out.push(PathBuf::from(p));
        }
    }
    out
}

/// Holds the scan roots and protected list, and answers "may we act on this?".
#[derive(Debug, Clone)]
pub struct Guard {
    roots: Vec<PathBuf>,
    protected: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Guard {
    pub fn new(roots: &[PathBuf]) -> Self {
        Self {
            roots: roots.to_vec(),
            protected: default_protected(),
            home: directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()),
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// System folder, or anything inside a `.git` directory.
    pub fn is_protected(&self, p: &Path) -> bool {
        if p.components()
            .any(|c| matches!(c, Component::Normal(x) if x.eq_ignore_ascii_case(".git")))
        {
            return true;
        }
        self.protected.iter().any(|prot| is_within(p, prot))
    }

    /// Every check a path must pass before it is deleted or moved.
    pub fn check_action_target(&self, p: &Path) -> Result<(), String> {
        if p.parent().is_none() || p.file_name().is_none() {
            return Err("refusing to act on a drive root".into());
        }
        let n = norm(p);
        if !self.roots.iter().any(|r| is_within(p, r) && n != norm(r)) {
            return Err("outside the folders you chose to scan".into());
        }
        if self.is_protected(p) {
            return Err("protected system location".into());
        }
        if let Some(h) = &self.home {
            if n == norm(h) {
                return Err("refusing to act on your home folder".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn within_is_component_aware() {
        assert!(is_within(Path::new("/a/b/c"), Path::new("/a/b")));
        assert!(is_within(Path::new("/a/b"), Path::new("/a/b")));
        assert!(!is_within(Path::new("/a/bc"), Path::new("/a/b")));
        assert!(is_within(Path::new("/a"), Path::new("/")));
    }

    #[cfg(windows)]
    #[test]
    fn within_is_case_insensitive_on_windows() {
        assert!(is_within(
            Path::new(r"C:\Users\Me\Downloads\x.exe"),
            Path::new(r"c:\users\me\downloads")
        ));
        assert!(is_within(
            Path::new(r"C:\Windows\System32"),
            Path::new(r"C:\")
        ));
    }

    #[test]
    fn guard_rejects_outside_root_and_root_itself() {
        let root = std::env::temp_dir().join("fc-guard-root");
        let g = Guard::new(std::slice::from_ref(&root));
        assert!(g.check_action_target(&root.join("file.png")).is_ok());
        assert!(g.check_action_target(&root).is_err());
        assert!(g
            .check_action_target(&std::env::temp_dir().join("other.png"))
            .is_err());
        assert!(g
            .check_action_target(&root.join("proj").join(".git").join("HEAD"))
            .is_err());
    }
}
