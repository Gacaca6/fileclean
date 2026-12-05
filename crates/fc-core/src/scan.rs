//! The scanning engine: walks the roots, never follows links or junctions,
//! skips protected folders, and streams candidates as it finds them.

use crate::classify::{classify_installer, classify_screenshot, FileEntry};
use crate::installed::InstalledApps;
use crate::model::{Candidate, Kind};
use crate::projects::{self, Project, ProjectCollector, ProjectLookup};
use crate::safety::Guard;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub kinds: Vec<Kind>,
    pub max_depth: usize,
}

impl ScanOptions {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            kinds: Kind::ALL.to_vec(),
            max_depth: 16,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ScanEvent {
    Progress {
        files: u64,
        dirs: u64,
        current: PathBuf,
    },
    Found(Candidate),
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScanStats {
    pub files: u64,
    pub dirs: u64,
    pub links_skipped: u64,
    pub protected_skipped: u64,
    pub errors: u64,
    pub elapsed_ms: u128,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScanReport {
    pub candidates: Vec<Candidate>,
    pub projects: Vec<Project>,
    /// First 200 problems (access denied, vanished files …).
    pub issues: Vec<String>,
    pub stats: ScanStats,
}

const PROGRESS_EVERY: u64 = 256;
const PROGRESS_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);

/// Total size of a folder's files. Links are counted, never followed.
pub fn dir_size(dir: &Path, cancel: &AtomicBool) -> u64 {
    let mut total = 0u64;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if entry.file_type().is_file() {
            if let Ok(md) = entry.metadata() {
                total += md.len();
            }
        }
    }
    total
}

pub fn scan(
    opts: &ScanOptions,
    apps: &InstalledApps,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(ScanEvent),
) -> ScanReport {
    let started = Instant::now();
    // Progress goes out every PROGRESS_EVERY files and also at least every
    // PROGRESS_INTERVAL, so long runs of folders never look frozen.
    let mut last_progress = Instant::now();
    let guard = Guard::new(&opts.roots);
    let want = |k: Kind| opts.kinds.contains(&k);
    let mut report = ScanReport::default();
    let mut collector = ProjectCollector::default();
    let mut lookup = ProjectLookup::default();
    let issue = |report: &mut ScanReport, msg: String| {
        report.stats.errors += 1;
        if report.issues.len() < 200 {
            report.issues.push(msg);
        }
    };

    'roots: for root in &opts.roots {
        if !root.is_dir() {
            issue(&mut report, format!("{}: folder not found", root.display()));
            continue;
        }
        let mut it = WalkDir::new(root)
            .follow_links(false)
            .max_depth(opts.max_depth)
            .into_iter();
        loop {
            let entry = match it.next() {
                None => break,
                Some(Ok(e)) => e,
                Some(Err(err)) => {
                    issue(&mut report, err.to_string());
                    continue;
                }
            };
            if cancel.load(Ordering::Relaxed) {
                report.stats.cancelled = true;
                break 'roots;
            }
            let path = entry.path();
            if last_progress.elapsed() >= PROGRESS_INTERVAL {
                last_progress = Instant::now();
                on_event(ScanEvent::Progress {
                    files: report.stats.files,
                    dirs: report.stats.dirs,
                    current: path.to_path_buf(),
                });
            }

            // Symlinks and junctions: never followed, never classified.
            if entry.depth() > 0 && is_link(&entry) {
                report.stats.links_skipped += 1;
                continue;
            }

            let lower = entry.file_name().to_string_lossy().to_lowercase();

            if entry.file_type().is_dir() {
                report.stats.dirs += 1;
                if entry.depth() == 0 {
                    continue;
                }
                if lower == ".git" {
                    if let Some(parent) = path.parent() {
                        collector.mark_git(parent);
                    }
                    it.skip_current_dir();
                    continue;
                }
                if guard.is_protected(path) {
                    report.stats.protected_skipped += 1;
                    it.skip_current_dir();
                    continue;
                }
                if let Some(label) = projects::artifact_kind(path, &lower) {
                    if want(Kind::BuildArtifact) {
                        let c = artifact_candidate(path, label, cancel);
                        on_event(ScanEvent::Found(c.clone()));
                        report.candidates.push(c);
                    }
                    it.skip_current_dir();
                    continue;
                }
                if projects::is_heavy_dir(&lower) {
                    it.skip_current_dir();
                    continue;
                }
                continue;
            }

            if !entry.file_type().is_file() {
                continue;
            }
            report.stats.files += 1;
            if report.stats.files % PROGRESS_EVERY == 0 {
                last_progress = Instant::now();
                on_event(ScanEvent::Progress {
                    files: report.stats.files,
                    dirs: report.stats.dirs,
                    current: path.to_path_buf(),
                });
            }

            if let (Some(stack), Some(parent)) = (projects::marker_for_file(&lower), path.parent())
            {
                collector.mark_stack(parent, stack);
            }

            let md = match entry.metadata() {
                Ok(m) => m,
                Err(err) => {
                    issue(&mut report, format!("{}: {err}", path.display()));
                    continue;
                }
            };
            let fe = FileEntry::new(path, &md);
            let found = if want(Kind::Installer) {
                classify_installer(&fe, apps)
            } else {
                None
            }
            .or_else(|| {
                if want(Kind::Screenshot) {
                    classify_screenshot(&fe)
                } else {
                    None
                }
            });
            // Pictures inside a code project (store screenshots, PWA
            // manifest images, docs) belong to it; they are not clutter.
            let found = found.filter(|c| {
                c.kind != Kind::Screenshot || lookup.project_of(path, root).is_none()
            });
            if let Some(c) = found {
                on_event(ScanEvent::Found(c.clone()));
                report.candidates.push(c);
            }
        }
    }

    let artifacts: Vec<Candidate> = report
        .candidates
        .iter()
        .filter(|c| c.kind == Kind::BuildArtifact)
        .cloned()
        .collect();
    report.projects = collector.finish(&opts.roots, &artifacts);
    report.stats.elapsed_ms = started.elapsed().as_millis();
    on_event(ScanEvent::Progress {
        files: report.stats.files,
        dirs: report.stats.dirs,
        current: PathBuf::new(),
    });
    report
}

/// Symlinks and junctions. Junctions are reparse points that `read_link`
/// resolves; OneDrive/cloud folders are reparse points it does not, and those
/// are scanned normally.
fn is_link(entry: &walkdir::DirEntry) -> bool {
    if entry.path_is_symlink() || entry.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if let Ok(md) = entry.metadata() {
            if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return std::fs::read_link(entry.path()).is_ok();
            }
        }
    }
    false
}

fn artifact_candidate(dir: &Path, label: &str, cancel: &AtomicBool) -> Candidate {
    let project = dir.parent().unwrap_or(dir);
    let activity = projects::last_activity(project);
    let project_name = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Candidate {
        path: dir.to_path_buf(),
        kind: Kind::BuildArtifact,
        is_dir: true,
        size: dir_size(dir, cancel),
        created: activity,
        modified: activity,
        accessed: None,
        confidence: 1.0,
        reasons: vec![
            format!("{label} of “{project_name}”"),
            "Recreated automatically by the next build/install".to_string(),
        ],
        title: Some(format!("{project_name} · {label}")),
        install_status: None,
        dimensions: None,
        cloud_only: false,
    }
}

/// Convenience for callers that just want "now".
pub fn now() -> SystemTime {
    SystemTime::now()
}
