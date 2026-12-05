//! The only code in FileClean that deletes or moves anything.
//!
//! An [`ExecutionPlan`] is built from what the user ticked. It can only be run
//! after it becomes a [`ConfirmedPlan`], which needs a [`UserConfirmation`].
//! Before each action the file is checked again: if it changed, moved, became a
//! link, or falls outside the scanned folders, it is skipped.

use crate::journal::{Journal, JournalEntry};
use crate::model::Candidate;
use crate::safety::Guard;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    /// Recoverable from the Recycle Bin.
    #[default]
    RecycleBin,
    /// Removed from disk immediately. Frees space but is not secure erasure.
    Permanent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ActionKind {
    Delete(DeleteMode),
    /// Move into this folder (keeping the name).
    MoveInto(PathBuf),
}

#[derive(Debug, Clone)]
pub struct PlannedAction {
    pub path: PathBuf,
    pub is_dir: bool,
    pub expected_size: u64,
    pub expected_modified: Option<SystemTime>,
    pub action: ActionKind,
}

impl PlannedAction {
    pub fn delete(c: &Candidate, mode: DeleteMode) -> Self {
        Self {
            path: c.path.clone(),
            is_dir: c.is_dir,
            expected_size: c.size,
            expected_modified: if c.is_dir { None } else { Some(c.modified) },
            action: ActionKind::Delete(mode),
        }
    }

    pub fn move_into(path: PathBuf, is_dir: bool, size: u64, dest_dir: PathBuf) -> Self {
        Self {
            path,
            is_dir,
            expected_size: size,
            expected_modified: None,
            action: ActionKind::MoveInto(dest_dir),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecutionPlan {
    roots: Vec<PathBuf>,
    items: Vec<PlannedAction>,
}

/// Proof that a person confirmed the plan. Construct it only in UI code, right
/// after the user pressed the confirm control or typed "yes".
#[derive(Debug)]
pub struct UserConfirmation {
    _private: (),
}

impl UserConfirmation {
    pub fn from_user_input() -> Self {
        Self { _private: () }
    }
}

#[derive(Debug)]
pub struct ConfirmedPlan(ExecutionPlan);

impl ExecutionPlan {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            items: Vec::new(),
        }
    }
    pub fn push(&mut self, a: PlannedAction) {
        self.items.push(a);
    }
    pub fn items(&self) -> &[PlannedAction] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.expected_size).sum()
    }
    pub fn confirm(self, _proof: UserConfirmation) -> ConfirmedPlan {
        ConfirmedPlan(self)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Outcome {
    pub done: Vec<PathBuf>,
    pub bytes: u64,
    pub skipped: Vec<(PathBuf, String)>,
    pub failed: Vec<(PathBuf, String)>,
}

fn clear_readonly(p: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(p)?;
    let mut perms = md.permissions();
    if perms.readonly() {
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(p, perms)?;
    }
    Ok(())
}

fn clear_readonly_tree(dir: &Path) {
    for e in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !e.path_is_symlink() {
            let _ = clear_readonly(e.path());
        }
    }
}

fn delete_permanently(p: &Path, is_dir: bool) -> io::Result<()> {
    if is_dir {
        // std's remove_dir_all does not follow links or junctions.
        match fs::remove_dir_all(p) {
            Ok(()) => Ok(()),
            Err(_) => {
                clear_readonly_tree(p);
                fs::remove_dir_all(p)
            }
        }
    } else {
        clear_readonly(p)?;
        fs::remove_file(p)
    }
}

/// `dir/name`, or `dir/name (2)` … if taken.
fn unique_destination(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let name = name.to_string_lossy();
    (2..10_000)
        .map(|n| dir.join(format!("{name} ({n})")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Why an item must be skipped, checked right before acting on it.
fn preflight(guard: &Guard, a: &PlannedAction) -> Result<(), String> {
    guard.check_action_target(&a.path)?;
    let md = fs::symlink_metadata(&a.path).map_err(|_| "no longer exists".to_string())?;
    if md.file_type().is_symlink() || crate::sys::is_reparse_link(&a.path, &md) {
        return Err("is a link or junction".into());
    }
    if md.is_dir() != a.is_dir {
        return Err("changed type since the scan".into());
    }
    if !a.is_dir {
        if md.len() != a.expected_size {
            return Err("size changed since the scan".into());
        }
        if let (Some(exp), Ok(now)) = (a.expected_modified, md.modified()) {
            if exp != now {
                return Err("modified since the scan".into());
            }
        }
    }
    if let ActionKind::MoveInto(dest) = &a.action {
        let name = a.path.file_name().ok_or("has no name")?;
        guard
            .check_action_target(&dest.join(name))
            .map_err(|e| format!("destination {e}"))?;
        if crate::safety::is_within(dest, &a.path) {
            return Err("cannot move a folder into itself".into());
        }
    }
    Ok(())
}

/// Run a confirmed plan. Every item is journaled; one failure never stops the rest.
pub fn execute(
    plan: ConfirmedPlan,
    journal: &mut Journal,
    mut progress: impl FnMut(usize, usize, &Path),
) -> Outcome {
    let plan = plan.0;
    let guard = Guard::new(&plan.roots);
    let total = plan.items.len();
    let mut out = Outcome::default();

    for (i, a) in plan.items.iter().enumerate() {
        progress(i, total, &a.path);
        let mut entry = JournalEntry {
            ts_unix: crate::util::unix_now(),
            op: String::new(),
            path: a.path.clone(),
            to: None,
            bytes: a.expected_size,
            ok: false,
            error: None,
        };

        if let Err(why) = preflight(&guard, a) {
            entry.op = "skip".into();
            entry.error = Some(why.clone());
            journal.record(entry);
            out.skipped.push((a.path.clone(), why));
            continue;
        }

        let result: Result<(), String> = match &a.action {
            ActionKind::Delete(DeleteMode::RecycleBin) => {
                entry.op = "recycle".into();
                trash::delete(&a.path).map_err(|e| e.to_string())
            }
            ActionKind::Delete(DeleteMode::Permanent) => {
                entry.op = "delete".into();
                delete_permanently(&a.path, a.is_dir).map_err(|e| e.to_string())
            }
            ActionKind::MoveInto(dest) => {
                entry.op = "move".into();
                match a.path.file_name() {
                    None => Err("has no name".into()),
                    Some(name) => fs::create_dir_all(dest)
                        .and_then(|_| {
                            let target = unique_destination(dest, name);
                            entry.to = Some(target.clone());
                            fs::rename(&a.path, &target)
                        })
                        .map_err(|e| e.to_string()),
                }
            }
        };

        match result {
            Ok(()) => {
                entry.ok = true;
                out.done.push(a.path.clone());
                out.bytes += a.expected_size;
            }
            Err(e) => {
                let msg = if e.contains("os error 32") {
                    "in use by another program".to_string()
                } else {
                    e
                };
                entry.error = Some(msg.clone());
                out.failed.push((a.path.clone(), msg));
            }
        }
        journal.record(entry);
    }
    progress(total, total, Path::new(""));
    out
}
