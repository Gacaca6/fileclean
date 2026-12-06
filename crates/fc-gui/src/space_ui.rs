//! The "Space" and "Dev caches" pages: where a drive's space went, and the
//! developer caches that can be given back.

use super::*;
use fc_core::devcache::{self, catalogue, CacheGroup, CacheItem, CacheSafety, DevCache};
use fc_core::safety::is_within;
use fc_core::sys::Drive;
use fc_core::{scan_space, SpaceNode, SpaceOptions, SpaceProgress, SpaceScan};
use std::collections::HashSet;
use std::sync::mpsc::TryRecvError;

/// State of the two whole-PC pages.
#[derive(Default)]
pub struct DevState {
    pub drives: Vec<Drive>,
    pub space: Option<SpaceScan>,
    /// The folder shown on the Space page.
    pub focus: Option<PathBuf>,
    pub space_root: Option<PathBuf>,
    space_rx: Option<Receiver<SpaceScan>>,
    space_progress: Arc<SpaceProgress>,
    space_cancel: Arc<AtomicBool>,
    space_t0: f64,
    pub caches: Vec<DevCache>,
    /// Selected cache items, by path.
    pub cache_sel: HashSet<PathBuf>,
    /// Expanded cache rows, by id.
    pub cache_open: HashSet<String>,
    caches_rx: Option<Receiver<Vec<DevCache>>>,
    pub caches_scanned: bool,
}

impl DevState {
    pub fn space_scanning(&self) -> bool {
        self.space_rx.is_some()
    }
    pub fn caches_loading(&self) -> bool {
        self.caches_rx.is_some()
    }

    fn set_caches(&mut self, caches: Vec<DevCache>) {
        self.cache_sel = caches
            .iter()
            .filter(|c| c.spec.safety == CacheSafety::Rebuilds)
            .flat_map(|c| c.items.iter().map(|i| i.path.clone()))
            .collect();
        self.caches = caches;
        self.caches_scanned = true;
    }

    pub fn selected_cache_items(&self) -> Vec<(&DevCache, &CacheItem)> {
        self.caches
            .iter()
            .filter(|c| c.deletable())
            .flat_map(|c| c.items.iter().map(move |i| (c, i)))
            .filter(|(_, i)| self.cache_sel.contains(&i.path))
            .collect()
    }

    pub fn selected_cache_bytes(&self) -> u64 {
        self.selected_cache_items()
            .iter()
            .map(|(_, i)| i.bytes)
            .sum()
    }

    /// Drop items that were deleted.
    pub fn forget(&mut self, done: &[PathBuf]) {
        let done: HashSet<&PathBuf> = done.iter().collect();
        for c in &mut self.caches {
            c.items.retain(|i| !done.contains(&i.path));
            c.bytes = c.items.iter().map(|i| i.bytes).sum();
        }
        self.caches.retain(|c| c.bytes > 0);
        self.cache_sel.retain(|p| !done.contains(p));
    }

