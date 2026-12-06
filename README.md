# FileClean

**A fast, safe Windows cleaner for developers.** FileClean finds the setup files you already installed, the screenshots you pasted into AI chats months ago, and the `node_modules` / `target` / `.venv` folders of projects you stopped touching. It shows you everything before anything is removed.

Written in Rust. One small native `.exe`, no runtime, no telemetry.

**Website and download: [gacaca6.github.io/fileclean](https://gacaca6.github.io/fileclean/)**

[![CI](https://github.com/Gacaca6/fileclean/actions/workflows/ci.yml/badge.svg)](https://github.com/Gacaca6/fileclean/actions/workflows/ci.yml)

> Screenshots below are rendered by CI from the real app, using demo data.

![Overview](docs/screenshots/01-overview.png)

## What it finds

| | How it decides | Default rule |
|---|---|---|
| 📦 **Installers** | `.exe`/`.msi`/`.msix` in your folders. Reads the installer engine (Inno Setup, NSIS, WiX, Squirrel …) and product name from the file, then checks the Windows list of installed programs. | Pre-selected if the app **is already installed** and the file is 3+ days old. Not-installed setup files are only suggested after 60 days, and never pre-selected. |
| 🖼 **Screenshots** | Folder (`Screenshots`, ShareX, Greenshot…), name (`Screenshot …`, `image (3).png` from AI chats), exact screen resolution, and no camera EXIF data (so photos are left alone). | Pre-selected when confident and older than 14 days. |
| 🏗 **Build artifacts** | `node_modules`, `target`, `.venv`, `.next`, … only when the matching project file (`package.json`, `Cargo.toml`, `pyvenv.cfg`) is next to it. | Pre-selected when the project has been idle for 30+ days. |
| 🗂 **Project copies** | Folders like `todo-app`, `todo-app-v2`, `todo-app-final (1)`. | Suggests archiving the older copies into `_archive` (a move you can undo). |

Every item shows **why** it was flagged. All thresholds are adjustable in Settings.

### Whole PC (new in 0.2)

- **Space**: measures every folder on a drive (in parallel, links never followed, cloud-only files count as 0) and shows a block map plus the biggest folders anywhere. Measuring changes nothing.
- **Dev caches**: the places developer tools hide gigabytes, each with what it is, when it was last used, what happens after cleaning, and the tool's own command: npm, pnpm, Yarn, Bun, pip, uv, Cargo, Gradle, Maven, NuGet, Go, Dart/Flutter, Hugging Face, PyTorch, LM Studio and Ollama models, Playwright and Puppeteer browsers, Chrome and VS Code / Cursor / Windsurf / Trae / Qoder / Kiro / Antigravity caches, Android emulator snapshots and system images, Rust toolchains, WSL and Docker disks, VirtualBox VMs, Temp and crash dumps.
  - Only caches that rebuild themselves are pre-selected. Models and SDK images are review-only. Virtual disks, Ollama models and Rust toolchains are never deleted by FileClean: it shows the tool's own command instead.
  - Caches are deleted permanently, because in the Recycle Bin they would still use the space.

| Installers | Screenshots |
|---|---|
| ![Installers](docs/screenshots/02-installers.png) | ![Screenshots](docs/screenshots/03-screenshots.png) |
| **Projects** | **Confirm** |
| ![Projects](docs/screenshots/05-projects.png) | ![Confirm](docs/screenshots/08-confirm-recycle.png) |

### Design

- **Logo.** A geometric F with a cut foot and one tile drifting off its top bar: a file being tidied away. It sits on an ember tile, and ember is used for the logo only.
- **Colour.** Ink neutrals from `#0F1115` to `#E9EBEF`, plus three muted category hues: clay for installers, slate for screenshots, sage for build folders. The primary button is near-white on ink; there are no coloured fills behind active items.
- **Type.** Sora for titles and figures, Inter for text, JetBrains Mono for paths and counts.
- All tokens live in [`crates/fc-gui/src/theme.rs`](crates/fc-gui/src/theme.rs); icons and the logo are drawn in code in [`widgets.rs`](crates/fc-gui/src/widgets.rs).

## Safety

These are enforced in code and covered by tests:

- **Never follows links or junctions.** A junction pointing outside your folders is skipped, not entered (`never_follows_junctions_out_of_the_root`).
- **Only acts inside the folders you chose**, never on the folder itself, a drive root, your home folder, `C:\Windows`, Program Files, ProgramData or anything inside `.git` (`refuses_targets_outside_the_roots_and_links`).
- **Re-checks every file right before acting.** If its size or modified time changed since the scan, it is skipped (`skips_files_changed_since_the_scan`).
- **Nothing is removed without confirmation.** The code that deletes only accepts a plan the user confirmed. Permanent deletion needs a press-and-hold.
- **Recycle Bin or permanent: your choice.** Permanent deletion frees space immediately but is *not* secure erasure.
- **Everything is journaled** to `%LOCALAPPDATA%\FileClean\FileClean\data\journal\*.jsonl`. Archive moves can be undone.
- **OneDrive placeholders are never opened**, so scanning doesn't trigger downloads.

## Download

Grab `fileclean-gui.exe` (desktop app) and `fileclean.exe` (command line) from the [latest release](https://github.com/Gacaca6/fileclean/releases), or from the `fileclean-windows-x64` artifact of any [CI run](https://github.com/Gacaca6/fileclean/actions/workflows/ci.yml).

Run `fileclean-gui.exe --demo` to explore with sample data first; demo mode never touches your disk.

## Command line

```powershell
fileclean scan                       # what would be suggested (Downloads, Desktop, Screenshots)
fileclean scan --root D:\dev --json  # machine-readable
fileclean clean                      # dry run: prints the plan, changes nothing
fileclean clean --execute            # asks you to type "yes", then moves to the Recycle Bin
fileclean clean --execute --permanent
fileclean projects --root D:\dev     # project inventory + duplicate copies
fileclean arrange --root D:\dev --execute   # archive older copies
fileclean undo                       # put the last archive moves back
fileclean space                      # what is using the system drive (add a path, --depth, --json)
fileclean caches                     # developer caches and their clean commands
fileclean caches --clean recommended # dry run; add --execute to delete
fileclean doctor                     # what FileClean knows about this machine
```

## How it's built

```
crates/
  fc-core   scanning, classifiers, policy, safety guard, actions, journal (no UI)
  fc-cli    `fileclean` command line
  fc-gui    `fileclean-gui` desktop app (egui)
docs/DESIGN.md   research, architecture and roadmap
```

- Scanning: `walkdir` with `follow_links(false)`, plus a component-aware path guard.
- Installer detection reads only the first 8 MB of a file; screenshot detection reads only the image header.
- The UI is immediate-mode (egui). Its fonts (Sora, Inter, JetBrains Mono, all SIL OFL) are subset and embedded, about 380 KB, so it looks the same on every machine.

### Verified in CI on every push

Everything runs on a clean `windows-latest` machine:

1. Unit, property (`proptest`) and integration tests against real fixture folders, including real NTFS junctions and read-only files.
2. An end-to-end test of the release CLI (scan → dry run changes nothing → execute deletes).
3. Every screen of the GUI rendered to PNG with a software GPU (WARP) and uploaded as the `ui-screenshots` artifact.
4. `clippy -D warnings` and `rustfmt`.
5. A 100,000-file scan benchmark (throughput is printed in the log).
6. Release binaries, uploaded as an artifact.

Build it yourself:

```powershell
cargo test --workspace
cargo run --release -p fc-gui -- --demo
```

## Licence

MIT
