//! Developer caches: package downloads, test browsers, AI models, editor
//! caches, emulator snapshots and virtual disks, found at their well-known
//! locations.
//!
//! Each entry says what it is, what happens after cleaning, and the tool's
//! own clean command when there is one. Only entries marked
//! [`CacheSafety::Rebuilds`] are pre-selected; models and SDK images are
//! review-only, and virtual disks are never deleted, only reported with the
//! command that shrinks them.

use crate::actions::{ActionKind, DeleteMode, ExecutionPlan, PlannedAction};
use rayon::prelude::*;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheGroup {
    Packages,
    AiModels,
    Browsers,
    Editors,
    Android,
    Toolchains,
    VirtualDisks,
    Temp,
}

impl CacheGroup {
    pub fn label(self) -> &'static str {
        match self {
            CacheGroup::Packages => "Package caches",
            CacheGroup::AiModels => "AI models",
            CacheGroup::Browsers => "Browsers & test browsers",
            CacheGroup::Editors => "Editor caches",
            CacheGroup::Android => "Android & emulators",
            CacheGroup::Toolchains => "Toolchains",
            CacheGroup::VirtualDisks => "Virtual disks",
            CacheGroup::Temp => "Temp & crash files",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheSafety {
    /// Re-downloaded or rebuilt automatically when needed. Pre-selected.
    Rebuilds,
    /// Safe to delete, but big to get back or easy to miss. Never pre-selected.
    Review,
    /// Not deleted by FileClean: use the tool's own command.
    UseTool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Home,
    /// `%LOCALAPPDATA%`
    Local,
    /// `%APPDATA%`
    Roaming,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheSpec {
    pub id: String,
    pub name: String,
    pub group: CacheGroup,
    pub safety: CacheSafety,
    /// What it is, in one sentence.
    pub what: String,
    /// What happens after it is cleaned.
    pub after: String,
    /// The tool's own clean command, if any.
    pub command: Option<String>,
    /// Only items untouched for this many days are offered (0 = all).
    pub min_age_days: u32,
    /// Path patterns below a base folder; a segment may contain one `*`.
    #[serde(skip)]
    pub paths: Vec<(Base, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheItem {
    pub path: PathBuf,
    pub is_dir: bool,
    pub bytes: u64,
    /// Newest modification time of anything inside.
    pub last_used: SystemTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct DevCache {
    pub spec: CacheSpec,
    /// Folders the items live in (the folders themselves are never deleted).
    pub locations: Vec<PathBuf>,
    pub items: Vec<CacheItem>,
    pub bytes: u64,
    pub last_used: Option<SystemTime>,
}

impl DevCache {
    pub fn id(&self) -> &str {
        &self.spec.id
    }
    pub fn deletable(&self) -> bool {
        self.spec.safety != CacheSafety::UseTool
    }
}

#[allow(clippy::too_many_arguments)]
fn spec(
    id: &str,
    name: &str,
    group: CacheGroup,
    safety: CacheSafety,
    paths: &[(Base, &str)],
    what: &str,
    after: &str,
    command: Option<&str>,
) -> CacheSpec {
    CacheSpec {
        id: id.into(),
        name: name.into(),
        group,
        safety,
        what: what.into(),
        after: after.into(),
        command: command.map(Into::into),
        min_age_days: 0,
        paths: paths.iter().map(|(b, p)| (*b, p.to_string())).collect(),
    }
}

/// Every location FileClean knows about.
pub fn catalogue() -> Vec<CacheSpec> {
    use Base::*;
    use CacheGroup::*;
    use CacheSafety::*;
    let mut v = vec![
        spec("npm", "npm cache", Packages, Rebuilds, &[(Local, r"npm-cache")],
            "Every package npm has ever downloaded, kept for faster installs.",
            "npm downloads packages again the next time a project needs them.",
            Some("npm cache clean --force")),
        spec("pnpm", "pnpm store", Packages, Review, &[(Local, r"pnpm\store"), (Local, r"pnpm-cache")],
            "pnpm's shared package store. Projects link to it, so deleting it frees little until those projects' node_modules are gone too.",
            "pnpm downloads packages again on the next install.",
            Some("pnpm store prune")),
        spec("yarn", "Yarn cache", Packages, Rebuilds, &[(Local, r"Yarn\Cache"), (Local, r"Yarn\Berry\cache")],
            "Packages Yarn has downloaded.", "Yarn downloads them again when needed.",
            Some("yarn cache clean")),
        spec("bun", "Bun cache", Packages, Rebuilds, &[(Home, r".bun\install\cache")],
            "Packages Bun has downloaded.", "Bun downloads them again when needed.",
            Some("bun pm cache rm")),
        spec("pip", "pip cache", Packages, Rebuilds, &[(Local, r"pip\cache")],
            "Python wheels pip has downloaded or built.", "pip downloads them again on the next install.",
            Some("pip cache purge")),
        spec("uv", "uv cache", Packages, Rebuilds, &[(Local, r"uv\cache")],
            "Python packages uv has downloaded.", "uv downloads them again when needed.",
            Some("uv cache clean")),
        spec("cargo", "Cargo downloads", Packages, Rebuilds,
            &[(Home, r".cargo\registry\cache"), (Home, r".cargo\registry\src"), (Home, r".cargo\git\checkouts")],
            "Rust crates Cargo has downloaded and unpacked.", "Cargo downloads them again on the next build.",
            None),
        spec("gradle", "Gradle caches", Packages, Review, &[(Home, r".gradle\caches")],
            "Android and Java dependencies and build caches.",
            "The next Android/Gradle build downloads everything again, which can be large.",
            None),
        spec("gradle-dists", "Old Gradle versions", Packages, Review, &[(Home, r".gradle\wrapper\dists")],
            "Every Gradle version a project has ever asked for.",
            "A project downloads its Gradle version again the next time it builds.",
            None),
        spec("maven", "Maven repository", Packages, Review, &[(Home, r".m2\repository")],
            "Java libraries Maven has downloaded.", "Maven downloads them again on the next build.",
            None),
        spec("nuget", "NuGet packages", Packages, Review, &[(Home, r".nuget\packages")],
            ".NET packages NuGet has downloaded.", "Restored again on the next build.",
            Some("dotnet nuget locals all --clear")),
        spec("go", "Go module cache", Packages, Review, &[(Home, r"go\pkg\mod")],
            "Go modules downloaded for your projects.", "Go downloads them again on the next build.",
            Some("go clean -modcache")),
        spec("pub", "Dart & Flutter packages", Packages, Review,
            &[(Local, r"Pub\Cache\hosted"), (Local, r"Pub\Cache\git")],
            "Packages downloaded by flutter pub get.", "Run flutter pub get again in a project to restore them.",
            Some("dart pub cache clean")),
        spec("huggingface", "Hugging Face models", AiModels, Review, &[(Home, r".cache\huggingface\hub")],
            "AI models and datasets downloaded by Python libraries (transformers, diffusers …), one folder per model.",
            "A model downloads again the next time code asks for it, which can be several GB.",
            Some("huggingface-cli delete-cache")),
        spec("torch", "PyTorch hub", AiModels, Review, &[(Home, r".cache\torch")],
            "Model weights downloaded by PyTorch.", "Downloaded again when code loads them.",
            None),
        spec("lmstudio", "LM Studio models", AiModels, Review,
            &[(Home, r".lmstudio\models"), (Home, r".cache\lm-studio\models")],
            "Local language models downloaded in LM Studio.", "Download them again in LM Studio if you need them.",
            None),
        spec("ollama", "Ollama models", AiModels, UseTool, &[(Home, r".ollama\models")],
            "Local language models pulled with Ollama.",
            "Remove models with Ollama itself, so its index stays correct.",
            Some("ollama list   then   ollama rm <model>")),
        spec("playwright", "Playwright browsers", Browsers, Review, &[(Local, r"ms-playwright")],
            "Chromium, Firefox and WebKit builds used for automated tests.",
            "Tests ask you to reinstall them (a few hundred MB each).",
            Some("npx playwright install")),
        spec("puppeteer", "Puppeteer browsers", Browsers, Review, &[(Home, r".cache\puppeteer")],
            "Chrome builds downloaded by Puppeteer.", "Downloaded again on the next npm install that needs them.",
            None),
        spec("chrome", "Chrome cache", Browsers, Rebuilds,
            &[(Local, r"Google\Chrome\User Data\*\Cache"), (Local, r"Google\Chrome\User Data\*\Code Cache"),
              (Local, r"Google\Chrome\User Data\*\GPUCache")],
            "Copies of web pages and scripts Chrome keeps to load sites faster. Your logins, history and bookmarks are elsewhere.",
            "Sites load a little slower the first time. Files Chrome is using right now are skipped.",
            None),
        spec("avd-snapshots", "Emulator snapshots", Android, Rebuilds, &[(Home, r".android\avd\*.avd\snapshots")],
            "Saved RAM images that let Android emulators resume instantly.",
            "The next emulator start is a cold boot (about a minute).",
            None),
        spec("android-images", "Android system images", Android, Review, &[(Local, r"Android\Sdk\system-images")],
            "Android versions downloaded for emulators.",
            "An emulator that uses a deleted image will not start until you download it again in Android Studio.",
            Some("sdkmanager --uninstall \"system-images;android-<n>;…\"")),
        spec("rustup", "Rust toolchains", Toolchains, UseTool, &[(Home, r".rustup\toolchains")],
            "Every Rust toolchain installed with rustup.",
            "Remove toolchains you no longer use with rustup itself.",
            Some("rustup toolchain list   then   rustup toolchain uninstall <name>")),
        spec("wsl", "WSL Linux disks", VirtualDisks, UseTool,
            &[(Local, r"wsl\*\ext4.vhdx"), (Local, r"Packages\*\LocalState\ext4.vhdx")],
            "The virtual disk of a WSL Linux distro. It grows but never shrinks on its own.",
            "Never delete this file: it is the whole Linux install. Shrink it instead.",
            Some("wsl --manage <distro> --set-sparse true")),
        spec("docker", "Docker Desktop disk", VirtualDisks, UseTool,
            &[(Local, r"Docker\wsl\disk\docker_data.vhdx"), (Local, r"Docker\wsl\data\ext4.vhdx"),
              (Local, r"Docker\wsl\main\ext4.vhdx")],
            "Images, containers and volumes of Docker Desktop, inside one virtual disk.",
            "Prune unused images first; Docker then gives the space back.",
            Some("docker system prune -a")),
        spec("virtualbox", "VirtualBox machines", VirtualDisks, UseTool, &[(Home, r"VirtualBox VMs")],
            "Virtual machines, one folder each.",
            "Remove machines you no longer use inside VirtualBox (Remove → Delete all files).",
            None),
        spec("crashdumps", "Crash dumps", Temp, Rebuilds, &[(Local, "CrashDumps")],
            "Memory dumps written when an app crashed.", "Nothing; they are only useful for debugging old crashes.",
            None),
    ];
    // Electron-based editors keep the same throw-away caches.
    for (id, app) in [
        ("vscode", "Code"),
        ("cursor", "Cursor"),
        ("windsurf", "Windsurf"),
        ("trae", "Trae"),
        ("qoder", "Qoder"),
        ("kiro", "Kiro"),
        ("antigravity", "Antigravity"),
    ] {
        let name = if app == "Code" { "VS Code" } else { app };
        let paths: Vec<String> = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "CachedData",
            "CachedExtensionVSIXs",
            "logs",
        ]
        .iter()
        .map(|s| format!(r"{app}\{s}"))
        .collect();
        v.push(CacheSpec {
            id: format!("{id}-cache"),
            name: format!("{name} caches"),
            group: Editors,
            safety: Rebuilds,
            what: format!("Code caches, old-version leftovers and logs of {name}. Your settings, extensions and chats are not here."),
            after: format!("{name} rebuilds them; the first start may be slightly slower. Files in use are skipped."),
            command: None,
            min_age_days: 0,
            paths: paths.into_iter().map(|p| (Roaming, p)).collect(),
        });
    }
    let mut temp = spec(
        "temp",
        "Temp folder",
        Temp,
        Rebuilds,
        &[(Local, "Temp")],
        "Temporary files apps forgot to delete.",
        "Nothing. Only files untouched for 3+ days are offered, and files in use are skipped.",
        None,
    );
    temp.min_age_days = 3;
    v.push(temp);
    v
}

fn base_dir(b: Base) -> Option<PathBuf> {
    match b {
        Base::Home => directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()),
        Base::Local => std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        Base::Roaming => std::env::var_os("APPDATA").map(PathBuf::from),
    }
}

/// Case-insensitive match of a name against a segment with at most one `*`.
fn seg_match(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_lowercase(), name.to_lowercase());
    match p.split_once('*') {
        None => p == n,
        Some((pre, post)) => {
            n.len() >= pre.len() + post.len() && n.starts_with(pre) && n.ends_with(post)
        }
    }
}

/// Existing paths matching `rel` below `base`.
pub fn expand(base: &Path, rel: &str) -> Vec<PathBuf> {
    let mut cur = vec![base.to_path_buf()];
    for seg in rel.split(['\\', '/']).filter(|s| !s.is_empty()) {
        let mut next = Vec::new();
        for dir in &cur {
            if seg.contains('*') {
                if let Ok(rd) = std::fs::read_dir(dir) {
                    for e in rd.flatten() {
                        if seg_match(seg, &e.file_name().to_string_lossy()) {
                            next.push(e.path());
                        }
                    }
                }
            } else {
                let p = dir.join(seg);
                if std::fs::symlink_metadata(&p).is_ok() {
                    next.push(p);
                }
            }
        }
        cur = next;
    }
    cur.retain(|p| {
        std::fs::symlink_metadata(p)
            .map(|m| !m.file_type().is_symlink())
            .unwrap_or(false)
    });
    cur
}

/// Size and newest modification time of everything under `p`.
fn measure(p: &Path, cancel: &AtomicBool) -> (u64, SystemTime) {
    let mut bytes = 0u64;
    let mut newest = std::fs::symlink_metadata(p)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    for e in walkdir::WalkDir::new(p)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if e.file_type().is_file() {
            if let Ok(md) = e.metadata() {
                bytes += md.len();
                if let Ok(t) = md.modified() {
                    newest = newest.max(t);
                }
            }
        }
    }
    (bytes, newest)
}

/// Look up one spec: its locations and their items (direct children).
pub fn inspect(spec: &CacheSpec, cancel: &AtomicBool) -> Option<DevCache> {
    let mut locations = Vec::new();
    let mut entries: Vec<(PathBuf, bool)> = Vec::new();
    for (b, rel) in &spec.paths {
        let Some(base) = base_dir(*b) else { continue };
        for p in expand(&base, rel) {
            let Ok(md) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if md.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&p) {
                    for e in rd.flatten() {
                        let Ok(ft) = e.file_type() else { continue };
                        if !ft.is_symlink() {
                            entries.push((e.path(), ft.is_dir()));
                        }
                    }
                }
                locations.push(p);
            } else {
                // A single file such as a virtual disk.
                if let Some(parent) = p.parent() {
                    locations.push(parent.to_path_buf());
                }
                entries.push((p, false));
            }
        }
    }
    if locations.is_empty() {
        return None;
    }
    let now = SystemTime::now();
    let min_age = std::time::Duration::from_secs(u64::from(spec.min_age_days) * 86_400);
    let mut items: Vec<CacheItem> = entries
        .into_par_iter()
        .map(|(path, is_dir)| {
            let (bytes, last_used) = measure(&path, cancel);
            CacheItem {
                path,
                is_dir,
                bytes,
                last_used,
            }
        })
        .filter(|i| i.bytes > 0)
        .filter(|i| {
            now.duration_since(i.last_used)
                .map(|d| d >= min_age)
                .unwrap_or(false)
                || min_age.is_zero()
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    let bytes = items.iter().map(|i| i.bytes).sum();
    if bytes == 0 {
        return None;
    }
    let last_used = items.iter().map(|i| i.last_used).max();
    Some(DevCache {
        spec: spec.clone(),
        locations,
        items,
        bytes,
        last_used,
    })
}

/// Every cache found on this machine, largest first.
pub fn find_caches(cancel: &AtomicBool) -> Vec<DevCache> {
    let mut v: Vec<DevCache> = catalogue()
        .par_iter()
        .filter_map(|s| inspect(s, cancel))
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    v
}

/// A plan that permanently deletes the chosen items. Caches are deleted
/// permanently on purpose: in the Recycle Bin they would still take the space.
pub fn plan_for<'a>(
    items: impl IntoIterator<Item = (&'a DevCache, &'a CacheItem)>,
) -> ExecutionPlan {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut actions = Vec::new();
    for (cache, item) in items {
        if !cache.deletable() {
            continue;
        }
        for l in &cache.locations {
            if !roots.contains(l) {
                roots.push(l.clone());
            }
        }
        actions.push(PlannedAction {
            path: item.path.clone(),
            is_dir: item.is_dir,
            expected_size: item.bytes,
            // Cache files change all the time; the guard still re-checks
            // the location, type and links right before deleting.
            expected_modified: None,
            action: ActionKind::Delete(DeleteMode::Permanent),
        });
    }
    let mut plan = ExecutionPlan::new(roots);
    for a in actions {
        plan.push(a);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn segment_patterns() {
        assert!(seg_match("*.avd", "Pixel_7.AVD"));
        assert!(seg_match("*", "Default"));
        assert!(seg_match("Cache", "cache"));
        assert!(!seg_match("*.avd", "Pixel.ini"));
        assert!(!seg_match("ab*ba", "aba"));
    }

    #[test]
    fn expand_follows_wildcards() {
        let t = tempfile::tempdir().unwrap();
        for d in ["a.avd/snapshots", "b.avd/snapshots", "c.avd"] {
            fs::create_dir_all(t.path().join(d)).unwrap();
        }
        let mut got = expand(t.path(), r"*.avd\snapshots");
        got.sort();
        assert_eq!(
            got,
            vec![
                t.path().join("a.avd/snapshots"),
                t.path().join("b.avd/snapshots")
            ]
        );
    }

    #[test]
    fn catalogue_ids_are_unique_and_disks_are_never_deletable() {
        let c = catalogue();
        let mut ids: Vec<&str> = c.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
        for s in &c {
            if s.group == CacheGroup::VirtualDisks {
                assert_eq!(s.safety, CacheSafety::UseTool, "{}", s.id);
            }
            assert!(!s.paths.is_empty());
        }
    }

    #[test]
    fn plan_skips_use_tool_entries_and_deletes_permanently() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("x"), b"123").unwrap();
        let item = CacheItem {
            path: t.path().join("x"),
            is_dir: false,
            bytes: 3,
            last_used: SystemTime::now(),
        };
        let mk = |safety| DevCache {
            spec: CacheSpec {
                safety,
                ..catalogue().remove(0)
            },
            locations: vec![t.path().to_path_buf()],
            items: vec![item.clone()],
            bytes: 3,
            last_used: None,
        };
        let ok = mk(CacheSafety::Rebuilds);
        let tool = mk(CacheSafety::UseTool);
        let plan = plan_for([(&ok, &ok.items[0]), (&tool, &tool.items[0])]);
        assert_eq!(plan.len(), 1);
        assert_eq!(
            plan.items()[0].action,
            ActionKind::Delete(DeleteMode::Permanent)
        );
    }
}