    /// Sample data for demo mode and screenshots.
    pub fn demo() -> Self {
        let mut s = DevState {
            drives: vec![
                Drive {
                    root: PathBuf::from(r"C:\"),
                    total: 476 * GB,
                    free: 9 * GB,
                },
                Drive {
                    root: PathBuf::from(r"D:\"),
                    total: 931 * GB,
                    free: 512 * GB,
                },
            ],
            space_root: Some(PathBuf::from(r"C:\")),
            ..DevState::default()
        };
        let scan = demo_space();
        s.focus = Some(scan.root.path.clone());
        s.space = Some(scan);
        s.set_caches(demo_caches());
        s.cache_open.insert("huggingface".into());
        s
    }
}

const GB: u64 = 1_000_000_000;
const MB: u64 = 1_000_000;

fn dn(path: &str, own: u64, files: u64, system: bool, children: Vec<SpaceNode>) -> SpaceNode {
    let p = PathBuf::from(path);
    let mut children = children;
    children.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    SpaceNode {
        name: p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string()),
        bytes: own + children.iter().map(|c| c.bytes).sum::<u64>(),
        files: files + children.iter().map(|c| c.files).sum::<u64>(),
        children,
        other_bytes: own,
        system,
        unreadable: false,
        path: p,
    }
}

fn demo_space() -> SpaceScan {
    let u = r"C:\Users\you";
    let leaf = |p: &str, b: u64, f: u64| dn(&format!(r"{u}\{p}"), b, f, false, vec![]);
    let downloads = dn(
        &format!(r"{u}\Downloads"),
        9 * GB,
        2_400,
        false,
        vec![
            dn(
                &format!(r"{u}\Downloads\shop-app"),
                400 * MB,
                3_100,
                false,
                vec![leaf(r"Downloads\shop-app\node_modules", 9_800 * MB, 88_000)],
            ),
            dn(
                &format!(r"{u}\Downloads\voice-llm"),
                700 * MB,
                900,
                false,
                vec![
                    leaf(r"Downloads\voice-llm\.venv", 4_100 * MB, 41_000),
                    leaf(r"Downloads\voice-llm\checkpoints", 3_800 * MB, 12),
                ],
            ),
            leaf(r"Downloads\meter-app", 4_200 * MB, 61_000),
            leaf(
                r"Downloads\flutter_windows_3.32.5-stable",
                3_200 * MB,
                24_000,
            ),
            leaf(r"Downloads\Telegram Desktop", 3_000 * MB, 1_900),
        ],
    );
    let local = dn(
        &format!(r"{u}\AppData\Local"),
        3 * GB,
        30_000,
        false,
        vec![
            leaf(r"AppData\Local\CapCut", 17_700 * MB, 9_000),
            leaf(r"AppData\Local\Google", 12_200 * MB, 25_000),
            leaf(r"AppData\Local\Android", 8_700 * MB, 39_000),
            leaf(r"AppData\Local\Temp", 2_900 * MB, 11_000),
            leaf(r"AppData\Local\npm-cache", 2_200 * MB, 4_900),
            leaf(r"AppData\Local\wsl", 2_200 * MB, 2),
        ],
    );
    let roaming = dn(
        &format!(r"{u}\AppData\Roaming"),
        2 * GB,
        9_000,
        false,
        vec![
            leaf(r"AppData\Roaming\Claude", 11_900 * MB, 16_000),
            leaf(r"AppData\Roaming\Cursor", 1_400 * MB, 6_000),
        ],
    );
    let home = dn(
        u,
        GB,
        800,
        false,
        vec![
            downloads,
            dn(&format!(r"{u}\AppData"), 0, 0, false, vec![local, roaming]),
            leaf("VirtualBox VMs", 23_900 * MB, 40),
            leaf("Documents", 8_400 * MB, 6_000),
            leaf("Desktop", 7_100 * MB, 900),
            leaf(".cache", 5_900 * MB, 31_000),
            leaf(".android", 4_300 * MB, 116),
            leaf(".gradle", 3_300 * MB, 14_000),
        ],
    );
    let root = dn(
        r"C:\",
        19 * GB,
        3,
        false,
        vec![
            dn(r"C:\Users", 0, 0, false, vec![home]),
            dn(r"C:\Windows", 45 * GB, 310_000, true, vec![]),
            dn(r"C:\Games", 36 * GB, 4_000, false, vec![]),
            dn(r"C:\Program Files (x86)", 18 * GB, 60_000, true, vec![]),
            dn(r"C:\ProgramData", 12_600 * MB, 40_000, true, vec![]),
            dn(r"C:\Program Files", 10_800 * MB, 45_000, true, vec![]),
            dn(r"C:\Android", 8_600 * MB, 30_000, false, vec![]),
            dn(r"C:\Temp", 6_800 * MB, 2_000, false, vec![]),
        ],
    );
    SpaceScan {
        stats: fc_core::space::SpaceStats {
            files: root.files,
            dirs: 412_390,
            links_skipped: 37,
            unreadable: 112,
            elapsed_ms: 41_800,
            cancelled: false,
        },
        root,
    }
}

fn demo_caches() -> Vec<DevCache> {
    let now = SystemTime::now();
    let days = |d: u64| now - Duration::from_secs(d * 86_400);
    let spec = |id: &str| catalogue().into_iter().find(|s| s.id == id);
    let mk = |id: &str, loc: &str, items: &[(&str, u64, u64)]| -> Option<DevCache> {
        let spec = spec(id)?;
        let items: Vec<CacheItem> = items
            .iter()
            .map(|(name, bytes, age)| CacheItem {
                path: PathBuf::from(loc).join(name),
                is_dir: !name.contains('.') || name.starts_with("models--"),
                bytes: *bytes,
                last_used: days(*age),
            })
            .collect();
        Some(DevCache {
            spec,
            locations: vec![PathBuf::from(loc)],
            bytes: items.iter().map(|i| i.bytes).sum(),
            last_used: items.iter().map(|i| i.last_used).max(),
            items,
        })
    };
    let l = r"C:\Users\you\AppData\Local";
    let h = r"C:\Users\you";
    let r = r"C:\Users\you\AppData\Roaming";
    let mut v: Vec<DevCache> = [
        mk(
            "npm",
            &format!(r"{l}\npm-cache"),
            &[
                ("_cacache", 2_050 * MB, 2),
                ("_npx", 120 * MB, 9),
                ("_logs", 30 * MB, 1),
            ],
        ),
        mk(
            "huggingface",
            &format!(r"{h}\.cache\huggingface\hub"),
            &[
                ("models--openai--whisper-small", 970 * MB, 40),
                ("models--onnx-community--Kokoro-82M-v1.0-ONNX", 330 * MB, 3),
                (
                    "models--sentence-transformers--all-MiniLM-L6-v2",
                    91 * MB,
                    120,
                ),
            ],
        ),
        mk(
            "avd-snapshots",
            &format!(r"{h}\.android\avd\Pixel_7_API_34.avd\snapshots"),
            &[("default_boot", 2_150 * MB, 61)],
        ),
        mk(
            "gradle",
            &format!(r"{h}\.gradle\caches"),
            &[
                ("modules-2", 1_100 * MB, 61),
                ("transforms-4", 160 * MB, 61),
            ],
        ),
        mk(
            "playwright",
            &format!(r"{l}\ms-playwright"),
            &[
                ("chromium-1140", 480 * MB, 75),
                ("firefox-1458", 260 * MB, 75),
                ("webkit-2070", 160 * MB, 75),
            ],
        ),
        mk(
            "cursor-cache",
            &format!(r"{r}\Cursor"),
            &[
                ("CachedData", 610 * MB, 30),
                ("Cache", 220 * MB, 1),
                ("logs", 140 * MB, 1),
            ],
        ),
        mk(
            "vscode-cache",
            &format!(r"{r}\Code"),
            &[
                ("CachedData", 380 * MB, 45),
                ("CachedExtensionVSIXs", 110 * MB, 45),
            ],
        ),
        mk(
            "chrome",
            &format!(r"{l}\Google\Chrome\User Data\Default"),
            &[
                ("Cache", 1_400 * MB, 0),
                ("Code Cache", 520 * MB, 0),
                ("GPUCache", 40 * MB, 0),
            ],
        ),
        mk(
            "temp",
            &format!(r"{l}\Temp"),
            &[
                ("onnx-export-7f2c", 900 * MB, 21),
                ("pip-build-env-h3k", 310 * MB, 33),
                ("chrome_drag42", 90 * MB, 8),
            ],
        ),
        mk(
            "pip",
            &format!(r"{l}\pip\cache"),
            &[("http-v2", 640 * MB, 12), ("wheels", 210 * MB, 12)],
        ),
        mk(
            "wsl",
            &format!(r"{l}\wsl\{{78739dd3}}"),
            &[("ext4.vhdx", 2_190 * MB, 5)],
        ),
        mk(
            "ollama",
            &format!(r"{h}\.ollama\models"),
            &[("blobs", 990 * MB, 50), ("manifests", MB, 50)],
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    v
}

fn safety_style(s: CacheSafety) -> (&'static str, Color32) {
    match s {
        CacheSafety::Rebuilds => ("rebuilds itself", BUILD),
        CacheSafety::Review => ("review first", WARN),
        CacheSafety::UseTool => ("use its own tool", TEXT_2),
    }
}

fn days_since(t: SystemTime) -> f64 {
    SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs_f64() / 86_400.0)
        .unwrap_or(0.0)
}

/// Split `items` (sorted largest first) into tiles filling `r`.
fn split_tiles(items: &[(usize, f64)], r: Rect, out: &mut Vec<(usize, Rect)>) {
    match items.len() {
        0 => {}
        1 => out.push((items[0].0, r)),
        _ => {
            let total: f64 = items.iter().map(|i| i.1).sum();
            let mut acc = items[0].1;
            let mut k = 1;
            while k < items.len() - 1 && acc + items[k].1 <= total / 2.0 {
                acc += items[k].1;
                k += 1;
            }
            let f = if total > 0.0 {
                (acc / total) as f32
            } else {
                0.5
            };
            let (a, b) = if r.width() >= r.height() {
                let x = r.left() + r.width() * f;
                (
                    Rect::from_min_max(r.min, egui::pos2(x, r.bottom())),
                    Rect::from_min_max(egui::pos2(x, r.top()), r.max),
                )
            } else {
                let y = r.top() + r.height() * f;
                (
                    Rect::from_min_max(r.min, egui::pos2(r.right(), y)),
                    Rect::from_min_max(egui::pos2(r.left(), y), r.max),
                )
            };
            split_tiles(&items[..k], a, out);
            split_tiles(&items[k..], b, out);
        }
    }
}

const TILE_COLORS: [Color32; 4] = [SCREENSHOT, INSTALLER, BUILD, WARN];

impl FileCleanApp {
    // ---------- background work ----------

    pub(super) fn dev_poll(&mut self, ctx: &egui::Context) {
        let got = self.dev.space_rx.as_ref().map(|rx| rx.try_recv());
        match got {
            Some(Ok(scan)) => {
                self.dev.space_rx = None;
                self.dev.focus = Some(scan.root.path.clone());
                self.dev.space = Some(scan);
                self.dev.drives = sys::fixed_drives();
            }
            Some(Err(TryRecvError::Empty)) => ctx.request_repaint_after(Duration::from_millis(120)),
            Some(Err(TryRecvError::Disconnected)) => self.dev.space_rx = None,
            None => {}
        }
        let got = self.dev.caches_rx.as_ref().map(|rx| rx.try_recv());
        match got {
            Some(Ok(c)) => {
                self.dev.caches_rx = None;
                self.dev.set_caches(c);
            }
            Some(Err(TryRecvError::Empty)) => ctx.request_repaint_after(Duration::from_millis(150)),
            Some(Err(TryRecvError::Disconnected)) => self.dev.caches_rx = None,
            None => {}
        }
    }

    fn start_space_scan(&mut self, ctx: &egui::Context, root: PathBuf) {
        if self.demo {
            self.toast(ctx, "Demo mode: showing a sample drive");
            return;
        }
        let (tx, rx) = channel();
        self.dev.space_rx = Some(rx);
        self.dev.space_root = Some(root.clone());
        self.dev.space_progress = Arc::new(SpaceProgress::default());
        self.dev.space_cancel = Arc::new(AtomicBool::new(false));
        self.dev.space_t0 = ctx.input(|i| i.time);
        let progress = self.dev.space_progress.clone();
        let cancel = self.dev.space_cancel.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let scan = scan_space(&root, &SpaceOptions::default(), &cancel, &progress);
            let _ = tx.send(scan);
            repaint.request_repaint();
        });
    }

    fn start_caches(&mut self, ctx: &egui::Context) {
        if self.demo {
            self.dev.set_caches(demo_caches());
            self.toast(ctx, "Demo mode: showing sample caches");
            return;
        }
        let (tx, rx) = channel();
        self.dev.caches_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let caches = devcache::find_caches(&AtomicBool::new(false));
            let _ = tx.send(caches);
            repaint.request_repaint();
        });
    }

