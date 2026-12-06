//! Where the space went: a size tree of a whole drive or folder.
//!
//! Read-only. Folders are walked in parallel; links and junctions are never
//! followed, and cloud-only placeholders count as zero because their bytes are
//! not on this disk. Folders smaller than [`SpaceOptions::min_keep`] are
//! folded into their parent's `other_bytes` so a whole drive fits in memory.

use crate::safety::{default_protected, is_within};
use rayon::prelude::*;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

#[derive(Debug, Clone, Serialize)]
pub struct SpaceNode {
    pub name: String,
    pub path: PathBuf,
    /// Everything below this folder, files included.
    pub bytes: u64,
    pub files: u64,
    /// Kept subfolders, largest first.
    pub children: Vec<SpaceNode>,
    /// Files directly in this folder plus subfolders too small to keep.
    pub other_bytes: u64,
    /// Windows, Program Files and similar: shown, never acted on.
    pub system: bool,
    /// The folder could not be read (access denied …).
    pub unreadable: bool,
}

impl SpaceNode {
    /// The node at `path`, searching down from here.
    pub fn find(&self, path: &Path) -> Option<&SpaceNode> {
        if self.path == path {
            return Some(self);
        }
        self.children
            .iter()
            .find(|c| is_within(path, &c.path))
            .and_then(|c| c.find(path))
    }

    /// The `n` largest folders anywhere below this one that have no kept
    /// subfolder making up most of their size, so "Downloads" is not listed
    /// just because one project inside it is big.
    pub fn hotspots(&self, n: usize) -> Vec<&SpaceNode> {
        let mut out = Vec::new();
        fn visit<'a>(node: &'a SpaceNode, out: &mut Vec<&'a SpaceNode>) {
            let dominated = node
                .children
                .first()
                .is_some_and(|c| c.bytes * 10 >= node.bytes * 6);
            if !dominated && !node.system {
                out.push(node);
            }
            for c in &node.children {
                visit(c, out);
            }
        }
        for c in &self.children {
            visit(c, &mut out);
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        out.truncate(n);
        out
    }
}

#[derive(Debug, Clone)]
pub struct SpaceOptions {
    /// Subfolders smaller than this are folded into their parent.
    pub min_keep: u64,
}

impl Default for SpaceOptions {
    fn default() -> Self {
        Self {
            min_keep: 8 * 1024 * 1024,
        }
    }
}

/// Live counters a UI can read while a scan runs.
#[derive(Debug, Default)]
pub struct SpaceProgress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SpaceStats {
    pub files: u64,
    pub dirs: u64,
    pub links_skipped: u64,
    pub unreadable: u64,
    pub elapsed_ms: u128,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpaceScan {
    pub root: SpaceNode,
    pub stats: SpaceStats,
}

struct Ctx<'a> {
    opts: &'a SpaceOptions,
    cancel: &'a AtomicBool,
    progress: &'a SpaceProgress,
    protected: Vec<PathBuf>,
    links: AtomicU64,
    unreadable: AtomicU64,
}

/// Size everything under `root`.
pub fn scan_space(
    root: &Path,
    opts: &SpaceOptions,
    cancel: &AtomicBool,
    progress: &SpaceProgress,
) -> SpaceScan {
    let started = Instant::now();
    let ctx = Ctx {
        opts,
        cancel,
        progress,
        protected: default_protected(),
        links: AtomicU64::new(0),
        unreadable: AtomicU64::new(0),
    };
    let mut node = walk(root.to_path_buf(), &ctx);
    if node.name.is_empty() {
        node.name = root.display().to_string();
    }
    let stats = SpaceStats {
        files: progress.files.load(Ordering::Relaxed),
        dirs: progress.dirs.load(Ordering::Relaxed),
        links_skipped: ctx.links.load(Ordering::Relaxed),
        unreadable: ctx.unreadable.load(Ordering::Relaxed),
        elapsed_ms: started.elapsed().as_millis(),
        cancelled: cancel.load(Ordering::Relaxed),
    };
    SpaceScan { root: node, stats }
}

