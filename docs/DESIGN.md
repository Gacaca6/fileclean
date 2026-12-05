# FileClean — Design & Execution Plan

A Windows utility, written in Rust, that finds and removes leftover installer files and old diagnostic screenshots, and helps developers keep their project folders in order.

- **Target user:** developers and "vibe coders" whose `Downloads`, `Desktop` and `Pictures\Screenshots` fill up with setup files, AI-tool screenshots and half-finished project copies.
- **Non-negotiables:** fast, small memory footprint, nothing is deleted without a preview and a confirmation, and nothing outside the folders the user chose is ever touched.

---

## Phase 1 — Research & Competitive Analysis

### 1.1 Existing tools

| Tool | Language | What it does | What to learn / reuse | Gap for us |
|---|---|---|---|---|
| **czkawka / krokiet** (qarmin) | Rust | Duplicates, big files, empty folders, temp files, similar images, broken files | The closest reference. Study its split between a core crate and front-ends (GTK and Slint), its scan cache, and how it reports progress. MIT licence, so code can be reused with attribution. | Doesn't know what an installer or a screenshot is. No rules about file age. No developer-project features. |
| **kondo** (tbillington) | Rust | Finds dev projects (Cargo, npm, Unity, Python…) and cleans their build output | Spotting a project root by marker files; a table of artifact folders for each project type. MIT. | Only handles build output. Doesn't sort files or clean Downloads. |
| **dua-cli**, **dust**, **diskonaut** | Rust | Disk-usage viewers | `dua` walks folders in parallel with **jwalk** and has an interactive delete mode with a staging list. A good UX reference for "mark first, then delete". | They show sizes only and don't classify anything. |
| **fclones** | Rust | Duplicate finder | Its staged pipeline: group by size, then hash a prefix, then hash the whole file. That keeps I/O low. | Duplicates only. |
| **npkill** | Node | Deletes `node_modules` folders | A simple "list, pick, delete" flow that developers already like. | Node only. Its runtime is heavy. |
| **organize** (tfeldmann) | Python | Sorts files using YAML rules (filters + actions) | Its rule model is the template for our arrangement engine. | Needs Python. Slow on large trees. No preview screen. |
| **BleachBit** | Python | Cleans system and app caches | Its list of "cleaners" and its protected-path ideas. | Focuses on caches, not user files. |
| **WizTree / Everything** | C++ (closed) | Reads the NTFS Master File Table directly, which is very fast | Shows the ceiling: reading the MFT beats walking folders by 10–50×. Possible later "turbo mode". | Closed source; read-only. |
| **Windows Storage Sense** | built-in | Clears Downloads and the Recycle Bin by age | The baseline users already have. | Only uses age. It can't tell an installer from a document, and it can't tell whether the app is already installed. |

### 1.2 Gaps FileClean fills

1. **Installer awareness.** Spot an `.exe`/`.msi`/`.msix` *installer* (not just any program) and check whether that app is **already installed**. "Setup file for software you already have" is the strongest reason to delete, and no existing tool uses it.
2. **Screenshot awareness.** Tell screenshots apart from photos by where they're saved, how they're named, their image size, and missing camera data, then let the user review them in a thumbnail grid.
3. **Developer-project hygiene in one tool.** Build-output cleanup (like kondo), detection of stale projects, detection of near-duplicate project copies (`app`, `app-v2`, `app-final (1)`), and rule-based sorting (like organize). All of it lives in one native binary with no runtime to install.
4. **Safety by default.** Every action is planned first, previewed, confirmed and logged. No other tool here combines all four.

### 1.3 What to reuse vs. reference