    pub(super) fn caches_plan(&self) -> ExecutionPlan {
        devcache::plan_for(self.dev.selected_cache_items())
    }

    // ---------- header buttons ----------

    pub(super) fn dev_header_actions(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        match self.view {
            View::Space => {
                if self.dev.space_scanning() {
                    if secondary_button(ui, "Stop").clicked() {
                        self.dev.space_cancel.store(true, Ordering::Relaxed);
                    }
                } else if let Some(root) = self.dev.space_root.clone() {
                    if secondary_button_icon(ui, "Rescan", Some(Icon::Refresh)).clicked() {
                        self.start_space_scan(&ctx, root);
                    }
                }
            }
            View::Caches => {
                if self.dev.caches_loading() {
                    primary_button(ui, "Measuring…", false);
                } else if !self.dev.caches_scanned {
                    if primary_button(ui, "Find caches", true).clicked() {
                        self.start_caches(&ctx);
                    }
                } else if secondary_button_icon(ui, "Refresh", Some(Icon::Refresh)).clicked() {
                    self.start_caches(&ctx);
                }
            }
            _ => {}
        }
    }

    // ---------- Space ----------

    pub(super) fn space_view(&mut self, ui: &mut Ui) {
        if self.dev.drives.is_empty() && !self.demo {
            self.dev.drives = sys::fixed_drives();
        }
        let mut scan_drive: Option<PathBuf> = None;
        let mut focus_to: Option<PathBuf> = None;
        let mut goto_caches = false;
        let now = ui.input(|i| i.time);
        let cache_locs: Vec<PathBuf> = self
            .dev
            .caches
            .iter()
            .flat_map(|c| c.locations.iter().cloned())
            .collect();
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            // Drives
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for d in &self.dev.drives {
                    let active = self.dev.space_root.as_ref() == Some(&d.root);
                    if drive_card(ui, d, active).clicked() && !self.dev.space_scanning() {
                        scan_drive = Some(d.root.clone());
                    }
                }
            });
            ui.add_space(16.0);

            if self.dev.space_scanning() {
                let p = &self.dev.space_progress;
                let files = p.files.load(Ordering::Relaxed);
                let bytes = p.bytes.load(Ordering::Relaxed);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!(
                            "Measuring {}…",
                            self.dev
                                .space_root
                                .as_ref()
                                .map(|r| r.display().to_string())
                                .unwrap_or_default()
                        ))
                        .font(heading(18.0))
                        .color(TEXT),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{} counted in {} files · {:.0} s",
                            human_bytes(bytes),
                            fmt_int(files),
                            now - self.dev.space_t0
                        ))
                        .font(regular(13.0))
                        .color(MUTED),
                    );
                    ui.add_space(12.0);
                    progress_bar(ui, ui.available_width(), None);
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Read-only: nothing is changed. Links and junctions are not followed.")
                            .font(regular(12.0))
                            .color(FAINT),
                    );
                });
                return;
            }

            let Some(scan) = &self.dev.space else {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Where did my space go?")
                            .font(heading(18.0))
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(
                            "Click a drive above. FileClean measures every folder on it and shows the biggest ones. Nothing is changed.",
                        )
                        .color(MUTED),
                    );
                });
                return;
            };

            let focus = self.dev.focus.clone().unwrap_or_else(|| scan.root.path.clone());
            let node = scan.root.find(&focus).unwrap_or(&scan.root);

            // Breadcrumb from the drive down to the focused folder.
            let mut chain = vec![&scan.root];
            while let Some(last) = chain.last() {
                if last.path == node.path {
                    break;
                }
                match last.children.iter().find(|c| is_within(&node.path, &c.path)) {
                    Some(c) => chain.push(c),
                    None => break,
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, n) in chain.iter().enumerate() {
                    if i > 0 {
                        icon(ui, 14.0, Icon::ChevronRight, FAINT);
                    }
                    let label = if i == 0 { n.path.display().to_string() } else { n.name.clone() };
                    let last = i + 1 == chain.len();
                    if text_button(ui, &label, if last { TEXT } else { MUTED }).clicked() {
                        focus_to = Some(n.path.clone());
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} files · measured in {:.1} s · {} folders unreadable",
                            fmt_int(scan.stats.files),
                            scan.stats.elapsed_ms as f64 / 1000.0,
                            fmt_int(scan.stats.unreadable)
                        ))
                        .font(regular(12.0))
                        .color(MUTED),
                    );
                });
            });
            ui.add_space(10.0);

            // Treemap of the focused folder.
            card().inner_margin(10.0_f32).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(p) = treemap(ui, node, 300.0, &cache_locs) {
                    focus_to = Some(p);
                }
            });
            ui.add_space(14.0);

            let hot = scan.root.hotspots(12);
            ui.columns(2, |cols| {
                card().show(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Inside {}", if node.name.is_empty() { node.path.display().to_string() } else { node.name.clone() }))
                                .font(heading(16.0))
                                .color(TEXT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(human_bytes(node.bytes)).font(heading(16.0)).color(TEXT));
                        });
                    });
                    ui.add_space(6.0);
                    if node.children.is_empty() {
                        ui.label(
                            RichText::new("No big folders inside: the space is in files directly here.")
                                .font(regular(13.0))
                                .color(MUTED),
                        );
                    }
                    for c in node.children.iter().take(14) {
                        let is_cache = cache_locs.iter().any(|l| is_within(&c.path, l));
                        let r = size_row(ui, &c.name, None, c.bytes, node.bytes, c.system, is_cache);
                        if r.clicked() {
                            focus_to = Some(c.path.clone());
                        }
                    }
                    if node.other_bytes > 0 {
                        size_row(ui, "Files and small folders", None, node.other_bytes, node.bytes, false, false);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if !self.demo && text_button(ui, "Open in Explorer", TEXT_2).clicked() {
                            sys::reveal_in_explorer(&node.path);
                        }
                    });
                });
                card().show(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Biggest folders").font(heading(16.0)).color(TEXT));
                    ui.label(
                        RichText::new("The largest folders anywhere on the drive, system folders left out")
                            .font(regular(12.5))
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    let top = hot.first().map(|n| n.bytes).unwrap_or(1);
                    for n in &hot {
                        let is_cache = cache_locs.iter().any(|l| is_within(&n.path, l));
                        let r = size_row(ui, &n.name, Some(&short_path(&n.path)), n.bytes, top, n.system, is_cache);
                        if r.clicked() {
                            focus_to = Some(n.path.clone());
                        }
                    }
                    if !self.dev.caches_scanned {
                        ui.add_space(8.0);
                        if text_button(ui, "Check developer caches →", TEXT_2).clicked() {
                            goto_caches = true;
                        }
                    }
                });
            });
        });
        let ctx = ui.ctx().clone();
        if let Some(root) = scan_drive {
            self.start_space_scan(&ctx, root);
        }
        if let Some(p) = focus_to {
            self.dev.focus = Some(p);
        }
        if goto_caches {
            self.view = View::Caches;
            self.start_caches(&ctx);
        }
    }

    // ---------- Dev caches ----------

    pub(super) fn caches_view(&mut self, ui: &mut Ui) {
        if self.dev.caches_loading() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Measuring developer caches…")
                        .font(heading(18.0))
                        .color(TEXT),
                );
                ui.add_space(10.0);
                progress_bar(ui, ui.available_width(), None);
            });
            return;
        }
        if !self.dev.caches_scanned {
            let mut find = false;
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Give your disk back").font(heading(18.0)).color(TEXT));
                ui.label(
                    RichText::new(
                        "FileClean checks the places developer tools hide gigabytes: npm, pip, Cargo and Gradle caches, \
                         Hugging Face and Ollama models, test browsers, editor caches, emulator snapshots and WSL disks.",
                    )
                    .color(MUTED),
                );
                ui.add_space(12.0);
                if primary_button(ui, "Find caches", true).clicked() {
                    find = true;
                }
            });
            if find {
                let ctx = ui.ctx().clone();
                self.start_caches(&ctx);
            }
            return;
        }
        let total: u64 = self.dev.caches.iter().map(|c| c.bytes).sum();
        let sel_bytes = self.dev.selected_cache_bytes();
        let sel_n = self.dev.selected_cache_items().len();
        let mut open_modal = false;
        let mut toggle_open: Option<String> = None;
        let mut toggle_items: Option<(Vec<PathBuf>, bool)> = None;
        let mut copy: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("IN DEVELOPER CACHES")
                                    .font(semibold(11.0))
                                    .color(MUTED),
                            );
                            let (num, unit) = split_bytes(total);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(num).font(heading(40.0)).color(TEXT));
                                ui.label(RichText::new(unit).font(heading(20.0)).color(MUTED));
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{} in {} places · {} selected",
                                    human_bytes(total),
                                    self.dev.caches.len(),
                                    human_bytes(sel_bytes)
                                ))
                                .font(regular(13.0))
                                .color(MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let label = format!("Clean {} selected", human_bytes(sel_bytes));
                            if primary_button(ui, &label, sel_n > 0).clicked() && sel_n > 0 {
                                open_modal = true;
                            }
                        });
                    });
                });
                ui.add_space(16.0);

                let mut groups: Vec<CacheGroup> =
                    self.dev.caches.iter().map(|c| c.spec.group).collect();
                groups.sort();
                groups.dedup();
                for g in groups {
                    section_label(ui, &g.label().to_uppercase());
                    card()
                        .inner_margin(Margin {
                            left: 16.0,
                            right: 16.0,
                            top: 4.0,
                            bottom: 4.0,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (ci, c) in self
                                .dev
                                .caches
                                .iter()
                                .enumerate()
                                .filter(|(_, c)| c.spec.group == g)
                            {
                                let open = self.dev.cache_open.contains(c.id());
                                let paths: Vec<PathBuf> =
                                    c.items.iter().map(|i| i.path.clone()).collect();
                                let n_sel = paths
                                    .iter()
                                    .filter(|p| self.dev.cache_sel.contains(*p))
                                    .count();
                                let w = ui.available_width();
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                                if ci > 0 {
                                    ui.painter().hline(
                                        rect.x_range(),
                                        rect.top(),
                                        Stroke::new(1.0_f32, BORDER),
                                    );
                                }
                                let cy = rect.center().y;
                                // Checkbox
                                let cb = Rect::from_center_size(
                                    egui::pos2(rect.left() + 10.0, cy),
                                    vec2(18.0, 18.0),
                                );
                                if c.deletable() {
                                    let cr = ui.interact(
                                        cb.expand(6.0),
                                        ui.id().with(("cache-cb", c.id())),
                                        Sense::click(),
                                    );
                                    paint_check(ui, cb, n_sel > 0, cr.hovered());
                                    if cr.clicked() {
                                        toggle_items = Some((paths.clone(), n_sel == 0));
                                    }
                                } else {
                                    paint_icon(ui.painter(), cb, Icon::Shield, FAINT);
                                }
                                let x = rect.left() + 34.0;
                                let p = ui.painter();
                                p.text(
                                    egui::pos2(x, cy - 9.0),
                                    Align2::LEFT_CENTER,
                                    &c.spec.name,
                                    semibold(14.0),
                                    if resp.hovered() { Color32::WHITE } else { TEXT },
                                );
                                let what = ellipsize(ui, &c.spec.what, regular(12.0), w * 0.52);
                                let p = ui.painter();
                                p.text(
                                    egui::pos2(x, cy + 10.0),
                                    Align2::LEFT_CENTER,
                                    what,
                                    regular(12.0),
                                    MUTED,
                                );
                                let (label, color) = safety_style(c.spec.safety);
                                paint_pill(
                                    p,
                                    egui::pos2(rect.left() + w * 0.62, cy),
                                    Align2::LEFT_CENTER,
                                    label,
                                    color,
                                    RAISED,
                                );
                                if let Some(t) = c.last_used {
                                    p.text(
                                        egui::pos2(rect.left() + w * 0.80, cy),
                                        Align2::RIGHT_CENTER,
                                        format!("used {}", human_ago(days_since(t))),
                                        regular(12.0),
                                        MUTED,
                                    );
                                }
                                p.text(
                                    egui::pos2(rect.right() - 30.0, cy),
                                    Align2::RIGHT_CENTER,
                                    human_bytes(c.bytes),
                                    heading(15.0),
                                    TEXT,
                                );
                                paint_icon(
                                    p,
                                    Rect::from_center_size(
                                        egui::pos2(rect.right() - 10.0, cy),
                                        vec2(16.0, 16.0),
                                    ),
                                    Icon::ChevronRight,
                                    MUTED,
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    toggle_open = Some(c.id().to_string());
                                }
                                if open {
                                    egui::Frame::none()
                                        .fill(RAISED)
                                        .rounding(R_CTRL)
                                        .inner_margin(Margin::symmetric(14.0, 12.0))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&c.spec.what)
                                                        .font(regular(13.0))
                                                        .color(TEXT_2),
                                                )
                                                .wrap(),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "After cleaning: {}",
                                                        c.spec.after
                                                    ))
                                                    .font(regular(13.0))
                                                    .color(TEXT_2),
                                                )
                                                .wrap(),
                                            );
                                            if let Some(cmd) = &c.spec.command {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(format!("$ {cmd}"))
                                                            .font(mono(12.0))
                                                            .color(TEXT),
                                                    );
                                                    if text_button(ui, "Copy", MUTED).clicked() {
                                                        copy = Some(cmd.clone());
                                                    }
                                                });
                                            }
                                            for l in &c.locations {
                                                ui.label(
                                                    RichText::new(short_path(l))
                                                        .font(mono(11.0))
                                                        .color(FAINT),
                                                );
                                            }
                                            ui.add_space(6.0);
                                            for it in c.items.iter().take(10) {
                                                let (r, rr) = ui.allocate_exact_size(
                                                    vec2(ui.available_width(), 28.0),
                                                    Sense::click(),
                                                );
                                                let sel = self.dev.cache_sel.contains(&it.path);
                                                if c.deletable() {
                                                    paint_check(
                                                        ui,
                                                        Rect::from_center_size(
                                                            egui::pos2(
                                                                r.left() + 9.0,
                                                                r.center().y,
                                                            ),
                                                            vec2(16.0, 16.0),
                                                        ),
                                                        sel,
                                                        rr.hovered(),
                                                    );
                                                    if rr.clicked() {
                                                        toggle_items =
                                                            Some((vec![it.path.clone()], !sel));
                                                    }
                                                }
                                                let name = it
                                                    .path
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().into_owned())
                                                    .unwrap_or_default();
                                                let name = ellipsize(
                                                    ui,
                                                    &name,
                                                    mono(12.0),
                                                    r.width() * 0.6,
                                                );
                                                let p = ui.painter();
                                                p.text(
                                                    egui::pos2(r.left() + 28.0, r.center().y),
                                                    Align2::LEFT_CENTER,
                                                    name,
                                                    mono(12.0),
                                                    TEXT,
                                                );
                                                p.text(
                                                    egui::pos2(r.right() - 90.0, r.center().y),
                                                    Align2::RIGHT_CENTER,
                                                    human_ago(days_since(it.last_used)),
                                                    regular(12.0),
                                                    MUTED,
                                                );
                                                p.text(
                                                    egui::pos2(r.right(), r.center().y),
                                                    Align2::RIGHT_CENTER,
                                                    human_bytes(it.bytes),
                                                    heading(13.0),
                                                    TEXT,
                                                );
                                            }
                                            if c.items.len() > 10 {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "and {} more",
                                                        c.items.len() - 10
                                                    ))
                                                    .font(regular(12.0))
                                                    .color(MUTED),
                                                );
                                            }
                                        });
                                    ui.add_space(8.0);
                                }
                            }
                        });
                    ui.add_space(14.0);
                }
            });
        if let Some(id) = toggle_open {
            if !self.dev.cache_open.remove(&id) {
                self.dev.cache_open.insert(id);
            }
        }
        if let Some((paths, on)) = toggle_items {
            for p in paths {
                if on {
                    self.dev.cache_sel.insert(p);
                } else {
                    self.dev.cache_sel.remove(&p);
                }
            }
        }
        if let Some(cmd) = copy {
            ui.ctx().copy_text(cmd);
            let ctx = ui.ctx().clone();
            self.toast(&ctx, "Command copied");
        }
        if open_modal {
            self.modal = Some(Modal::ConfirmCaches);
        }
    }

    /// Body of the "clean caches" confirmation. Sets `confirmed`/`close`.
    pub(super) fn caches_modal(&mut self, ui: &mut Ui, confirmed: &mut bool, close: &mut bool) {
        let items = self.dev.selected_cache_items();
        let n = items.len();
        let bytes: u64 = items.iter().map(|(_, i)| i.bytes).sum();
        let mut per: Vec<(&str, u64)> = Vec::new();
        for (c, i) in &items {
            match per
                .iter_mut()
                .find(|(name, _)| *name == c.spec.name.as_str())
            {
                Some(e) => e.1 += i.bytes,
                None => per.push((c.spec.name.as_str(), i.bytes)),
            }
        }
        per.sort_by_key(|a| std::cmp::Reverse(a.1));
        ui.horizontal_top(|ui| {
            icon_tile(ui, 40.0, Icon::Trash, DANGER);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Clean {} from {} caches?",
                        human_bytes(bytes),
                        per.len()
                    ))
                    .font(heading(22.0))
                    .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "{n} items are deleted permanently and the space is free right away."
                    ))
                    .font(regular(14.0))
                    .color(MUTED),
                );
            });
        });
        ui.add_space(14.0);
        for (name, b) in per.iter().take(7) {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let p = ui.painter();
            p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
            p.text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                *name,
                regular(13.5),
                TEXT,
            );
            p.text(
                rect.right_center(),
                Align2::RIGHT_CENTER,
                human_bytes(*b),
                heading(13.0),
                TEXT,
            );
        }
        ui.add_space(12.0);
        egui::Frame::none()
            .fill(RAISED)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(12.0_f32)
            .inner_margin(Margin::symmetric(14.0, 12.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    icon(ui, 18.0, Icon::Shield, TEXT_2);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "These are caches: tools download or rebuild them when needed. They skip the Recycle Bin \
                                 because there they would still use the space. Files in use are skipped, and every item is \
                                 written to the journal.",
                            )
                            .font(regular(13.0))
                            .color(TEXT_2),
                        )
                        .wrap(),
                    );
                });
            });
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Keep holding to clean {}", human_bytes(bytes));
                if hold_button(ui, &mut self.hold_start, self.hold_preview, &label) {
                    *confirmed = true;
                }
                if secondary_button(ui, "Cancel").clicked() {
                    *close = true;
                }
            });
        });
    }
}