fn walk(path: PathBuf, ctx: &Ctx) -> SpaceNode {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let system = ctx.protected.iter().any(|p| is_within(&path, p));
    let mut node = SpaceNode {
        name,
        path,
        bytes: 0,
        files: 0,
        children: Vec::new(),
        other_bytes: 0,
        system,
        unreadable: false,
    };
    ctx.progress.dirs.fetch_add(1, Ordering::Relaxed);
    if ctx.cancel.load(Ordering::Relaxed) {
        return node;
    }
    let rd = match std::fs::read_dir(&node.path) {
        Ok(rd) => rd,
        Err(_) => {
            node.unreadable = true;
            ctx.unreadable.fetch_add(1, Ordering::Relaxed);
            return node;
        }
    };
    let mut subdirs = Vec::new();
    let mut local = 0u64;
    let mut files = 0u64;
    for entry in rd.flatten() {
        // On Windows the type and metadata come from the directory listing
        // itself, so this costs no extra disk access per file.
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            // Symlinks and junctions (name-surrogate reparse points).
            ctx.links.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if ft.is_dir() {
            subdirs.push(entry.path());
        } else if let Ok(md) = entry.metadata() {
            if !crate::sys::is_cloud_only(&md) {
                local += md.len();
            }
            files += 1;
        }
    }
    ctx.progress.files.fetch_add(files, Ordering::Relaxed);
    ctx.progress.bytes.fetch_add(local, Ordering::Relaxed);

    let children: Vec<SpaceNode> = subdirs.into_par_iter().map(|d| walk(d, ctx)).collect();

    node.bytes = local;
    node.files = files;
    node.other_bytes = local;
    for c in children {
        node.bytes += c.bytes;
        node.files += c.files;
        if c.bytes >= ctx.opts.min_keep {
            node.children.push(c);
        } else {
            node.other_bytes += c.bytes;
        }
    }
    node.children.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sizes_add_up_and_small_folders_fold_into_parent() {
        let t = tempfile::tempdir().unwrap();
        let big = t.path().join("big");
        let small = t.path().join("small");
        fs::create_dir_all(big.join("inner")).unwrap();
        fs::create_dir_all(&small).unwrap();
        fs::write(big.join("inner").join("a.bin"), vec![0u8; 3000]).unwrap();
        fs::write(big.join("b.bin"), vec![0u8; 1000]).unwrap();
        fs::write(small.join("c.bin"), vec![0u8; 10]).unwrap();
        fs::write(t.path().join("d.bin"), vec![0u8; 5]).unwrap();

        let opts = SpaceOptions { min_keep: 100 };
        let s = scan_space(
            t.path(),
            &opts,
            &AtomicBool::new(false),
            &SpaceProgress::default(),
        );
        assert_eq!(s.root.bytes, 4015);
        assert_eq!(s.root.files, 4);
        assert_eq!(s.root.children.len(), 1, "small/ is below min_keep");
        assert_eq!(s.root.children[0].name, "big");
        assert_eq!(s.root.children[0].bytes, 4000);
        assert_eq!(s.root.other_bytes, 15);
        assert_eq!(s.stats.files, 4);
        assert!(s.root.find(&big.join("inner")).is_some());
    }

    #[test]
    fn hotspots_skip_folders_dominated_by_one_child() {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("downloads").join("proj");
        fs::create_dir_all(proj.join("node_modules")).unwrap();
        fs::write(proj.join("node_modules").join("x"), vec![0u8; 9000]).unwrap();
        fs::write(proj.join("main.js"), vec![0u8; 100]).unwrap();
        let s = scan_space(
            t.path(),
            &SpaceOptions { min_keep: 1 },
            &AtomicBool::new(false),
            &SpaceProgress::default(),
        );
        let hot = s.root.hotspots(3);
        assert_eq!(hot[0].name, "node_modules");
        assert!(hot.iter().all(|n| n.name != "downloads"));
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        let t = tempfile::tempdir().unwrap();
        let target = t.path().join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("f"), vec![0u8; 500]).unwrap();
        let link = t.path().join("link");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let s = scan_space(
            t.path(),
            &SpaceOptions { min_keep: 1 },
            &AtomicBool::new(false),
            &SpaceProgress::default(),
        );
        assert_eq!(s.root.bytes, 500, "the junction must not be counted twice");
        assert_eq!(s.stats.links_skipped, 1);
    }
}