- **Reuse (as crates):** `jwalk`/`walkdir`, `ignore`, `globset`, `trash`, `blake3`, `image`, `pelite`.
- **Reference (read the code, don't copy):** czkawka's caching and progress reporting, kondo's project-type table, organize's rule format, dua's staging and delete UX.
- Check licences before copying any code. All of the above are MIT or Apache-2.0 at the time of writing; organize is MIT.

---

## Phase 2 — Architecture & Strategy

### 2.1 Workspace layout

```
fileclean/
├─ Cargo.toml                 # [workspace]
├─ crates/
│  ├─ fc-core/                # types, scanning, classifiers, filtering (no UI, no deleting)
│  ├─ fc-sys/                 # Windows-specific code: registry, file attributes, known folders
│  ├─ fc-rules/               # TOML rule engine for arranging files
│  ├─ fc-actions/             # plan → execute (delete / move / archive) + log + undo
│  ├─ fc-cli/                 # `fileclean` binary (clap); scripting and CI use
│  └─ fc-gui/                 # `fileclean-gui` binary (egui/eframe): preview grid
├─ benches/                   # benchmarks (divan)
└─ tests/fixtures/            # generated fixture trees
```

Each crate has one job. `fc-core` **cannot delete anything**. Only `fc-actions` can, and it only accepts an `ExecutionPlan` the user has confirmed. The type system enforces that rule (see 2.6).

### 2.2 Pipeline

```
 Roots ─► Walker ─► Entry stream ─► Classifiers ─► Candidates ─► Policy filter ─► Review (UI) ─► ConfirmedPlan ─► Executor ─► Log
        (parallel)  (bounded chan)   (rayon)        (by kind)     (age/size/rules)   (user picks)     (typed token)    (delete/move)
```

- **Streaming:** the walker sends `Entry { path, meta }` into a bounded `crossbeam-channel`, so memory stays flat on huge trees and the UI can show results before the scan finishes.
- **Two-tier metadata:** the cheap pass uses only what the folder listing already gives (on Windows, `FindNextFileW` returns size, timestamps and attributes without extra system calls). Costly checks such as reading PE headers, decoding image sizes or hashing only run on files that pass the cheap filter.

### 2.3 Scanning engine

| Choice | Recommendation |
|---|---|
| Walker | Start with **`jwalk`** (parallel, built on rayon). Keep **`walkdir`** behind a feature flag as the single-threaded baseline for benchmarks and debugging. `ignore::WalkParallel` is the alternative if we want `.gitignore` support in project mode. |
| Links | `follow_links(false)`. **Also** check `FILE_ATTRIBUTE_REPARSE_POINT` through `std::os::windows::fs::MetadataExt::file_attributes()` and never go into **junctions** or symlinks. A junction to `C:\` is the classic way a cleaner wipes a system. |
| Cloud files | Skip deep inspection when `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` / `OFFLINE` is set. Reading a OneDrive placeholder downloads the whole file. |
| Long paths | Use `\\?\`-prefixed paths for every action (`dunce` to show them nicely). Turn on `longPathAware` in the app manifest. |
| Protected paths | A hard-coded deny list that scans refuse to enter and actions refuse to touch: `%WINDIR%`, `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%ProgramData%`, `%APPDATA%\Microsoft`, any `.git` folder, the drive root, and the user profile root itself. The user can add to this list but cannot remove the built-in entries. |
| Default roots | Known folders via `SHGetKnownFolderPath` (`FOLDERID_Downloads`, `Desktop`, `Pictures`, `Screenshots`). Don't hard-code `C:\Users\...`, because users move these folders. |
| Turbo mode (later) | Read the NTFS MFT or USN journal directly (the `ntfs`/`usn-journal` approach). This needs admin rights, so it's an option only, never the default. |

### 2.4 Classifiers

```rust
pub trait Classifier: Send + Sync {
    fn kind(&self) -> CandidateKind;
    /// Cheap check on the listing data only. Must not do I/O.
    fn prefilter(&self, e: &Entry) -> bool;
    /// May read file contents. Returns a confidence score and the reasons.
    fn inspect(&self, e: &Entry) -> Result<Option<Evidence>, ClassifyError>;
}

pub struct Evidence { pub confidence: f32, pub reasons: SmallVec<[Reason; 4]> }
```

Every candidate keeps **its reasons** (for example "named `Screenshot 2026-11-02…`", "VS Code already installed, version 1.95"). The UI shows them, so the user always sees *why* a file was flagged.

**Installer classifier**
1. Prefilter: extension is `.exe`, `.msi`, `.msix`, `.msixbundle`, `.appx` or `.zip` (portable apps), the file is in Downloads/Desktop, and it is bigger than 100 KB.
2. Inspect `.exe` with `pelite`: read the VersionInfo fields (`ProductName`, `FileDescription`, `OriginalFilename`) and look for installer fingerprints (Inno Setup, NSIS, WiX Burn, InstallShield, Squirrel/`Update.exe`). A file is an installer if it has one of those markers or names like `*setup*`, `*installer*`, `*_x64*.exe`.
3. Inspect `.msi`: read `ProductName` and `ProductCode` from the summary information (the `msi` crate).
4. **Already-installed check:** list `HKLM\…\Uninstall`, `HKLM\WOW6432Node\…\Uninstall` and `HKCU\…\Uninstall` once (`winreg`). Match by MSI ProductCode exactly, otherwise by a normalised fuzzy match of the product name (`strsim`).
5. Verdicts: `InstalledAlready` (high confidence), `NewerVersionInstalled`, `NotInstalled` (low confidence, only flagged by age), `Unknown`.

**Screenshot classifier**
1. Location: `FOLDERID_Screenshots`, `Pictures\Screenshots`, ShareX/Greenshot/Lightshot output folders, Desktop.
2. Name patterns (`globset`/`regex`): `Screenshot*`, `Screen Shot*`, `Capture*`, `image.png` / `image (n).png` (pasted into AI chats), `Snip*`, `chrome_*.png`.
3. Content (only after the cheap checks pass): PNG/JPEG with **no EXIF camera make/model** (`kamadak-exif`), and image size matching a common display resolution or aspect ratio (`imagesize` reads just the header, so nothing is decoded).
4. Confidence is a weighted sum. The UI shows candidates **at or above 0.6** by default, and the user can adjust that.

**Developer-project classifier** (for arrangement, Phase 2.8)
- A project root is a folder containing `.git`, `Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, `*.sln`, `pubspec.yaml`, and so on.
- Artifact folders for each type: `target/`, `node_modules/`, `.venv/`, `__pycache__/`, `dist/`, `build/`, `.next/`, `.turbo/`, `.gradle/`, `bin/obj` (.NET).

### 2.5 Metadata filtering policy

```toml
# %APPDATA%\FileClean\config.toml
[screenshots]
min_age_days      = 14      # judged by the creation time
max_idle_days     = 7       # last access time, if Windows records it (see note)
min_confidence    = 0.6

[installers]
min_age_days          = 3
delete_if_installed   = true   # strongest signal
not_installed_age_days = 60    # flag setup files never used for this long

[global]
min_size_bytes = 0
exclude_globs  = ["**/keep/**", "**/*.keep.*"]
```

- **Creation time** (`Metadata::created()`) is the main age signal. On Windows it's reliable, but copying a file resets it, so compare with `modified()` and use the **earlier** of the two.
- **Access frequency caveat:** NTFS updates last-access time only when `fsutil behavior query disablelastaccess` returns 0 or "System Managed (2)". On many machines the value is old or coarse (one-hour resolution). Detect the setting once at startup. If it's off, **ignore `max_idle_days`** and show a notice in the UI. Don't silently filter on unreliable data.
- The filter is a pure function `fn decide(&Candidate, &Policy, now) -> Decision`. That makes property testing easy (`proptest`): no candidate younger than `min_age_days` can ever reach a plan.

### 2.6 Preview → confirm → delete workflow

```
Scanning ─► Review ─► Confirm ─► Executing ─► Report
              ▲  │        │
              └──┘ (edit) └─► Cancel
```

1. **Review screen:** results are grouped by kind (Installers / Screenshots / Build artifacts / Arrange).
   - Screenshots show as a **thumbnail grid**. Thumbnails are decoded off the UI thread (`image` crate plus an LRU cache) or taken from the Windows shell thumbnail cache (`IShellItemImageFactory`), which is faster and free.
   - Installers show as a table: name, product, installed version, size, age, reasons.
   - Everything is **unticked by default except high-confidence items**. Users can open a file, show it in Explorer, or add it to the exclude list.
2. **Confirm:** a summary of N files and X GB, plus the 5 largest items. Permanent deletion requires typing or holding to confirm (holding a button for 1.5 s in the GUI, `--yes` plus an interactive prompt in the CLI).
3. **Type-enforced safety:**
   ```rust
   pub struct ExecutionPlan { items: Vec<PlannedAction> }       // built from the user's ticks
   pub struct ConfirmedPlan(ExecutionPlan, ConfirmationToken);  // only the UI layer can create a token
   pub fn execute(plan: ConfirmedPlan, log: &mut Journal) -> Report;
   ```
4. **Re-check just before acting:** for each item, read the metadata again and **skip it if its size or modified time changed** since the scan, or if the path is now a reparse point. This blocks time-of-check/time-of-use races.
5. **Permanent deletion** (as the spec requires): `std::fs::remove_file` / `remove_dir_all` on `\\?\` paths, clearing `FILE_ATTRIBUTE_READONLY` first. Errors are reported per item and never stop the whole run. Locked files (`ERROR_SHARING_VIOLATION`) are listed as "in use – skipped".
   - **Recommended extra:** a "Move to Recycle Bin" option (`trash` crate), with permanent as the default only if you insist. One setting covers both. Note: permanent removal frees the space but **is not secure erasure**, especially on SSDs. Don't advertise it as shredding.
6. **Log:** every action is appended to `%LOCALAPPDATA%\FileClean\journal\YYYY-MM-DD.jsonl` (path, size, hash prefix, action, result). Moves and archives can be **undone** from this log. Deletions are recorded for auditing.

### 2.7 Error handling

- Library crates: typed errors with **`thiserror`** (`ScanError`, `ClassifyError`, `ActionError { path, kind }`).
- Binaries: **`anyhow`** with context at the edges only.
- **One bad file never aborts a scan.** Per-entry errors (access denied, path too long, vanished) are collected into `ScanReport.errors` and counted in the UI.
- No `unwrap()`/`expect()` outside tests. Enforce with `#![deny(clippy::unwrap_used, clippy::expect_used)]` in `fc-core` and `fc-actions`.
- `tracing` + `tracing-appender` for rotating logs. `--verbose` sends them to stderr.

### 2.8 File arrangement features for developers

Arrangement only ever **moves** files (which can be undone through the log), so it's lower risk than cleaning. It runs through the same plan → preview → confirm pipeline.

| Feature | What it does |
|---|---|
| **Project inventory** | Finds every project root under the chosen folders and shows its type, size, size of build output, last git commit (`gix`, read-only), last modified time, and whether it has uncommitted changes. |
| **Build-artifact sweep** | Like kondo: frees `node_modules`, `target`, `.venv` and similar from projects idle for N days. It never touches a project with uncommitted changes. |
| **Duplicate / version-sprawl detector** | Groups folders such as `todo-app`, `todo-app-v2`, `todo-app-final`, `todo-app (1)` by normalised name similarity **plus** content overlap (blake3 hashes of source files, skipping artifacts). It suggests keeping the newest and archiving the rest. This is common with AI-assisted iteration. |
| **Workspace layout** | Suggests a standard layout and moves projects into it on approval: `~/dev/active`, `~/dev/archive/<year>`, `~/dev/sandbox` (throwaway AI experiments), `~/dev/forks`. |
| **Stale-project archiver** | Compresses projects with no commits or changes for N months into `archive/<name>-<date>.zip` (`zip` crate, artifacts excluded). Optionally removes the original only after checking the archive. |
| **Downloads organiser (rules engine)** | TOML rules in the style of organize. Examples: `*.pdf` goes to `Documents/PDFs/{year}`; `*.zip` is unpacked into `~/dev/sandbox` and the zip moved to the archive; datasets (`*.csv`, `*.parquet`) go to `~/data`. Filters: extension, glob, age, size, regex on name. Actions: move, rename (template), archive, tag. |
| **Stray file collector** | Finds code files sitting loose in Downloads/Desktop (`*.py`, `*.rs`, `*.tsx`, `*.ipynb`, exported AI chats) and suggests a home: the matching project or `sandbox/loose-<date>`. |
| **Watch mode (later)** | The `notify` crate watches Downloads and applies rules to new files after a grace period. Only `auto_apply = true` rules run unattended, and they may only move, never delete. |

Rule example:
```toml
[[rule]]
name    = "Old installers to archive"
filters = { kind = "installer", installed = true, min_age_days = 7 }
action  = { delete = true }            # always needs confirmation

[[rule]]
name    = "Loose zips from GitHub"
filters = { glob = "*-main.zip", location = "downloads" }
action  = { move_to = "~/dev/sandbox/{stem}", extract = true }
```

### 2.9 UI choice

| Option | Size / RAM | Thumbnail grid | Verdict |
|---|---|---|---|
| **egui / eframe** | ~5–8 MB binary, ~30–60 MB RAM | Easy (textures) | **Recommended.** Immediate-mode, all Rust, quick to build. |
| Slint | Small | Good | Solid alternative if a more polished native look matters. |
| Tauri | ~10 MB + WebView2 | Easy (HTML) | Heavier and needs JS skills. Only if you want a web UI. |
| ratatui (TUI) | Tiny | Only via sixel (`ratatui-image`) | Good for a later `fileclean tui`. The CLI covers terminal users first. |

---

## Phase 3 — Execution Roadmap

Each milestone ends with something you can run and tests that pass. The order follows the brief: scanner, then filters, then UI, then arrangement.

| # | Milestone | Deliverable | Done when |
|---|---|---|---|
| **M0** | Setup | Install the Rust toolchain (`rustup`, MSVC target). Create the workspace, CI (GitHub Actions `windows-latest`: fmt, clippy `-D warnings`, test), and the `tests/fixtures` generator. | `cargo test` passes in CI on Windows |
| **M1** | Scanning engine (`fc-core::scan`) | Parallel walker with jwalk, a walkdir baseline, junction/reparse safety, protected paths, error collection, streaming channel. `fileclean scan <dir> --json`. | Scans 1M files with no panic. Junction-loop fixture is not followed. Benchmarks recorded. |
| **M2** | Windows system layer (`fc-sys`) | Known folders, registry Uninstall listing, file-attribute helpers, last-access setting detection. | Unit tests on a real Windows runner |
| **M3** | Classifiers | Installer classifier (PE/MSI, already-installed check), screenshot classifier, each with an evidence trail. | Precision ≥ 95% on a hand-labelled fixture set of 200 files |
| **M4** | Policy filter | `config.toml`, pure `decide()`, property tests. | proptest: nothing below the age or confidence limits ever reaches a plan |
| **M5** | Actions + log (`fc-actions`) | `ExecutionPlan`/`ConfirmedPlan`, re-check before acting, permanent delete plus Recycle Bin option, JSONL log, undo for moves. `fileclean clean --dry-run` (the default) and `--execute`. | Fixture tests: changed files are skipped, read-only files are deleted, locked files are reported, and nothing outside the roots is touched |
| **M6** | GUI preview (`fc-gui`) | egui app: scan progress, grouped review, thumbnail grid, reason tooltips, confirm dialog, final report. | Manual test script passes. UI keeps 60 fps while scanning 500k files. |
| **M7** | Developer arrangement | Project inventory, artifact sweep, version-sprawl detector, rules engine, stale archiver, stray collector. | Every arrangement action can be undone from the log |
| **M8** | Hardening & release | Code signing, `longPathAware` manifest, MSI/winget package, crash reporting (local only), user docs. | Release checklist done |
| **M9** (optional) | Turbo mode and watch mode | MFT/USN reader (admin only), `notify` watcher. | Benchmarks show ≥5× faster than M1 |

### 3.1 Crates

| Area | Crates |
|---|---|
| Walking | `jwalk`, `walkdir`, `ignore`, `globset`, `crossbeam-channel`, `rayon` |
| Windows | `windows` (official bindings: known folders, shell thumbnails, attributes), `winreg`, `dunce` |
| File inspection | `pelite` (PE version info), `msi`, `imagesize`, `kamadak-exif`, `image` (thumbnails), `infer` (magic bytes) |
| Hashing / similarity | `blake3`, `strsim` |
| Projects / arrangement | `gix` (read-only git status), `zip`, `notify`, `trash` |
| Config / data | `serde`, `toml`, `serde_json`, `directories`, `time` |
| CLI / GUI | `clap` (derive), `indicatif`, `eframe`/`egui`, `egui_extras` |
| Errors / logs | `thiserror`, `anyhow`, `tracing`, `tracing-subscriber`, `tracing-appender` |
| Testing / benchmarks | `tempfile`, `assert_fs`, `proptest`, `insta`, `divan` (or `criterion`), `hyperfine` (external), `dhat` |

### 3.2 Testing strategy

- **Fixture generator:** builds trees with installers (sample NSIS/Inno/MSI stubs), PNG screenshots of display sizes, camera JPEGs with EXIF, junction loops, read-only files, locked files and 260+-character paths.
- **Safety suite (must always pass):** never cross a junction, never act outside the roots, never act on protected paths, skip files changed after the scan, dry-run writes nothing (check by comparing a tree hash before and after).
- **Classifier accuracy:** a labelled corpus checked with `insta` snapshots. Report precision and recall in CI.

### 3.3 Performance metrics & budgets

| Metric | How measured | Target (NVMe SSD, 8 cores) |
|---|---|---|
| Scan rate, warm cache | `divan` + `hyperfine` on a 1M-file fixture | ≥ 400k entries/s |
| Scan rate, cold cache | Same, after restart / standby flush | ≥ 80k entries/s |
| Time to first result | Timestamp of the first candidate in the UI | < 300 ms |
| Peak memory | `dhat` / Process Explorer on a 1M-file scan | < 150 MB (CLI), < 250 MB (GUI with thumbnails) |
| Thumbnail throughput | Shell thumbnail vs `image` decode | ≥ 200 thumbs/s; grid scrolls at 60 fps |
| Classifier cost | Inspections per second | PE inspect < 2 ms/file; header-only image size < 0.2 ms |
| Binary size | `cargo build --release`, LTO, `strip`, `panic=abort` | CLI < 5 MB, GUI < 12 MB |
| Comparison baselines | Same fixtures | Faster than `walkdir` single-thread by ≥ 3×; compare with `dua` |

Release profile:
```toml
[profile.release]
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
opt-level = 3
```

Benchmark results are stored per commit (`benches/results.csv`). CI fails if scan rate drops by more than 10%.

---

## Open decisions

1. **Permanent delete vs. Recycle Bin as the default.** The brief asks for permanent deletion. The design supports it, but I recommend Recycle Bin as the default with permanent delete as a setting. Accidental-loss reports are what sink cleanup tools.
2. **GUI toolkit:** egui (recommended) or Slint.
3. **Licence:** MIT/Apache-2.0 dual licence keeps reuse from czkawka/kondo/dua straightforward.
