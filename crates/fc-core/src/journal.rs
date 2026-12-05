//! Append-only record of everything FileClean did, one JSON object per line.
//! Moves can be undone from it.

use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JournalEntry {
    pub ts_unix: u64,
    /// `recycle`, `delete`, `move`, `undo-move`, `skip`.
    pub op: String,
    pub path: PathBuf,
    pub to: Option<PathBuf>,
    pub bytes: u64,
    pub ok: bool,
    pub error: Option<String>,
}

pub struct Journal {
    path: PathBuf,
    file: File,
    entries: Vec<JournalEntry>,
}

impl Journal {
    /// `%LOCALAPPDATA%\FileClean\data\journal` on Windows.
    pub fn default_dir() -> PathBuf {
        directories::ProjectDirs::from("dev", "FileClean", "FileClean")
            .map(|d| d.data_local_dir().join("journal"))
            .unwrap_or_else(|| std::env::temp_dir().join("fileclean-journal"))
    }

    /// Start a new journal file in `dir`.
    pub fn create_in(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!(
            "fileclean-{}-{}.jsonl",
            crate::util::unix_now(),
            std::process::id()
        ));
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path,
            file,
            entries: Vec::new(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    pub fn record(&mut self, e: JournalEntry) {
        if let Ok(line) = serde_json::to_string(&e) {
            let _ = writeln!(self.file, "{line}");
            let _ = self.file.flush();
        }
        self.entries.push(e);
    }

    pub fn read(path: &Path) -> io::Result<Vec<JournalEntry>> {
        let f = File::open(path)?;
        Ok(BufReader::new(f)
            .lines()
            .map_while(Result::ok)
            .filter_map(|l| serde_json::from_str(&l).ok())
            .collect())
    }

    /// Most recent journal in `dir` that recorded at least one move.
    pub fn latest_with_moves(dir: &Path) -> Option<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        files.sort();
        files.into_iter().rev().find(|p| {
            Self::read(p)
                .map(|es| es.iter().any(|e| e.op == "move" && e.ok))
                .unwrap_or(false)
        })
    }
}

/// Reverse every successful move in `entries`, newest first.
/// Returns how many were restored.
pub fn undo_moves(entries: &[JournalEntry], journal: &mut Journal) -> (usize, Vec<String>) {
    let mut restored = 0;
    let mut errors = Vec::new();
    for e in entries.iter().rev().filter(|e| e.op == "move" && e.ok) {
        let Some(to) = &e.to else { continue };
        let result = if !to.exists() {
            Err(format!("{} is no longer there", to.display()))
        } else if e.path.exists() {
            Err(format!("{} already exists", e.path.display()))
        } else {
            e.path
                .parent()
                .map(std::fs::create_dir_all)
                .transpose()
                .and_then(|_| std::fs::rename(to, &e.path))
                .map_err(|err| err.to_string())
        };
        journal.record(JournalEntry {
            ts_unix: crate::util::unix_now(),
            op: "undo-move".into(),
            path: to.clone(),
            to: Some(e.path.clone()),
            bytes: e.bytes,
            ok: result.is_ok(),
            error: result.clone().err(),
        });
        match result {
            Ok(()) => restored += 1,
            Err(err) => errors.push(err),
        }
    }
    (restored, errors)
}