/// A drive tile: letter, used bar, free space. Click to measure it.
fn drive_card(ui: &mut Ui, d: &Drive, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(250.0, 92.0), Sense::click());
    let p = ui.painter();
    let hovered = resp.hovered();
    p.rect_filled(rect, Rounding::same(R_CARD), SURFACE);
    p.rect_stroke(
        rect,
        Rounding::same(R_CARD),
        Stroke::new(1.0_f32, if active || hovered { BORDER_HI } else { BORDER }),
    );
    let inner = rect.shrink(16.0);
    let used = d.total.saturating_sub(d.free);
    let frac = if d.total > 0 {
        used as f32 / d.total as f32
    } else {
        0.0
    };
    p.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        d.root.display().to_string().trim_end_matches('\\'),
        heading(20.0),
        TEXT,
    );
    p.text(
        inner.right_top() + vec2(0.0, 4.0),
        Align2::RIGHT_TOP,
        format!("{} free", human_bytes(d.free)),
        semibold(13.0),
        if frac > 0.95 { DANGER } else { TEXT_2 },
    );
    let bar = Rect::from_min_size(
        egui::pos2(inner.left(), inner.top() + 34.0),
        vec2(inner.width(), 6.0),
    );
    p.rect_filled(bar, Rounding::same(3.0), RAISED);
    let mut fill = bar;
    fill.set_width(bar.width() * frac);
    p.rect_filled(
        fill,
        Rounding::same(3.0),
        if frac > 0.95 { DANGER } else { TEXT_2 },
    );
    p.text(
        inner.left_bottom(),
        Align2::LEFT_BOTTOM,
        format!("{} of {} used", human_bytes(used), human_bytes(d.total)),
        regular(12.0),
        MUTED,
    );
    p.text(
        inner.right_bottom(),
        Align2::RIGHT_BOTTOM,
        if active { "Measured" } else { "Measure" },
        semibold(12.0),
        if hovered { TEXT } else { MUTED },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One folder row: name (and path), a share bar and the size.
fn size_row(
    ui: &mut Ui,
    name: &str,
    sub: Option<&str>,
    bytes: u64,
    of: u64,
    system: bool,
    cache: bool,
) -> egui::Response {
    let w = ui.available_width();
    let h = if sub.is_some() { 46.0 } else { 38.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
    let name_e = ellipsize(ui, name, semibold(13.5), w * 0.55);
    let p = ui.painter();
    let top = rect.top() + 12.0;
    p.text(
        egui::pos2(rect.left(), top),
        Align2::LEFT_CENTER,
        name_e,
        semibold(13.5),
        if hovered { Color32::WHITE } else { TEXT },
    );
    let mut tag_x = rect.left() + w * 0.58;
    if system {
        tag_x += paint_pill(
            p,
            egui::pos2(tag_x, top),
            Align2::LEFT_CENTER,
            "system",
            MUTED,
            RAISED,
        ) + 6.0;
    }
    if cache {
        paint_pill(
            p,
            egui::pos2(tag_x, top),
            Align2::LEFT_CENTER,
            "dev cache",
            BUILD,
            RAISED,
        );
    }
    p.text(
        egui::pos2(rect.right(), top),
        Align2::RIGHT_CENTER,
        human_bytes(bytes),
        heading(13.5),
        TEXT,
    );
    let mut y = top + 13.0;
    if let Some(s) = sub {
        let s = ellipsize(ui, s, mono(11.0), w * 0.9);
        ui.painter().text(
            egui::pos2(rect.left(), y),
            Align2::LEFT_CENTER,
            s,
            mono(11.0),
            FAINT,
        );
        y += 12.0;
    }
    let bar = Rect::from_min_size(egui::pos2(rect.left(), y), vec2(w, 3.0));
    let p = ui.painter();
    p.rect_filled(bar, Rounding::same(1.5), RAISED);
    let mut fill = bar;
    fill.set_width(w * (bytes as f32 / of.max(1) as f32).clamp(0.0, 1.0));
    p.rect_filled(
        fill,
        Rounding::same(1.5),
        if cache {
            BUILD
        } else if system {
            FAINT
        } else {
            TEXT_2
        },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A treemap of `node`'s subfolders. Returns the folder clicked, if any.
fn treemap(ui: &mut Ui, node: &SpaceNode, height: f32, cache_locs: &[PathBuf]) -> Option<PathBuf> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let shown: Vec<&SpaceNode> = node.children.iter().take(30).collect();
    let rest: u64 = node.bytes - shown.iter().map(|c| c.bytes).sum::<u64>();
    let mut items: Vec<(usize, f64)> = shown
        .iter()
        .enumerate()
        .map(|(i, c)| (i, c.bytes as f64))
        .collect();
    if rest > 0 {
        items.push((usize::MAX, rest as f64));
    }
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut tiles = Vec::new();
    split_tiles(&items, rect, &mut tiles);
    let mut clicked = None;
    for (i, r) in tiles {
        let r = r.shrink(1.5);
        if r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let (name, bytes, path, system, cache) = if i == usize::MAX {
            (
                "Files and small folders".to_string(),
                rest,
                None,
                false,
                false,
            )
        } else {
            let c = shown[i];
            let cache = cache_locs.iter().any(|l| is_within(&c.path, l));
            (
                c.name.clone(),
                c.bytes,
                Some(c.path.clone()),
                c.system,
                cache,
            )
        };
        let base = if path.is_none() {
            RAISED
        } else if system {
            RAISED_HI
        } else if cache {
            BUILD
        } else {
            TILE_COLORS[i % TILE_COLORS.len()]
        };
        let resp = ui.interact(r, ui.id().with(("tile", i)), Sense::click());
        let hovered = resp.hovered() && path.is_some();
        let fill = if path.is_none() || system {
            base
        } else {
            alpha(base, if hovered { 120 } else { 70 })
        };
        let p = ui.painter();
        p.rect_filled(r, Rounding::same(6.0), fill);
        if hovered {
            p.rect_stroke(r, Rounding::same(6.0), Stroke::new(1.0_f32, TEXT_2));
        }
        if r.width() > 70.0 && r.height() > 34.0 {
            let t = ellipsize(ui, &name, semibold(13.0), r.width() - 16.0);
            let p = ui.painter();
            p.text(
                r.left_top() + vec2(8.0, 7.0),
                Align2::LEFT_TOP,
                t,
                semibold(13.0),
                TEXT,
            );
            p.text(
                r.left_top() + vec2(8.0, 25.0),
                Align2::LEFT_TOP,
                human_bytes(bytes),
                regular(12.0),
                TEXT_2,
            );
        }
        let resp = resp.on_hover_text(format!("{name}\n{}", human_bytes(bytes)));
        if resp.clicked() {
            clicked = path;
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_area() {
        let r = Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(400.0, 200.0));
        let items = [(0, 50.0), (1, 30.0), (2, 15.0), (3, 5.0)];
        let mut out = Vec::new();
        split_tiles(&items, r, &mut out);
        assert_eq!(out.len(), 4);
        let area: f32 = out.iter().map(|(_, r)| r.area()).sum();
        assert!((area - r.area()).abs() < 1.0);
        let big = out.iter().find(|(i, _)| *i == 0).unwrap().1.area();
        assert!((big / r.area() - 0.5).abs() < 0.01);
    }

    #[test]
    fn demo_state_preselects_only_rebuildable_caches() {
        let d = DevState::demo();
        assert!(!d.caches.is_empty());
        for (c, _) in d.selected_cache_items() {
            assert_eq!(c.spec.safety, CacheSafety::Rebuilds, "{}", c.id());
        }
        assert!(d.selected_cache_bytes() > 0);
        let space = d.space.as_ref().unwrap();
        assert!(space.root.hotspots(5).iter().all(|n| !n.system));
    }

    #[test]
    fn forgetting_deleted_items_updates_totals() {
        let mut d = DevState::demo();
        let first = d.caches[0].items[0].clone();
        let before: u64 = d.caches.iter().map(|c| c.bytes).sum();
        d.forget(std::slice::from_ref(&first.path));
        assert!(d
            .caches
            .iter()
            .all(|c| c.items.iter().all(|i| i.path != first.path)));
        let after: u64 = d.caches.iter().map(|c| c.bytes).sum();
        assert_eq!(after, before - first.bytes);
        assert!(!d.cache_sel.contains(&first.path));
    }
}
