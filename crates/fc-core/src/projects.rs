//! Developer project discovery and "version sprawl" detection
//! (`app`, `app-v2`, `app-final (1)` …).

use crate::model::Candidate;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Folder name FileClean archives older project copies into.
pub const ARCHIVE_DIR: &str = "_archive";

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub path: PathBuf,
    pub name: String,
    /// "Rust", "Node", "Python", …
    pub stacks: Vec<String>,
    pub has_git: bool,
    pub last_activity: SystemTime,
    /// Bytes in build-artifact folders under this project.
    pub artifact_bytes: u64,
}

/// Which stack a marker file indicates.
pub fn marker_for_file(lower_name: &str) -> Option<&'static str> {
    Some(match lower_name {
        "cargo.toml" => "Rust",
        "package.json" => "Node",
        "pyproject.toml" | "requirements.txt" | "setup.py" | "pipfile" => "Python",
        "go.mod" => "Go",
        "pubspec.yaml" => "Flutter",
        "pom.xml" | "build.gradle" | "build.gradle.kts" => "Java",
        "composer.json" => "PHP",
        "gemfile" => "Ruby",
        "deno.json" => "Deno",
        _ if lower_name.ends_with(".sln") || lower_name.ends_with(".csproj") => ".NET",
        _ => return None,
    })
}

/// Files and folders whose presence makes a folder a code project.
const PROJECT_MARKERS: &[&str] = &[
    "package.json",
    "Cargo.toml",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "Pipfile",
    "go.mod",
    "pubspec.yaml",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "Gemfile",
    "deno.json",
    ".git",
];

/// Answers "is this file inside a code project?" by looking for marker
/// files in its folders, caching each folder's answer.
#[derive(Debug, Default)]
pub struct ProjectLookup {
    cache: HashMap<PathBuf, bool>,
}

impl ProjectLookup {
    /// The nearest folder above `file` (below `root`, which never counts)
    /// that is a project, if any.
    pub fn project_of(&mut self, file: &Path, root: &Path) -> Option<PathBuf> {
        let mut dir = file.parent();
        while let Some(d) = dir {
            if d == root || !d.starts_with(root) {
                break;
            }
            let is = *self
                .cache
                .entry(d.to_path_buf())
                .or_insert_with(|| PROJECT_MARKERS.iter().any(|m| d.join(m).exists()));
            if is {
                return Some(d.to_path_buf());
            }
            dir = d.parent();
        }
        None
    }
}

/// Collects project roots while the scanner walks.
#[derive(Debug, Default)]
pub struct ProjectCollector {
    map: BTreeMap<PathBuf, (BTreeSet<&'static str>, bool)>,
}

impl ProjectCollector {
    pub fn mark_stack(&mut self, dir: &Path, stack: &'static str) {
        self.map
            .entry(dir.to_path_buf())
            .or_default()
            .0
            .insert(stack);
    }

    pub fn mark_git(&mut self, dir: &Path) {
        self.map.entry(dir.to_path_buf()).or_default().1 = true;
    }

    /// Keep outermost projects only, skip scan roots and archived copies,
    /// and fill in activity and artifact size.
    pub fn finish(self, roots: &[PathBuf], artifacts: &[Candidate]) -> Vec<Project> {
        // A marker file directly in a scanned folder (a stray pubspec.yaml
        // in Downloads) must not turn every project below it into "nested".
        let paths: Vec<PathBuf> = self
            .map
            .keys()
            .filter(|p| !roots.contains(p))
            .cloned()
            .collect();
        let mut out = Vec::new();
        for (path, (stacks, has_git)) in self.map {
            let nested = paths
                .iter()
                .any(|other| other != &path && path.starts_with(other));
            let is_root = roots.iter().any(|r| r == &path);
            let archived = path
                .components()
                .any(|c| c.as_os_str().to_string_lossy() == ARCHIVE_DIR);
            if nested || is_root || archived {
                continue;
            }
            let artifact_bytes = artifacts
                .iter()
                .filter(|a| a.path.starts_with(&path))
                .map(|a| a.size)
                .sum();
            out.push(Project {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                last_activity: last_activity(&path),
                stacks: stacks.into_iter().map(str::to_string).collect(),
                has_git,
                artifact_bytes,
                path,
            });
        }
        out.sort_by_key(|p| std::cmp::Reverse(p.last_activity));
        out
    }
}

const ARTIFACT_DIR_NAMES: &[&str] = &[
    "node_modules",
    "target",
    ".venv",
    "venv",
    "env",
    ".next",
    ".turbo",
    ".svelte-kit",
    ".parcel-cache",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".gradle",
    "__pycache__",
];

/// Newest modification time among a project's top-level entries
/// (excluding artifact folders) and `.git/index` (touched on every commit).
///
/// The project folder's own time is only a fallback: Windows updates it
/// whenever an entry is added or removed, so deleting `node_modules` would
/// otherwise make an old copy look like the one you just worked on.
pub fn last_activity(dir: &Path) -> SystemTime {
    let mut newest = SystemTime::UNIX_EPOCH;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if ARTIFACT_DIR_NAMES.contains(&name.as_str()) || name == ".git" {
                continue;
            }
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                newest = newest.max(t);
            }
        }
    }
    if let Ok(t) = std::fs::metadata(dir.join(".git").join("index")).and_then(|m| m.modified()) {
        newest = newest.max(t);
    }
    if newest == SystemTime::UNIX_EPOCH {
        newest = std::fs::metadata(dir)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
    }
    newest
}

/// What kind of build artifact a directory is, if any.
pub fn artifact_kind(dir: &Path, lower_name: &str) -> Option<&'static str> {
    let parent = dir.parent()?;
    let has = |f: &str| parent.join(f).is_file();
    Some(match lower_name {
        "node_modules" if has("package.json") => "Node.js dependencies",
        "target" if has("Cargo.toml") => "Rust build output",
        ".venv" | "venv" | "env" if dir.join("pyvenv.cfg").is_file() => {
            "Python virtual environment"
        }
        ".next" if has("package.json") => "Next.js build cache",
        ".turbo" | ".svelte-kit" | ".parcel-cache" if has("package.json") => "JS build cache",
        ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => "Python tool cache",
        ".gradle" if has("build.gradle") || has("build.gradle.kts") => "Gradle cache",
        _ => return None,
    })
}

/// True for folders that are never worth descending into.
pub fn is_heavy_dir(lower_name: &str) -> bool {
    matches!(lower_name, "node_modules" | ".git" | "__pycache__")
}

/// `"todo-app-v2 (1)"` → `"todo-app"`.
pub fn base_name(name: &str) -> String {
    const NOISE: &[&str] = &[
        "copy", "final", "new", "old", "backup", "bak", "main", "master", "latest", "fixed",
        "working", "clean", "orig", "original", "temp", "tmp", "test", "draft",
    ];
    let lower = name.to_lowercase();
    let mut tokens: Vec<&str> = lower
        .split(['-', '_', ' ', '.', '(', ')'])
        .filter(|t| !t.is_empty())
        .collect();
    while tokens.len() > 1 {
        let Some(last) = tokens.last() else { break };
        let is_version = last.chars().all(|c| c.is_ascii_digit())
            || (last.starts_with('v')
                && last.len() > 1
                && last[1..].chars().all(|c| c.is_ascii_digit()));
        if NOISE.contains(last) || is_version {
            tokens.pop();
        } else {
            break;
        }
    }
    tokens.join("-")
}

#[derive(Debug, Clone, Serialize)]
pub struct SprawlGroup {
    pub base: String,
    /// The most recently active copy.
    pub keep: Project,
    /// Older copies, newest first.
    pub older: Vec<Project>,
}

/// Group projects whose names differ only by version/copy suffixes.
pub fn find_sprawl(projects: &[Project]) -> Vec<SprawlGroup> {
    let mut groups: BTreeMap<String, Vec<Project>> = BTreeMap::new();
    for p in projects {
        let base = base_name(&p.name);
        if base.len() >= 2 {
            groups.entry(base).or_default().push(p.clone());
        }
    }
    groups
        .into_iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|(base, mut v)| {
            v.sort_by_key(|p| std::cmp::Reverse(p.last_activity));
            let keep = v.remove(0);
            SprawlGroup {
                base,
                keep,
                older: v,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_names() {
        assert_eq!(base_name("todo-app"), "todo-app");
        assert_eq!(base_name("todo-app-v2"), "todo-app");
        assert_eq!(base_name("todo-app-final (1)"), "todo-app");
        assert_eq!(base_name("Todo_App copy"), "todo-app");
        assert_eq!(base_name("fileclean-main"), "fileclean");
        assert_eq!(base_name("v2"), "v2");
        assert_eq!(base_name("app2"), "app2");
    }

    #[test]
    fn markers() {
        assert_eq!(marker_for_file("cargo.toml"), Some("Rust"));
        assert_eq!(marker_for_file("my.sln"), Some(".NET"));
        assert_eq!(marker_for_file("readme.md"), None);
    }
}
