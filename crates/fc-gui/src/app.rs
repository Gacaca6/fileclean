//! The FileClean desktop app.

use crate::theme::*;
use crate::thumbs::Thumbnails;
use crate::widgets::*;
use crate::{demo, theme};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, Layout, Margin, Rect, RichText, Rounding, Sense, Stroke,
    Ui, Vec2,
};
use fc_core::journal::undo_moves;
use fc_core::util::{human_age, human_ago, human_bytes, human_old};
use fc_core::{
    decide, execute, find_sprawl, projects::ARCHIVE_DIR, scan, sys, Candidate, Decision,
    DeleteMode, ExecutionPlan, InstalledApps, Journal, JournalEntry, Kind, Outcome, PlannedAction,
    Project, ScanEvent, ScanOptions, ScanReport, ScanStats, Settings, SprawlGroup,
    UserConfirmation,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[path = "space_ui.rs"]
pub mod space_ui;

/// Seconds the "delete permanently" button must be held.
pub const HOLD_SECS: f64 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Kind(Kind),
    Projects,
    Activity,
    Settings,
    /// Where a drive's space went.
    Space,
    /// Developer caches.
    Caches,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub c: Candidate,
    pub d: Decision,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    ConfirmDelete(DeleteMode),
    ConfirmArchive(usize),
    ConfirmCaches,
}

/// List filter on the category screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Recommended,
    Review,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Scanning {
        files: u64,
        found: usize,
        current: String,
    },
    Executing {
        total: usize,
    },
    Ready,
}

enum Msg {
    Progress {
        files: u64,
        found: usize,
        current: PathBuf,
    },
    ScanDone(Box<ScanReport>),
    ExecDone {
        outcome: Outcome,
        entries: Vec<JournalEntry>,
        journal: Option<PathBuf>,
        archive: bool,
    },
}

pub struct FileCleanApp {
    pub settings: Settings,
    pub view: View,
    pub items: Vec<Item>,
    pub projects: Vec<Project>,
    pub sprawl: Vec<SprawlGroup>,
    pub stats: Option<ScanStats>,
    pub phase: Phase,
    pub modal: Option<Modal>,
    pub search: String,
    pub filter: Filter,
    /// Screenshot shown in the detail panel.
    pub active_shot: Option<PathBuf>,
    pub activity: Vec<JournalEntry>,
    pub last_journal: Option<PathBuf>,
    pub toast: Option<(String, f64)>,
    pub demo: bool,
    /// For screenshots/tests: pretend the hold button is this far along.
    pub hold_preview: Option<f32>,
    hold_start: Option<f64>,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    thumbs: Thumbnails,
    styled: bool,
    demo_thumbs_loaded: bool,
    last_access_reliable: Option<bool>,
    exclude_text: String,
    pub dev: space_ui::DevState,
}

impl Default for FileCleanApp {
    fn default() -> Self {
        Self::new()
    }
}

impl FileCleanApp {
    pub fn new() -> Self {
        let settings = Settings::load();
        Self::with_settings(settings, false)
    }

    fn with_settings(settings: Settings, demo: bool) -> Self {
        let exclude_text = settings.policy.exclude.join("\n");
        Self {
            settings,
            view: View::Overview,
            items: Vec::new(),
            projects: Vec::new(),
            sprawl: Vec::new(),
            stats: None,
            phase: Phase::Idle,
            modal: None,
            search: String::new(),
            filter: Filter::All,
            active_shot: None,
            activity: Vec::new(),
            last_journal: None,
            toast: None,
            demo,
            hold_preview: None,
            hold_start: None,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            thumbs: Thumbnails::new(),
            styled: false,
            demo_thumbs_loaded: false,
            last_access_reliable: if demo {
                Some(true)
            } else {
                sys::last_access_tracking()
            },
            exclude_text,
            dev: space_ui::DevState::default(),
        }
    }

    /// Sample data only; never reads or changes the disk.
    pub fn new_demo() -> Self {
        let settings = Settings {
            roots: vec![
                PathBuf::from(r"C:\Users\you\Downloads"),
                PathBuf::from(r"C:\Users\you\Desktop"),
                PathBuf::from(r"C:\Users\you\Pictures\Screenshots"),
                PathBuf::from(r"C:\Users\you\dev"),
            ],
            ..Settings::default()
        };
        let mut app = Self::with_settings(settings, true);
        let report = ScanReport {
            candidates: demo::candidates(),
            projects: demo::projects(),
            issues: vec![],
            stats: demo::stats(),
        };
        app.load_report(report);
        app.dev = space_ui::DevState::demo();
        app
    }

    // ---------- state ----------

    fn load_report(&mut self, r: ScanReport) {
        let now = SystemTime::now();
        let reliable = self.last_access_reliable.unwrap_or(false);
        let policy = &self.settings.policy;
        let mut items: Vec<Item> = r
            .candidates
            .into_iter()
            .map(|c| {
                let d = decide(&c, policy, now, reliable);
                Item {
                    selected: d.is_recommended(),
                    c,
                    d,
                }
            })
            .filter(|i| i.d.is_visible())
            .collect();
        items.sort_by_key(|i| std::cmp::Reverse(i.c.size));
        self.items = items;
        self.sprawl = find_sprawl(&r.projects);
        self.projects = r.projects;
        self.stats = Some(r.stats);
        self.phase = Phase::Ready;
    }

    fn redecide(&mut self) {
        let now = SystemTime::now();
        let reliable = self.last_access_reliable.unwrap_or(false);
        for i in &mut self.items {
            i.d = decide(&i.c, &self.settings.policy, now, reliable);
            i.selected = i.d.is_recommended();
        }
        self.items.retain(|i| i.d.is_visible());
    }

    pub fn selected_count(&self) -> usize {
        self.items.iter().filter(|i| i.selected).count()
    }

    pub fn selected_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| i.selected)
            .map(|i| i.c.size)
            .sum()
    }

    fn kind_stats(&self, k: Kind) -> (usize, u64, usize, u64) {
        let mut n = 0;
        let mut bytes = 0;
        let mut rec = 0;
        let mut rec_bytes = 0;
        for i in self.items.iter().filter(|i| i.c.kind == k) {
            n += 1;
            bytes += i.c.size;
            if i.d.is_recommended() {
                rec += 1;
                rec_bytes += i.c.size;
            }
        }
        (n, bytes, rec, rec_bytes)
    }

    pub fn select_recommended(&mut self, kind: Option<Kind>) {
        for i in &mut self.items {
            if kind.is_none_or_eq(i.c.kind) {
                i.selected = i.d.is_recommended();
            }
        }
    }

    pub fn select_none(&mut self, kind: Option<Kind>) {
        for i in &mut self.items {
            if kind.is_none_or_eq(i.c.kind) {
                i.selected = false;
            }
        }
    }

    fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), ctx.input(|i| i.time)));
    }

    // ---------- background work ----------

    pub fn start_scan(&mut self, ctx: &egui::Context) {
        if self.demo {
            *self = Self::new_demo();
            self.styled = true;
            self.toast(ctx, "Demo mode: showing sample data");
            return;
        }
        if self.settings.roots.is_empty() {
            self.view = View::Settings;
            self.toast(ctx, "Add a folder to scan first");
            return;
        }
        let mut opts = ScanOptions::new(self.settings.roots.clone());
        if !self.settings.scan_build_artifacts {
            opts.kinds.retain(|k| *k != Kind::BuildArtifact);
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        self.phase = Phase::Scanning {
            files: 0,
            found: 0,
            current: String::new(),
        };
        self.items.clear();
        self.view = View::Overview;
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let apps = InstalledApps::load_system();
            let mut found = 0usize;
            let report = scan(&opts, &apps, &cancel, |ev| match ev {
                ScanEvent::Found(_) => found += 1,
                ScanEvent::Progress { files, current, .. } => {
                    let _ = tx.send(Msg::Progress {
                        files,
                        found,
                        current,
                    });
                    repaint.request_repaint();
                }
            });
            let _ = tx.send(Msg::ScanDone(Box::new(report)));
            repaint.request_repaint();
        });
    }

    fn run_plan(&mut self, ctx: &egui::Context, plan: ExecutionPlan, archive: bool) {
        if self.demo {
            let now = fc_core::util::unix_now();
            let entries: Vec<JournalEntry> = plan
                .items()
                .iter()
                .map(|a| JournalEntry {
                    ts_unix: now,
                    op: match &a.action {
                        fc_core::ActionKind::Delete(DeleteMode::RecycleBin) => "recycle",
                        fc_core::ActionKind::Delete(DeleteMode::Permanent) => "delete",
                        fc_core::ActionKind::MoveInto(_) => "move",
                    }
                    .into(),
                    path: a.path.clone(),
                    to: match &a.action {
                        fc_core::ActionKind::MoveInto(d) => a.path.file_name().map(|n| d.join(n)),
                        _ => None,
                    },
                    bytes: a.expected_size,
                    ok: true,
                    error: None,
                })
                .collect();
            let outcome = Outcome {
                done: plan.items().iter().map(|a| a.path.clone()).collect(),
                bytes: plan.total_bytes(),
                ..Outcome::default()
            };
            self.apply_outcome(ctx, outcome, entries, None, archive);
            return;
        }
        let total = plan.len();
        // The user has just pressed/held the confirm control in the modal.
        let confirmed = plan.confirm(UserConfirmation::from_user_input());
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.phase = Phase::Executing { total };
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let journal = Journal::create_in(&Journal::default_dir())
                .or_else(|_| Journal::create_in(&std::env::temp_dir().join("fileclean-journal")));
            let msg = match journal {
                Ok(mut j) => {
                    let outcome = execute(confirmed, &mut j, |_, _, _| {});
                    Msg::ExecDone {
                        outcome,
                        entries: j.entries().to_vec(),
                        journal: Some(j.path().to_path_buf()),
                        archive,
                    }
                }
                Err(e) => Msg::ExecDone {
                    outcome: Outcome {
                        failed: vec![(PathBuf::new(), format!("could not open the journal: {e}"))],
                        ..Outcome::default()
                    },
                    entries: vec![],
                    journal: None,
                    archive,
                },
            };
            let _ = tx.send(msg);
            repaint.request_repaint();
        });
    }

    fn apply_outcome(
        &mut self,
        ctx: &egui::Context,
        outcome: Outcome,
        entries: Vec<JournalEntry>,
        journal: Option<PathBuf>,
        archive: bool,
    ) {
        self.dev.forget(&outcome.done);
        let done: std::collections::HashSet<&PathBuf> = outcome.done.iter().collect();
        self.items.retain(|i| !done.contains(&i.c.path));
        if archive {
            self.projects.retain(|p| !done.contains(&p.path));
            self.sprawl = find_sprawl(&self.projects);
        }
        let mut msg = if archive {
            format!("Archived {} project copies", outcome.done.len())
        } else {
            format!(
                "Freed {} · {} items",
                human_bytes(outcome.bytes),
                outcome.done.len()
            )
        };
        if !outcome.skipped.is_empty() {
            msg.push_str(&format!(
                " · {} skipped (changed since scan)",
                outcome.skipped.len()
            ));
        }
        if !outcome.failed.is_empty() {
            msg.push_str(&format!(" · {} failed", outcome.failed.len()));
        }
        self.activity.extend(entries);
        if journal.is_some() {
            self.last_journal = journal;
        }
        self.phase = Phase::Ready;
        self.toast(ctx, msg);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let mut scan_done = None;
        let mut exec_done = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Progress {
                    files,
                    found,
                    current,
                } => {
                    if let Phase::Scanning {
                        files: f,
                        found: n,
                        current: c,
                    } = &mut self.phase
                    {
                        *f = files;
                        *n = found;
                        *c = current.display().to_string();
                    }
                }
                Msg::ScanDone(r) => scan_done = Some(r),
                Msg::ExecDone {
                    outcome,
                    entries,
                    journal,
                    archive,
                } => exec_done = Some((outcome, entries, journal, archive)),
            }
        }
        if let Some(r) = scan_done {
            self.rx = None;
            self.load_report(*r);
        }
        if let Some((o, e, j, a)) = exec_done {
            self.rx = None;
            self.apply_outcome(ctx, o, e, j, a);
        }
        if self.rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    // ---------- frame ----------

    pub fn ui(&mut self, ctx: &egui::Context) {
        if !self.styled {
            // Fonts registered with set_fonts only exist from the next frame on,
            // so this frame draws nothing and asks for another one.
            theme::apply(ctx);
            self.styled = true;
            ctx.request_repaint();
            return;
        }
        if self.demo && !self.demo_thumbs_loaded {
            let shots: Vec<PathBuf> = self
                .items
                .iter()
                .filter(|i| i.c.kind == Kind::Screenshot)
                .map(|i| i.c.path.clone())
                .collect();
            for (n, p) in shots.into_iter().enumerate() {
                self.thumbs.insert(ctx, p, demo::fake_screenshot(n));
            }
            self.demo_thumbs_loaded = true;
        }
        self.poll(ctx);
        self.dev_poll(ctx);
        self.thumbs.poll(ctx);

        self.sidebar(ctx);
        self.action_bar(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin {
                left: 32.0,
                right: 32.0,
                top: 22.0,
                bottom: 20.0,
            }))
            .show(ctx, |ui| {
                self.header(ui);
                ui.add_space(18.0);
                match self.view {
                    View::Overview => self.overview(ui),
                    View::Kind(k) => self.kind_view(ui, k),
                    View::Projects => self.projects_view(ui),
                    View::Activity => self.activity_view(ui),
                    View::Settings => self.settings_view(ui),
                    View::Space => self.space_view(ui),
                    View::Caches => self.caches_view(ui),
                }
            });
        self.modal_ui(ctx);
        self.toast_ui(ctx);
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("nav")
            .exact_width(232.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(14.0, 20.0)),
            )
            .show(ctx, |ui| {
                let clip = ui.clip_rect();
                ui.painter().vline(
                    clip.right() - 0.5,
                    clip.y_range(),
                    Stroke::new(1.0_f32, RAISED),
                );
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    logo(ui, 32.0);
                    ui.add_space(2.0);
                    ui.label(RichText::new("FileClean").font(bold(18.0)).color(TEXT));
                });
                ui.add_space(22.0);
                section_label(ui, "CLEAN UP");
                self.nav_item(ui, Icon::Grid, "Overview", None, View::Overview);
                for k in Kind::ALL {
                    let (n, ..) = self.kind_stats(k);
                    let badge = self.stats.is_some().then_some(n);
                    self.nav_item(ui, kind_icon(k), k.label(), badge, View::Kind(k));
                }
                ui.add_space(16.0);
                section_label(ui, "WHOLE PC");
                self.nav_item(ui, Icon::Search, "Space", None, View::Space);
                let cc = (!self.dev.caches.is_empty()).then_some(self.dev.caches.len());
                self.nav_item(ui, Icon::Archive, "Dev caches", cc, View::Caches);
                ui.add_space(16.0);
                section_label(ui, "ORGANIZE");
                let pc = (!self.projects.is_empty()).then_some(self.projects.len());
                self.nav_item(ui, Icon::Folder, "Projects", pc, View::Projects);
                let ac = (!self.activity.is_empty()).then_some(self.activity.len());
                self.nav_item(ui, Icon::Clock, "Activity", ac, View::Activity);
                self.nav_item(ui, Icon::Sliders, "Settings", None, View::Settings);

                egui::TopBottomPanel::bottom("nav-foot")
                    .show_separator_line(false)
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        let (title, body) = match self.settings.delete_mode {
                            DeleteMode::RecycleBin => (
                                "Recycle Bin mode",
                                "Cleaned files go to the Recycle Bin. Links and system folders are always skipped.",
                            ),
                            DeleteMode::Permanent => (
                                "Permanent mode",
                                "Cleaning frees space at once. Links and system folders are always skipped.",
                            ),
                        };
                        egui::Frame::none()
                            .fill(SURFACE)
                            .stroke(Stroke::new(1.0_f32, BORDER))
                            .rounding(12.0_f32)
                            .inner_margin(14.0_f32)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    icon(ui, 16.0, Icon::Shield, TEXT_2);
                                    ui.label(RichText::new(title).font(semibold(13.0)).color(TEXT));
                                });
                                ui.add_space(2.0);
                                ui.label(RichText::new(body).font(regular(12.0)).color(MUTED));
                            });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("v{} · MIT", env!("CARGO_PKG_VERSION")))
                                    .font(mono(11.0))
                                    .color(MUTED),
                            );
                            if self.demo {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    pill(ui, "Sample data", TEXT_2, RAISED);
                                });
                            }
                        });
                    });
            });
    }

    fn nav_item(&mut self, ui: &mut Ui, ic: Icon, label: &str, badge: Option<usize>, target: View) {
        let selected = self.view == target;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        let hovered = resp.hovered();
        // No fill behind the active item: weight and brightness carry the state.
        let fg = if selected {
            Color32::WHITE
        } else if hovered {
            TEXT
        } else {
            TEXT_2
        };
        let p = ui.painter();
        paint_icon(
            p,
            Rect::from_center_size(rect.left_center() + vec2(21.0, 0.0), Vec2::splat(18.0)),
            ic,
            fg,
        );
        p.text(
            rect.left_center() + vec2(42.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            if selected {
                semibold(14.0)
            } else {
                regular(14.0)
            },
            fg,
        );
        if let Some(n) = badge {
            p.text(
                rect.right_center() - vec2(12.0, 0.0),
                Align2::RIGHT_CENTER,
                fmt_int(n as u64),
                mono(12.0),
                MUTED,
            );
        }
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.view = target;
            self.search.clear();
            self.filter = Filter::All;
        }
    }

    // ---------- header & action bar ----------

    fn header(&mut self, ui: &mut Ui) {
        let (title, subtitle) = match self.view {
            View::Overview => ("Overview", "What FileClean found in your folders"),
            View::Kind(Kind::Installer) => (
                "Installers",
                "Setup files left in your folders. Most are for apps you already installed.",
            ),
            View::Kind(Kind::Screenshot) => (
                "Screenshots",
                "Diagnostic captures with no camera data. Review them before they go.",
            ),
            View::Kind(Kind::BuildArtifact) => (
                "Build artifacts",
                "node_modules, target, .venv and friends. The next install or build recreates them.",
            ),
            View::Projects => (
                "Projects",
                "Your code folders, and older copies of the same project",
            ),
            View::Activity => ("Activity", "Everything FileClean did, from its journal"),
            View::Settings => ("Settings", "Where to look and how careful to be"),
            View::Space => (
                "Space",
                "Every folder on a drive, biggest first. Measuring changes nothing.",
            ),
            View::Caches => (
                "Dev caches",
                "Package caches, AI models, test browsers and editor junk your tools can rebuild",
            ),
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(heading(26.0)).color(TEXT));
                ui.add_space(4.0);
                if self.view == View::Overview && !self.settings.roots.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for r in &self.settings.roots {
                            path_chip(ui, &short_path(r));
                        }
                    });
                } else {
                    ui.label(RichText::new(subtitle).font(regular(13.5)).color(MUTED));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if matches!(self.view, View::Space | View::Caches) {
                    self.dev_header_actions(ui);
                    return;
                }
                match self.phase {
                    Phase::Scanning { .. } => {
                        if secondary_button(ui, "Stop scan").clicked() {
                            self.cancel.store(true, Ordering::Relaxed);
                        }
                    }
                    Phase::Executing { .. } => {
                        primary_button(ui, "Working…", false);
                    }
                    _ => {
                        let clicked = if self.stats.is_none() {
                            primary_button(ui, "Scan now", true).clicked()
                        } else {
                            secondary_button_icon(ui, "Rescan", Some(Icon::Refresh)).clicked()
                        };
                        if clicked {
                            let ctx = ui.ctx().clone();
                            self.start_scan(&ctx);
                        }
                        if let Some(s) = &self.stats {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "Scanned {} files in {:.1} s",
                                    fmt_int(s.files),
                                    s.elapsed_ms as f64 / 1000.0
                                ))
                                .font(regular(12.0))
                                .color(MUTED),
                            );
                        }
                    }
                }
            });
        });
    }

    fn action_bar(&mut self, ctx: &egui::Context) {
        let show = matches!(self.view, View::Overview | View::Kind(_))
            && self.selected_count() > 0
            && matches!(self.phase, Phase::Ready);
        if !show {
            return;
        }
        let n = self.selected_count();
        let bytes = self.selected_bytes();
        let breakdown: Vec<String> = Kind::ALL
            .iter()
            .filter_map(|k| {
                let c = self
                    .items
                    .iter()
                    .filter(|i| i.selected && i.c.kind == *k)
                    .count();
                (c > 0).then(|| plural(c, *k))
            })
            .collect();
        egui::TopBottomPanel::bottom("actions")
            .exact_height(66.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(32.0, 0.0)),
            )
            .show(ctx, |ui| {
                let clip = ui.clip_rect();
                ui.painter().hline(
                    clip.x_range(),
                    clip.top() + 0.5,
                    Stroke::new(1.0_f32, RAISED),
                );
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(format!("{n} selected"))
                            .font(semibold(14.0))
                            .color(TEXT),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(human_bytes(bytes))
                            .font(heading(14.0))
                            .color(TEXT_2),
                    );
                    ui.add_space(4.0);
                    let (r, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::ZERO, BORDER);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(breakdown.join(" · "))
                            .font(regular(12.0))
                            .color(MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, "Move to Recycle Bin", true).clicked() {
                            self.modal = Some(Modal::ConfirmDelete(DeleteMode::RecycleBin));
                        }
                        if text_button(ui, "Delete permanently…", DANGER).clicked() {
                            self.modal = Some(Modal::ConfirmDelete(DeleteMode::Permanent));
                        }
                    });
                });
            });
    }

    // ---------- overview ----------

    fn overview(&mut self, ui: &mut Ui) {
        match self.phase.clone() {
            Phase::Scanning {
                files,
                found,
                current,
            } => {
                scanning_card(ui, files, found, &current);
                return;
            }
            Phase::Executing { total } => {
                card().inner_margin(28.0_f32).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("Cleaning {total} items…"))
                            .font(heading(20.0))
                            .color(TEXT),
                    );
                    ui.add_space(14.0);
                    let w = ui.available_width();
                    progress_bar(ui, w, None);
                });
                return;
            }
            Phase::Idle if self.stats.is_none() => {
                self.empty_state(ui);
                return;
            }
            _ => {}
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                self.hero(ui);
                ui.add_space(16.0);
                self.category_cards(ui);
                ui.add_space(16.0);
                self.overview_lower(ui);
            });
    }

    fn selected_bytes_of(&self, k: Kind) -> u64 {
        self.items
            .iter()
            .filter(|i| i.selected && i.c.kind == k)
            .map(|i| i.c.size)
            .sum()
    }

    fn hero(&mut self, ui: &mut Ui) {
        let total: u64 = self.items.iter().map(|i| i.c.size).sum();
        let sel = self.selected_bytes();
        let sel_n = self.selected_count();
        let mut review = false;
        card().inner_margin(28.0_f32).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("READY TO RECLAIM")
                            .font(semibold(11.0))
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                    // Figure, unit and caption painted on one shared baseline.
                    let (num, unit) = split_bytes(sel);
                    let meta = format!(
                        "{sel_n} of {} items selected · {} found",
                        self.items.len(),
                        human_bytes(total)
                    );
                    let p = ui.painter();
                    let gn = p.layout_no_wrap(num, bold(64.0), TEXT);
                    let gu = p.layout_no_wrap(unit, bold(32.0), TEXT_2);
                    let gm = p.layout_no_wrap(meta, regular(14.0), MUTED);
                    let w = gn.size().x + 6.0 + gu.size().x + 16.0 + gm.size().x;
                    let (rect, _) = ui.allocate_exact_size(vec2(w, gn.size().y), Sense::hover());
                    // Descent is about a fifth of a row's height for Sora and Inter.
                    let baseline = rect.bottom() - gn.size().y * 0.21;
                    let top_for = |g: &egui::Galley| baseline + g.size().y * 0.21 - g.size().y;
                    let p = ui.painter();
                    let x_unit = rect.left() + gn.size().x + 6.0;
                    let x_meta = x_unit + gu.size().x + 16.0;
                    let (tu, tm) = (top_for(&gu), top_for(&gm));
                    p.galley(rect.left_top(), gn, TEXT);
                    p.galley(egui::pos2(x_unit, tu), gu, TEXT_2);
                    p.galley(egui::pos2(x_meta, tm), gm, MUTED);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button_icon(ui, "Review & clean", Some(Icon::ArrowRight), sel_n > 0)
                        .clicked()
                    {
                        review = true;
                    }
                    ui.add_space(6.0);
                    ui.allocate_ui_with_layout(
                        vec2(190.0, 40.0),
                        Layout::top_down(Align::Max),
                        |ui| {
                            ui.label(
                                RichText::new(
                                    "Nothing is removed until you confirm on the next screen.",
                                )
                                .font(regular(12.0))
                                .color(MUTED),
                            );
                        },
                    );
                });
            });
            ui.add_space(24.0);

            // Selected space by category, then what is left for review.
            let mut segs: Vec<(String, u64, Option<Color32>)> = Kind::ALL
                .iter()
                .map(|k| {
                    (
                        k.label().to_string(),
                        self.selected_bytes_of(*k),
                        Some(kind_color(*k)),
                    )
                })
                .filter(|s| s.1 > 0)
                .collect();
            segs.sort_by_key(|s| std::cmp::Reverse(s.1));
            let rest = total.saturating_sub(sel);
            if rest > 0 {
                segs.push(("Left for review".to_string(), rest, None));
            }
            let w = ui.available_width();
            let (bar, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
            let gap = 3.0;
            let usable = w - gap * (segs.len().max(1) as f32 - 1.0);
            let mut x = bar.left();
            for (i, (_, b, c)) in segs.iter().enumerate() {
                let sw = (usable * (*b as f32 / total.max(1) as f32)).max(4.0);
                let r = Rect::from_min_size(egui::pos2(x, bar.top()), vec2(sw, bar.height()));
                let rounding = Rounding {
                    nw: if i == 0 { 4.0 } else { 2.0 },
                    sw: if i == 0 { 4.0 } else { 2.0 },
                    ne: if i + 1 == segs.len() { 4.0 } else { 2.0 },
                    se: if i + 1 == segs.len() { 4.0 } else { 2.0 },
                };
                match c {
                    Some(c) => {
                        ui.painter().rect_filled(r, rounding, *c);
                    }
                    None => hatch(ui, r, rounding),
                }
                x += sw + gap;
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                for (label, b, c) in &segs {
                    swatch(ui, c.unwrap_or(BORDER_HI));
                    ui.label(RichText::new(label).font(regular(13.0)).color(TEXT_2));
                    ui.label(
                        RichText::new(human_bytes(*b))
                            .font(heading(13.0))
                            .color(TEXT),
                    );
                    ui.add_space(14.0);
                }
            });
        });
        if review {
            self.view = if self.kind_stats(Kind::Installer).2 > 0 {
                View::Kind(Kind::Installer)
            } else if self.kind_stats(Kind::Screenshot).2 > 0 {
                View::Kind(Kind::Screenshot)
            } else {
                View::Kind(Kind::BuildArtifact)
            };
        }
    }

    fn category_cards(&mut self, ui: &mut Ui) {
        let stats: Vec<(Kind, (usize, u64, usize, u64))> = Kind::ALL
            .iter()
            .map(|k| (*k, self.kind_stats(*k)))
            .collect();
        let mut goto = None;
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.columns(3, |cols| {
            for (col, (k, (n, bytes, rec, rec_bytes))) in cols.iter_mut().zip(stats) {
                let resp = card().show(col, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icon_tile(ui, 36.0, kind_icon(k), kind_color(k));
                        ui.add_space(2.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(k.label()).font(semibold(14.0)).color(TEXT));
                            ui.label(
                                RichText::new(format!("{rec} of {n} recommended"))
                                    .font(regular(12.0))
                                    .color(MUTED),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            icon(ui, 16.0, Icon::ChevronRight, FAINT);
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(human_bytes(bytes))
                                .font(heading(28.0))
                                .color(TEXT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Max), |ui| {
                            ui.label(
                                RichText::new(format!("{} safe", human_bytes(rec_bytes)))
                                    .font(regular(12.0))
                                    .color(TEXT_2),
                            );
                        });
                    });
                    ui.add_space(10.0);
                    let frac = if bytes == 0 {
                        0.0
                    } else {
                        rec_bytes as f32 / bytes as f32
                    };
                    ratio_bar(ui, frac, kind_color(k));
                });
                let r = resp.response.interact(Sense::click());
                if r.hovered() {
                    col.painter().rect_stroke(
                        r.rect,
                        Rounding::same(R_CARD),
                        Stroke::new(1.0_f32, BORDER_HI),
                    );
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    goto = Some(View::Kind(k));
                }
            }
        });
        ui.spacing_mut().item_spacing.x = 10.0;
        if let Some(v) = goto {
            self.view = v;
        }
    }

    fn overview_lower(&mut self, ui: &mut Ui) {
        let gap = 16.0;
        let w = ui.available_width();
        let left_w = ((w - gap) * 1.35 / 2.35).floor();
        let right_w = w - gap - left_w;
        // Both cards share one height that fits under the category cards at
        // the default window size, as on the design board.
        // In the scroll area the inner height is the viewport's, so this is
        // the space left above the action bar.
        let avail = ui.available_height();
        let card_h = if avail.is_finite() {
            (avail - 2.0).clamp(216.0, 420.0)
        } else {
            216.0
        };
        // Card margins (26) + header row (32 + 8 + 2), then 43px rows.
        let rows = (((card_h - 68.0) / 43.0).floor() as usize).clamp(3, 6);
        let mut goto = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            // Largest items
            ui.allocate_ui_with_layout(
                vec2(left_w, card_h + 8.0),
                Layout::top_down(Align::Min),
                |ui| {
                    card()
                        .inner_margin(Margin {
                            left: 20.0,
                            right: 20.0,
                            top: 18.0,
                            bottom: 8.0,
                        })
                        .show(ui, |ui| {
                            ui.set_width(left_w - 40.0);
                            ui.set_min_height(card_h - 26.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Largest items")
                                        .font(heading(16.0))
                                        .color(TEXT),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Top {} of {}",
                                            rows.min(self.items.len()),
                                            self.items.len()
                                        ))
                                        .font(regular(12.0))
                                        .color(MUTED),
                                    );
                                });
                            });
                            ui.add_space(2.0);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let now = SystemTime::now();
                            for it in self.items.iter().take(rows) {
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 43.0),
                                    Sense::click(),
                                );
                                let p = ui.painter();
                                p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                                p.rect_filled(
                                    Rect::from_center_size(
                                        rect.left_center() + vec2(8.0, 0.0),
                                        vec2(8.0, 8.0),
                                    ),
                                    Rounding::same(2.0),
                                    kind_color(it.c.kind),
                                );
                                let text_w = rect.width() - 24.0 - 190.0;
                                let name =
                                    ellipsize(ui, &it.c.display_title(), semibold(13.0), text_w);
                                p.text(
                                    rect.left_center() + vec2(24.0, -8.0),
                                    Align2::LEFT_CENTER,
                                    name,
                                    semibold(13.0),
                                    if resp.hovered() { Color32::WHITE } else { TEXT },
                                );
                                let path =
                                    ellipsize(ui, &short_path(&it.c.path), mono(11.0), text_w);
                                p.text(
                                    rect.left_center() + vec2(24.0, 10.0),
                                    Align2::LEFT_CENTER,
                                    path,
                                    mono(11.0),
                                    MUTED,
                                );
                                p.text(
                                    rect.right_center() - vec2(4.0, 0.0),
                                    Align2::RIGHT_CENTER,
                                    human_bytes(it.c.size),
                                    heading(13.5),
                                    TEXT,
                                );
                                p.text(
                                    rect.right_center() - vec2(88.0, 0.0),
                                    Align2::RIGHT_CENTER,
                                    human_old(it.c.age_days(now)),
                                    regular(12.0),
                                    MUTED,
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    goto = Some(View::Kind(it.c.kind));
                                }
                            }
                        });
                },
            );
            // Project copies
            ui.allocate_ui_with_layout(
                vec2(right_w, card_h + 8.0),
                Layout::top_down(Align::Min),
                |ui| {
                    card().show(ui, |ui| {
                        ui.set_width(right_w - 40.0);
                        ui.set_min_height(card_h - 40.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Project copies")
                                    .font(heading(16.0))
                                    .color(TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let link = ui.add(
                                    egui::Label::new(
                                        RichText::new("Open Projects")
                                            .font(regular(12.0))
                                            .color(TEXT_2),
                                    )
                                    .sense(Sense::click()),
                                );
                                if link
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    goto = Some(View::Projects);
                                }
                            });
                        });
                        let older: usize = self.sprawl.iter().map(|g| g.older.len()).sum();
                        let build: u64 = self.projects.iter().map(|p| p.artifact_bytes).sum();
                        ui.label(
                            RichText::new(if self.sprawl.is_empty() {
                                format!(
                                    "{} projects, no duplicate copies. {} sits in build folders.",
                                    self.projects.len(),
                                    human_bytes(build)
                                )
                            } else {
                                format!(
                                    "{} projects have older copies next to them.",
                                    self.sprawl.len()
                                )
                            })
                            .font(regular(13.0))
                            .color(MUTED),
                        );
                        for g in self.sprawl.iter().take(if rows >= 4 { 3 } else { 2 }) {
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 32.0),
                                Sense::hover(),
                            );
                            let p = ui.painter();
                            p.rect_filled(rect, Rounding::same(R_CTRL), RAISED);
                            p.text(
                                rect.left_center() + vec2(12.0, 0.0),
                                Align2::LEFT_CENTER,
                                &g.base,
                                mono(12.0),
                                TEXT,
                            );
                            let others: Vec<&str> =
                                g.older.iter().map(|o| o.name.as_str()).collect();
                            let rest = ellipsize(
                                ui,
                                &format!("+ {}", others.join(", ")),
                                regular(12.0),
                                rect.width() * 0.55,
                            );
                            p.text(
                                rect.right_center() - vec2(12.0, 0.0),
                                Align2::RIGHT_CENTER,
                                rest,
                                regular(12.0),
                                MUTED,
                            );
                        }
                        let label = if older > 0 {
                            format!(
                                "Archive {older} older {}",
                                if older == 1 { "copy" } else { "copies" }
                            )
                        } else {
                            "Open Projects".to_string()
                        };
                        if secondary_button(ui, &label).clicked() {
                            goto = Some(View::Projects);
                        }
                    });
                },
            );
        });
        if let Some(v) = goto {
            self.view = v;
        }
    }

    fn empty_state(&mut self, ui: &mut Ui) {
        ui.add_space(56.0);
        ui.vertical_centered(|ui| {
            logo(ui, 72.0);
            ui.add_space(22.0);
            ui.label(RichText::new("Let's tidy up").font(heading(32.0)).color(TEXT));
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "FileClean looks for leftover installers, old screenshots and build folders in:",
                )
                .font(regular(14.0))
                .color(MUTED),
            );
            ui.add_space(12.0);
            for r in &self.settings.roots {
                ui.label(RichText::new(short_path(r)).font(mono(12.5)).color(TEXT_2));
            }
            if self.settings.roots.is_empty() {
                ui.label(
                    RichText::new("No folders yet. Add some in Settings.")
                        .font(regular(14.0))
                        .color(WARN),
                );
            }
            ui.add_space(22.0);
            if primary_button(ui, "Scan now", true).clicked() {
                let ctx = ui.ctx().clone();
                self.start_scan(&ctx);
            }
        });
    }

    // ---------- lists ----------

    fn kind_view(&mut self, ui: &mut Ui, kind: Kind) {
        let all: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.c.kind == kind)
            .map(|(n, _)| n)
            .collect();
        let n_rec = all
            .iter()
            .filter(|&&n| self.items[n].d.is_recommended())
            .count();
        ui.horizontal(|ui| {
            egui::Frame::none()
                .fill(BG)
                .stroke(Stroke::new(1.0_f32, BORDER_HI))
                .rounding(R_CTRL)
                .inner_margin(Margin::symmetric(12.0, 9.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        icon(ui, 16.0, Icon::Search, MUTED);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Filter by name or folder")
                                .font(regular(13.5))
                                .frame(false)
                                .desired_width(230.0),
                        );
                    });
                });
            ui.add_space(4.0);
            let options = vec![
                ("All".to_string(), all.len()),
                ("Recommended".to_string(), n_rec),
                ("Review".to_string(), all.len() - n_rec),
            ];
            let current = match self.filter {
                Filter::All => 0,
                Filter::Recommended => 1,
                Filter::Review => 2,
            };
            if let Some(i) = segmented(ui, &options, current) {
                self.filter = [Filter::All, Filter::Recommended, Filter::Review][i];
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let any = all.iter().any(|&n| self.items[n].selected);
                if any {
                    if secondary_button(ui, "Clear selection").clicked() {
                        self.select_none(Some(kind));
                    }
                } else if secondary_button(ui, "Select recommended").clicked() {
                    self.select_recommended(Some(kind));
                }
            });
        });
        ui.add_space(16.0);

        let q = self.search.to_lowercase();
        let idx: Vec<usize> = all
            .into_iter()
            .filter(|&n| {
                let i = &self.items[n];
                match self.filter {
                    Filter::All => true,
                    Filter::Recommended => i.d.is_recommended(),
                    Filter::Review => !i.d.is_recommended(),
                }
            })
            .filter(|&n| {
                q.is_empty()
                    || self.items[n]
                        .c
                        .path
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&q)
            })
            .collect();

        if idx.is_empty() {
            card().inner_margin(28.0_f32).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    icon_tile(ui, 44.0, kind_icon(kind), kind_color(kind));
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Nothing here")
                            .font(heading(18.0))
                            .color(TEXT),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(if self.stats.is_none() {
                            "Run a scan to see results."
                        } else {
                            "No matching items. This folder looks tidy."
                        })
                        .font(regular(13.5))
                        .color(MUTED),
                    );
                    ui.add_space(24.0);
                });
            });
            return;
        }

        if kind == Kind::Screenshot {
            self.screenshot_view(ui, &idx);
            return;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                card()
                    .inner_margin(Margin::symmetric(20.0, 4.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (n, &i) in idx.iter().enumerate() {
                            self.row(ui, i, n == 0);
                        }
                    });
                ui.add_space(16.0);
            });
    }

    fn row(&mut self, ui: &mut Ui, i: usize, first: bool) {
        let now = SystemTime::now();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
        let hovered = resp.hovered();
        let item = &self.items[i];
        let selected = item.selected;
        let p = ui.painter();
        if hovered {
            p.rect_filled(
                rect.expand2(vec2(10.0, -3.0)),
                Rounding::same(R_CTRL),
                RAISED,
            );
        } else if !first {
            p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
        }
        let check = Rect::from_center_size(rect.left_center() + vec2(9.0, 0.0), vec2(18.0, 18.0));
        paint_check(ui, check, selected, hovered);
        let tile = Rect::from_center_size(rect.left_center() + vec2(49.0, 0.0), vec2(34.0, 34.0));
        let p = ui.painter();
        p.rect_filled(
            tile,
            Rounding::same(9.0),
            if hovered { BORDER } else { RAISED },
        );
        paint_icon(
            p,
            Rect::from_center_size(tile.center(), vec2(18.0, 18.0)),
            kind_icon(item.c.kind),
            kind_color(item.c.kind),
        );

        let x = rect.left() + 80.0;
        let right_block = 250.0;
        let text_w = (rect.width() - 80.0 - right_block).max(120.0);
        let name = ellipsize(ui, &item.c.display_title(), semibold(14.0), text_w);
        let reason = item
            .c
            .reasons
            .first()
            .cloned()
            .unwrap_or_else(|| item.d.why().to_string());
        let reason = ellipsize(ui, &reason, regular(12.0), text_w);
        let path = ellipsize(ui, &short_path(&item.c.path), mono(11.0), text_w);
        let p = ui.painter();
        let cy = rect.center().y;
        p.text(
            egui::pos2(x, cy - 18.0),
            Align2::LEFT_CENTER,
            name,
            semibold(14.0),
            TEXT,
        );
        p.text(
            egui::pos2(x, cy + 1.0),
            Align2::LEFT_CENTER,
            reason,
            regular(12.0),
            TEXT_2,
        );
        p.text(
            egui::pos2(x, cy + 19.0),
            Align2::LEFT_CENTER,
            path,
            mono(11.0),
            MUTED,
        );

        p.text(
            egui::pos2(rect.right() - 4.0, cy - 9.0),
            Align2::RIGHT_CENTER,
            human_bytes(item.c.size),
            heading(15.0),
            TEXT,
        );
        p.text(
            egui::pos2(rect.right() - 4.0, cy + 12.0),
            Align2::RIGHT_CENTER,
            human_old(item.c.age_days(now)),
            regular(12.0),
            MUTED,
        );
        let (txt, fg) = if item.d.is_recommended() {
            ("Recommended", TEXT_2)
        } else {
            ("Review", WARN)
        };
        paint_pill(
            p,
            egui::pos2(rect.right() - 110.0, cy),
            Align2::RIGHT_CENTER,
            txt,
            fg,
            if hovered { BORDER } else { RAISED },
        );

        let tip = format!("{}\n\n{}", item.c.path.display(), item.d.why());
        let path = item.c.path.clone();
        let resp = resp.on_hover_text(tip);
        resp.context_menu(|ui| {
            if ui.button("Show in Explorer").clicked() {
                sys::reveal_in_explorer(&path);
                ui.close_menu();
            }
        });
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.items[i].selected = !self.items[i].selected;
        }
    }

    fn screenshot_view(&mut self, ui: &mut Ui, idx: &[usize]) {
        let active = self
            .active_shot
            .as_ref()
            .and_then(|p| idx.iter().copied().find(|&n| &self.items[n].c.path == p))
            .unwrap_or(idx[0]);
        let avail = ui.available_size();
        let panel_w = 320.0;
        let gap = 16.0;
        let grid_w = (avail.x - panel_w - gap).max(300.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(grid_w, avail.y), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("shots")
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        let g = 12.0;
                        let cols = if grid_w > 900.0 { 4 } else { 3 };
                        let w = ((grid_w - g * (cols as f32 - 1.0)) / cols as f32).floor();
                        for chunk in idx.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = g;
                                for &i in chunk {
                                    self.shot_tile(ui, i, w, i == active);
                                }
                            });
                            ui.add_space(g - 8.0);
                        }
                        ui.add_space(12.0);
                    });
            });
            ui.allocate_ui_with_layout(
                vec2(panel_w, avail.y),
                Layout::top_down(Align::Min),
                |ui| {
                    self.shot_details(ui, active, avail.y);
                },
            );
        });
    }

    fn paint_thumb(
        &mut self,
        ui: &Ui,
        path: &std::path::Path,
        img: Rect,
        rounding: f32,
        cloud_only: bool,
    ) {
        if let Some(tex) = self.thumbs.get(path) {
            let [tw, th] = tex.size();
            let (tw, th) = (tw as f32, th as f32);
            let target = img.width() / img.height();
            let src = tw / th;
            let uv = if src > target {
                let f = target / src;
                Rect::from_min_max(
                    egui::pos2((1.0 - f) / 2.0, 0.0),
                    egui::pos2((1.0 + f) / 2.0, 1.0),
                )
            } else {
                let f = src / target;
                Rect::from_min_max(
                    egui::pos2(0.0, (1.0 - f) / 2.0),
                    egui::pos2(1.0, (1.0 + f) / 2.0),
                )
            };
            egui::Image::new((tex.id(), img.size()))
                .uv(uv)
                .rounding(rounding)
                .paint_at(ui, img);
        } else {
            ui.painter()
                .rect_filled(img, Rounding::same(rounding), RAISED);
            paint_icon(
                ui.painter(),
                Rect::from_center_size(img.center(), vec2(28.0, 28.0)),
                Icon::Image,
                FAINT,
            );
            if !cloud_only {
                self.thumbs.request(path);
            }
        }
    }

    fn shot_tile(&mut self, ui: &mut Ui, i: usize, w: f32, active: bool) {
        let now = SystemTime::now();
        let img_h = ((w - 16.0) * 0.625).round();
        let h = 8.0 + img_h + 34.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let item = &self.items[i];
        let selected = item.selected;
        let path = item.c.path.clone();
        let cloud = item.c.cloud_only;
        let p = ui.painter();
        p.rect_filled(
            rect,
            Rounding::same(12.0),
            if resp.hovered() { RAISED } else { SURFACE },
        );
        let ring = if active {
            Stroke::new(2.0_f32, TEXT)
        } else if selected {
            Stroke::new(1.0_f32, BORDER_HI)
        } else {
            Stroke::new(1.0_f32, BORDER)
        };
        p.rect_stroke(rect.shrink(ring.width / 2.0), Rounding::same(12.0), ring);
        let img = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(w - 16.0, img_h));
        self.paint_thumb(ui, &path, img, 7.0, cloud);

        let check = Rect::from_min_size(
            egui::pos2(img.right() - 30.0, img.top() + 8.0),
            vec2(22.0, 22.0),
        );
        let check_resp = ui.interact(check, ui.id().with(("shot-check", i)), Sense::click());
        paint_check(ui, check, selected, check_resp.hovered());

        let item = &self.items[i];
        let p = ui.painter();
        if !item.d.is_recommended() {
            paint_pill(
                p,
                egui::pos2(img.left() + 8.0, img.bottom() - 16.0),
                Align2::LEFT_CENTER,
                "Review",
                WARN,
                alpha(BG, 225),
            );
        }
        let age = human_age(item.c.age_days(now));
        let age_w = p.layout_no_wrap(age.clone(), regular(12.0), MUTED).size().x;
        let short = item.c.file_name().replace("Screenshot ", "");
        let name = ellipsize(ui, &short, semibold(12.0), w - 28.0 - age_w - 8.0);
        let ty = img.bottom() + 17.0;
        p.text(
            egui::pos2(rect.left() + 10.0, ty),
            Align2::LEFT_CENTER,
            name,
            semibold(12.0),
            TEXT,
        );
        p.text(
            egui::pos2(rect.right() - 10.0, ty),
            Align2::RIGHT_CENTER,
            age,
            regular(12.0),
            MUTED,
        );

        if check_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.items[i].selected = !self.items[i].selected;
        } else {
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.context_menu(|ui| {
                if ui.button("Open").clicked() {
                    sys::open_file(&path);
                    ui.close_menu();
                }
                if ui.button("Show in Explorer").clicked() {
                    sys::reveal_in_explorer(&path);
                    ui.close_menu();
                }
            });
            if resp.clicked() {
                self.active_shot = Some(path);
            }
            if resp.double_clicked() {
                self.items[i].selected = !self.items[i].selected;
            }
        }
    }

    fn shot_details(&mut self, ui: &mut Ui, i: usize, height: f32) {
        let now = SystemTime::now();
        let path = self.items[i].c.path.clone();
        let cloud = self.items[i].c.cloud_only;
        egui::Frame::none()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(R_CARD)
            .inner_margin(16.0_f32)
            .show(ui, |ui| {
                ui.set_width(288.0);
                ui.set_min_height(height - 34.0);
                let (img, _) = ui.allocate_exact_size(vec2(288.0, 180.0), Sense::hover());
                self.paint_thumb(ui, &path, img, 10.0, cloud);
                ui.add_space(12.0);
                let item = &self.items[i];
                ui.add(
                    egui::Label::new(
                        RichText::new(item.c.file_name())
                            .font(semibold(14.0))
                            .color(TEXT),
                    )
                    .wrap(),
                );
                if let Some(dir) = item.c.path.parent() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(short_path(dir)).font(mono(11.0)).color(MUTED),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(10.0);
                egui::Grid::new("shot-meta")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        let mut row = |k: &str, v: String| {
                            ui.label(RichText::new(k).font(regular(13.0)).color(MUTED));
                            ui.label(RichText::new(v).font(regular(13.0)).color(TEXT));
                            ui.end_row();
                        };
                        row("Size", human_bytes(item.c.size));
                        if let Some((w, h)) = item.c.dimensions {
                            row("Resolution", format!("{w} × {h}"));
                        }
                        row("Modified", human_ago(item.c.age_days(now)));
                        row(
                            "Last opened",
                            match item.c.accessed {
                                Some(t) => {
                                    let d = now
                                        .duration_since(t)
                                        .map(|d| d.as_secs_f64() / 86_400.0)
                                        .unwrap_or(0.0);
                                    human_ago(d)
                                }
                                None => "Not recorded".to_string(),
                            },
                        );
                    });
                ui.add_space(12.0);
                egui::Frame::none()
                    .fill(BG)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .rounding(R_CTRL)
                    .inner_margin(12.0_f32)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("WHY IT IS LISTED")
                                .font(semibold(11.0))
                                .color(MUTED),
                        );
                        ui.add_space(4.0);
                        let mut lines: Vec<String> =
                            item.c.reasons.iter().take(3).cloned().collect();
                        lines.push(item.d.why().to_string());
                        for l in lines {
                            ui.horizontal_top(|ui| {
                                icon(ui, 14.0, Icon::Check, MUTED);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(l).font(regular(12.5)).color(TEXT_2),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    });
                ui.add_space(14.0);
                let selected = item.selected;
                ui.horizontal(|ui| {
                    if secondary_button(ui, "Open file").clicked() {
                        sys::open_file(&path);
                    }
                    let toggled = if selected {
                        secondary_button(ui, "Keep it").clicked()
                    } else {
                        primary_button(ui, "Select", true).clicked()
                    };
                    if toggled {
                        self.items[i].selected = !selected;
                    }
                });
            });
    }

    // ---------- projects ----------

    fn projects_view(&mut self, ui: &mut Ui) {
        if self.projects.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("No projects found yet")
                        .font(heading(18.0))
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(
                        "Add your code folder (for example C:\\dev) in Settings, then rescan.",
                    )
                    .color(MUTED),
                );
            });
            return;
        }
        let now = SystemTime::now();
        let mut archive_group = None;
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if !self.sprawl.is_empty() {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        icon_tile(ui, 36.0, Icon::Archive, TEXT_2);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Copies of the same project").font(heading(16.0)).color(TEXT));
                            ui.label(
                                RichText::new(format!(
                                    "Keep the newest and move the rest into an {ARCHIVE_DIR} folder. Moves can be undone from Activity."
                                ))
                                .font(regular(12.5))
                                .color(MUTED),
                            );
                        });
                    });
                    ui.add_space(12.0);
                    for (gi, g) in self.sprawl.iter().enumerate() {
                        egui::Frame::none()
                            .fill(RAISED)
                            .rounding(R_CTRL)
                            .inner_margin(Margin::symmetric(14.0, 8.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&g.base).font(mono(13.0)).color(TEXT));
                                    ui.add_space(6.0);
                                    pill(ui, &format!("keep {}", g.keep.name), TEXT_2, BORDER);
                                    for o in &g.older {
                                        pill(ui, &format!("archive {}", o.name), WARN, BG);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let label = format!("Archive {}", g.older.len());
                                        if secondary_button(ui, &label).clicked() {
                                            archive_group = Some(gi);
                                        }
                                    });
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(16.0);
            }
            card()
                .inner_margin(Margin {
                    left: 20.0,
                    right: 20.0,
                    top: 14.0,
                    bottom: 6.0,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let w = ui.available_width();
                    // Column starts as fractions of the card width; the last
                    // two columns are right-aligned to their end.
                    let col = [0.0, 0.42 * w, 0.58 * w, 0.86 * w, w - 4.0];
                    let (head, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                    let p = ui.painter();
                    let y = head.center().y;
                    for (x, h, align) in [
                        (col[0], "PROJECT", Align2::LEFT_CENTER),
                        (col[1], "STACK", Align2::LEFT_CENTER),
                        (col[2], "LAST ACTIVE", Align2::LEFT_CENTER),
                        (col[3], "BUILD FILES", Align2::RIGHT_CENTER),
                        (col[4], "GIT", Align2::RIGHT_CENTER),
                    ] {
                        p.text(
                            egui::pos2(head.left() + x, y),
                            align,
                            h,
                            semibold(11.0),
                            MUTED,
                        );
                    }
                    for pr in &self.projects {
                        let idle = now
                            .duration_since(pr.last_activity)
                            .map(|d| d.as_secs_f64() / 86_400.0)
                            .unwrap_or(0.0);
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
                        let p = ui.painter();
                        p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                        let x0 = rect.left();
                        let cy = rect.center().y;
                        let name_w = col[1] - 24.0;
                        p.text(
                            egui::pos2(x0, cy - 8.0),
                            Align2::LEFT_CENTER,
                            ellipsize(ui, &pr.name, semibold(14.0), name_w),
                            semibold(14.0),
                            if resp.hovered() { Color32::WHITE } else { TEXT },
                        );
                        p.text(
                            egui::pos2(x0, cy + 10.0),
                            Align2::LEFT_CENTER,
                            ellipsize(ui, &short_path(&pr.path), mono(11.0), name_w),
                            mono(11.0),
                            MUTED,
                        );
                        let mut sx = x0 + col[1];
                        for st in &pr.stacks {
                            let pw = paint_pill(
                                p,
                                egui::pos2(sx, cy),
                                Align2::LEFT_CENTER,
                                st,
                                TEXT_2,
                                RAISED,
                            );
                            sx += pw + 6.0;
                        }
                        p.text(
                            egui::pos2(x0 + col[2], cy),
                            Align2::LEFT_CENTER,
                            human_ago(idle),
                            regular(13.0),
                            if idle < 14.0 { TEXT } else { MUTED },
                        );
                        p.text(
                            egui::pos2(x0 + col[3], cy),
                            Align2::RIGHT_CENTER,
                            human_bytes(pr.artifact_bytes),
                            heading(13.5),
                            if pr.artifact_bytes == 0 { FAINT } else { TEXT },
                        );
                        let git = Rect::from_center_size(
                            egui::pos2(x0 + col[4] - 8.0, cy),
                            vec2(16.0, 16.0),
                        );
                        if pr.has_git {
                            paint_icon(p, git, Icon::Check, TEXT_2);
                        } else {
                            p.text(git.center(), Align2::CENTER_CENTER, "–", regular(13.0), FAINT);
                        }
                    }
                });
        });
        if let Some(g) = archive_group {
            self.modal = Some(Modal::ConfirmArchive(g));
        }
    }

    // ---------- activity ----------

    fn activity_view(&mut self, ui: &mut Ui) {
        let has_moves = self.activity.iter().any(|e| e.op == "move" && e.ok);
        if has_moves
            && secondary_button_icon(ui, "Undo archive moves", Some(Icon::Refresh)).clicked()
        {
            let ctx = ui.ctx().clone();
            self.undo(&ctx);
        }
        ui.add_space(12.0);
        if self.activity.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Nothing yet").font(heading(18.0)).color(TEXT));
                ui.label(
                    RichText::new(format!(
                        "Every action is written to a journal in {}",
                        Journal::default_dir().display()
                    ))
                    .color(MUTED),
                );
            });
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                card()
                    .inner_margin(Margin::symmetric(20.0, 6.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (n, e) in self.activity.iter().rev().enumerate() {
                            let (label, color) = match (e.op.as_str(), e.ok) {
                                (_, false) => ("Failed", DANGER),
                                ("recycle", _) => ("Recycled", TEXT_2),
                                ("delete", _) => ("Deleted", DANGER),
                                ("move", _) => ("Archived", TEXT_2),
                                ("undo-move", _) => ("Restored", TEXT_2),
                                _ => ("Skipped", WARN),
                            };
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 44.0),
                                Sense::hover(),
                            );
                            let p = ui.painter();
                            if n > 0 {
                                p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                            }
                            let pw = paint_pill(
                                p,
                                rect.left_center(),
                                Align2::LEFT_CENTER,
                                label,
                                color,
                                RAISED,
                            );
                            let mut text = short_path(&e.path);
                            if let Some(err) = &e.error {
                                text = format!("{text}  ({err})");
                            }
                            let text = ellipsize(ui, &text, mono(12.0), rect.width() - pw - 120.0);
                            let p = ui.painter();
                            p.text(
                                rect.left_center() + vec2(pw + 12.0, 0.0),
                                Align2::LEFT_CENTER,
                                text,
                                mono(12.0),
                                if e.ok { TEXT } else { DANGER },
                            );
                            p.text(
                                rect.right_center(),
                                Align2::RIGHT_CENTER,
                                human_bytes(e.bytes),
                                heading(13.0),
                                TEXT_2,
                            );
                        }
                    });
            });
    }

    fn undo(&mut self, ctx: &egui::Context) {
        let moves: Vec<JournalEntry> = self
            .activity
            .iter()
            .filter(|e| e.op == "move")
            .cloned()
            .collect();
        if self.demo {
            for e in &moves {
                self.activity.push(JournalEntry {
                    op: "undo-move".into(),
                    ..e.clone()
                });
            }
            self.toast(ctx, format!("Restored {} folders", moves.len()));
            return;
        }
        match Journal::create_in(&Journal::default_dir()) {
            Ok(mut j) => {
                let (restored, errors) = undo_moves(&moves, &mut j);
                self.activity.extend(j.entries().iter().cloned());
                let mut msg = format!("Restored {restored} folders");
                if !errors.is_empty() {
                    msg.push_str(&format!(" · {} could not be restored", errors.len()));
                }
                self.toast(ctx, msg);
            }
            Err(e) => self.toast(ctx, format!("Could not open the journal: {e}")),
        }
    }

    // ---------- settings ----------

    fn settings_view(&mut self, ui: &mut Ui) {
        let mut changed_policy = false;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Folders to scan")
                            .font(heading(16.0))
                            .color(TEXT),
                    );
                    ui.add_space(8.0);
                    let mut remove = None;
                    for (n, r) in self.settings.roots.iter().enumerate() {
                        ui.horizontal(|ui| {
                            icon(ui, 16.0, Icon::Folder, MUTED);
                            ui.label(
                                RichText::new(r.display().to_string())
                                    .font(mono(12.5))
                                    .color(TEXT),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if text_button(ui, "Remove", TEXT_2).clicked() {
                                    remove = Some(n);
                                }
                            });
                        });
                    }
                    if let Some(n) = remove {
                        self.settings.roots.remove(n);
                    }
                    ui.add_space(6.0);
                    if secondary_button_icon(ui, "Add folder…", Some(Icon::Folder)).clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            if !self.settings.roots.contains(&dir) {
                                self.settings.roots.push(dir);
                            }
                        }
                    }
                    ui.add_space(8.0);
                    check_row(
                        ui,
                        &mut self.settings.scan_build_artifacts,
                        "Look for build folders (node_modules, target, .venv …)",
                    );
                });
                ui.add_space(16.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("How careful to be")
                            .font(heading(16.0))
                            .color(TEXT),
                    );
                    ui.add_space(8.0);
                    let p = &mut self.settings.policy;
                    egui::Grid::new("policy")
                        .num_columns(2)
                        .spacing([24.0, 12.0])
                        .show(ui, |ui| {
                            let mut days = |ui: &mut Ui, label: &str, v: &mut u32| {
                                ui.label(RichText::new(label).color(TEXT_2));
                                changed_policy |= ui
                                    .add(egui::DragValue::new(v).range(0..=3650).suffix(" days"))
                                    .changed();
                                ui.end_row();
                            };
                            days(ui, "Screenshots older than", &mut p.screenshot_min_age_days);
                            days(
                                ui,
                                "Installers downloaded more than",
                                &mut p.installer_min_age_days,
                            );
                            days(
                                ui,
                                "Uninstalled setup files untouched for",
                                &mut p.installer_unused_age_days,
                            );
                            days(
                                ui,
                                "Projects idle for (build folders)",
                                &mut p.artifact_min_idle_days,
                            );
                            days(
                                ui,
                                "Never pre-select files opened in the last",
                                &mut p.recent_open_days,
                            );
                            ui.label(RichText::new("Screenshot confidence").color(TEXT_2));
                            changed_policy |= ui
                                .scope(|ui| {
                                    // Smaller knob than egui's default.
                                    ui.spacing_mut().interact_size.y = 18.0;
                                    ui.spacing_mut().slider_width = 160.0;
                                    ui.add(egui::Slider::new(
                                        &mut p.screenshot_min_confidence,
                                        0.3..=1.0,
                                    ))
                                    .changed()
                                })
                                .inner;
                            ui.end_row();
                        });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Never touch paths containing (one per line)").color(TEXT_2),
                    );
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut self.exclude_text)
                                .font(mono(12.5))
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                        self.settings.policy.exclude = self
                            .exclude_text
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect();
                        changed_policy = true;
                    }
                });
                ui.add_space(16.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Default delete action")
                            .font(heading(16.0))
                            .color(TEXT),
                    );
                    ui.add_space(6.0);
                    ui.radio_value(
                        &mut self.settings.delete_mode,
                        DeleteMode::RecycleBin,
                        "Move to the Recycle Bin (recoverable)",
                    );
                    ui.radio_value(
                        &mut self.settings.delete_mode,
                        DeleteMode::Permanent,
                        "Delete permanently (frees space immediately; not secure erasure)",
                    );
                });
                ui.add_space(16.0);
                if primary_button(ui, "Save settings", true).clicked() {
                    let ctx = ui.ctx().clone();
                    match self.settings.save() {
                        Ok(()) if self.demo => self.toast(&ctx, "Saved (demo mode)"),
                        Ok(()) => self.toast(&ctx, "Settings saved"),
                        Err(e) => self.toast(&ctx, format!("Could not save: {e}")),
                    }
                }
            });
        if changed_policy {
            self.redecide();
        }
    }

    // ---------- overlays ----------

    fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.clone() else {
            return;
        };
        let mut close = false;
        let mut confirmed = false;
        let mut switch_to = None;
        let resp = egui::Modal::new(egui::Id::new("fc-modal"))
            .backdrop_color(alpha(Color32::from_rgb(8, 9, 12), 184))
            .frame(
                egui::Frame::none()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_HI))
                    .rounding(R_PANEL)
                    .inner_margin(28.0_f32)
                    .shadow(egui::epaint::Shadow {
                        offset: vec2(0.0, 24.0),
                        blur: 64.0,
                        spread: 0.0,
                        color: alpha(Color32::BLACK, 128),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(544.0);
                match &modal {
                    Modal::ConfirmDelete(mode) => {
                        let n = self.selected_count();
                        let bytes = self.selected_bytes();
                        let permanent = *mode == DeleteMode::Permanent;
                        ui.horizontal_top(|ui| {
                            icon_tile(ui, 40.0, Icon::Trash, if permanent { DANGER } else { TEXT_2 });
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(if permanent {
                                        format!("Delete {n} items permanently?")
                                    } else {
                                        format!("Move {n} items to the Recycle Bin?")
                                    })
                                    .font(heading(22.0))
                                    .color(TEXT),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(if permanent {
                                        format!("Frees {} right away. This can't be undone.", human_bytes(bytes))
                                    } else {
                                        format!(
                                            "Frees {}. You can restore them from the Recycle Bin.",
                                            human_bytes(bytes)
                                        )
                                    })
                                    .font(regular(14.0))
                                    .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(18.0);
                        let kinds: Vec<(Kind, usize, u64)> = Kind::ALL
                            .iter()
                            .map(|k| {
                                let it = self.items.iter().filter(|i| i.selected && i.c.kind == *k);
                                (*k, it.clone().count(), it.map(|i| i.c.size).sum())
                            })
                            .filter(|t| t.1 > 0)
                            .collect();
                        if !kinds.is_empty() {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.columns(kinds.len(), |cols| {
                                for (col, (k, c, b)) in cols.iter_mut().zip(&kinds) {
                                    egui::Frame::none()
                                        .fill(RAISED)
                                        .rounding(12.0_f32)
                                        .inner_margin(12.0_f32)
                                        .show(col, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                swatch(ui, kind_color(*k));
                                                ui.label(
                                                    RichText::new(plural(*c, *k))
                                                        .font(regular(12.0))
                                                        .color(TEXT_2),
                                                );
                                            });
                                            ui.label(
                                                RichText::new(human_bytes(*b))
                                                    .font(heading(18.0))
                                                    .color(TEXT),
                                            );
                                        });
                                }
                            });
                            ui.spacing_mut().item_spacing.x = 10.0;
                        }
                        ui.add_space(10.0);
                        let mut biggest: Vec<&Item> = self.items.iter().filter(|i| i.selected).collect();
                        biggest.sort_by_key(|i| std::cmp::Reverse(i.c.size));
                        let shown = 6;
                        for it in biggest.iter().take(shown) {
                            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                            let p = ui.painter();
                            p.hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                            p.rect_filled(
                                Rect::from_center_size(rect.left_center() + vec2(4.0, 0.0), vec2(8.0, 8.0)),
                                Rounding::same(2.0),
                                kind_color(it.c.kind),
                            );
                            let path = ellipsize(ui, &short_path(&it.c.path), mono(12.0), rect.width() - 110.0);
                            let p = ui.painter();
                            p.text(rect.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, path, mono(12.0), TEXT);
                            p.text(
                                rect.right_center(),
                                Align2::RIGHT_CENTER,
                                human_bytes(it.c.size),
                                heading(13.0),
                                TEXT,
                            );
                        }
                        if biggest.len() > shown {
                            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                            ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                            ui.painter().text(
                                rect.left_center(),
                                Align2::LEFT_CENTER,
                                format!("and {} more, all written to the journal", biggest.len() - shown),
                                regular(12.0),
                                MUTED,
                            );
                        }
                        ui.add_space(14.0);
                        let text = if permanent {
                            "Space is freed immediately and files can't be restored. This is not secure erasure. Anything changed since the scan is skipped."
                        } else {
                            "Each file is checked again just before it moves: anything changed since the scan, links, and anything inside .git are skipped."
                        };
                        egui::Frame::none()
                            .fill(RAISED)
                            .stroke(Stroke::new(1.0_f32, if permanent { DANGER_LINE } else { BORDER }))
                            .rounding(12.0_f32)
                            .inner_margin(Margin::symmetric(14.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_top(|ui| {
                                    icon(ui, 18.0, Icon::Shield, if permanent { DANGER } else { TEXT_2 });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(text)
                                                .font(regular(13.0))
                                                .color(if permanent { DANGER } else { TEXT_2 }),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        ui.add_space(20.0);
                        ui.horizontal(|ui| {
                            if permanent {
                                if text_button(ui, "Use the Recycle Bin instead", TEXT_2).clicked() {
                                    switch_to = Some(Modal::ConfirmDelete(DeleteMode::RecycleBin));
                                }
                            } else if text_button(ui, "Delete permanently instead…", DANGER).clicked() {
                                switch_to = Some(Modal::ConfirmDelete(DeleteMode::Permanent));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if permanent {
                                    let label = format!("Keep holding to delete {n}");
                                    if hold_button(ui, &mut self.hold_start, self.hold_preview, &label) {
                                        confirmed = true;
                                    }
                                } else if primary_button(
                                    ui,
                                    &format!("Move {} to Recycle Bin", human_bytes(bytes)),
                                    true,
                                )
                                .clicked()
                                {
                                    confirmed = true;
                                }
                                if secondary_button(ui, "Cancel").clicked() {
                                    close = true;
                                }
                            });
                        });
                    }
                    Modal::ConfirmCaches => self.caches_modal(ui, &mut confirmed, &mut close),
                    Modal::ConfirmArchive(g) => {
                        let Some(group) = self.sprawl.get(*g) else {
                            close = true;
                            return;
                        };
                        ui.horizontal_top(|ui| {
                            icon_tile(ui, 40.0, Icon::Archive, TEXT_2);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Archive {} copies of {}?",
                                        group.older.len(),
                                        group.base
                                    ))
                                    .font(heading(22.0))
                                    .color(TEXT),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Keeping {}, the most recently active copy",
                                        group.keep.name
                                    ))
                                    .font(regular(14.0))
                                    .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(16.0);
                        for o in &group.older {
                            let dest = o.path.parent().map(|p| p.join(ARCHIVE_DIR)).unwrap_or_default();
                            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                            ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0_f32, BORDER));
                            let t = ellipsize(
                                ui,
                                &format!("{}  →  {}", short_path(&o.path), short_path(&dest)),
                                mono(12.0),
                                rect.width(),
                            );
                            ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, t, mono(12.0), TEXT);
                        }
                        ui.add_space(20.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if primary_button(ui, "Archive (undoable)", true).clicked() {
                                    confirmed = true;
                                }
                                if secondary_button(ui, "Cancel").clicked() {
                                    close = true;
                                }
                            });
                        });
                    }
                }
            });
        if resp.should_close() && self.hold_start.is_none() {
            close = true;
        }
        if let Some(m) = switch_to {
            self.modal = Some(m);
            self.hold_start = None;
            return;
        }
        if confirmed {
            self.modal = None;
            self.hold_start = None;
            match modal {
                Modal::ConfirmDelete(mode) => {
                    let mut plan = ExecutionPlan::new(self.settings.roots.clone());
                    for i in self.items.iter().filter(|i| i.selected) {
                        plan.push(PlannedAction::delete(&i.c, mode));
                    }
                    self.run_plan(ctx, plan, false);
                }
                Modal::ConfirmArchive(g) => {
                    if let Some(group) = self.sprawl.get(g) {
                        let mut plan = ExecutionPlan::new(self.settings.roots.clone());
                        for o in &group.older {
                            if let Some(parent) = o.path.parent() {
                                plan.push(PlannedAction::move_into(
                                    o.path.clone(),
                                    true,
                                    0,
                                    parent.join(ARCHIVE_DIR),
                                ));
                            }
                        }
                        self.run_plan(ctx, plan, true);
                    }
                }
                Modal::ConfirmCaches => {
                    let plan = self.caches_plan();
                    self.run_plan(ctx, plan, false);
                }
            }
        } else if close {
            self.modal = None;
            self.hold_start = None;
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, t0)) = self.toast.clone() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now - t0 > 5.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-32.0, -86.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_HI))
                    .rounding(12.0_f32)
                    .inner_margin(Margin::symmetric(16.0, 12.0))
                    .shadow(egui::epaint::Shadow {
                        offset: vec2(0.0, 8.0),
                        blur: 24.0,
                        spread: 0.0,
                        color: alpha(Color32::BLACK, 90),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            icon(ui, 18.0, Icon::Check, TEXT_2);
                            ui.label(RichText::new(msg).font(regular(13.5)).color(TEXT));
                        });
                    });
            });
    }
}

impl eframe::App for FileCleanApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

// ---------- small helpers ----------

trait OptKind {
    fn is_none_or_eq(&self, k: Kind) -> bool;
}
impl OptKind for Option<Kind> {
    fn is_none_or_eq(&self, k: Kind) -> bool {
        match self {
            None => true,
            Some(x) => *x == k,
        }
    }
}

pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `"5.9 GB"` → `("5.9", "GB")`.
pub fn split_bytes(bytes: u64) -> (String, String) {
    let s = human_bytes(bytes);
    match s.rsplit_once(' ') {
        Some((n, u)) => (n.to_string(), u.to_string()),
        None => (s, String::new()),
    }
}

/// `C:\Users\you\Downloads\x` → `~\Downloads\x`.
pub fn short_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    let lower = s.to_lowercase();
    if let Some(rest) = lower.find(r"\users\").and_then(|i| s.get(i + 7..)) {
        if let Some(sep) = rest.find('\\') {
            return format!("~{}", &rest[sep..]);
        }
        return "~".to_string();
    }
    s
}

/// `3, Installer` → `"3 installers"`.
pub fn plural(n: usize, k: Kind) -> String {
    let word = match k {
        Kind::Installer => "installer",
        Kind::Screenshot => "screenshot",
        Kind::BuildArtifact => "build folder",
    };
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new(text).font(semibold(11.0)).color(MUTED));
    });
    ui.add_space(2.0);
}

fn ratio_bar(ui: &mut Ui, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(2.0), BORDER);
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
    if fill.width() > 0.5 {
        ui.painter().rect_filled(fill, Rounding::same(2.0), color);
    }
}

/// Diagonal hatch for "left for review" space.
fn hatch(ui: &Ui, rect: Rect, rounding: Rounding) {
    let p = ui.painter();
    p.rect_filled(rect, rounding, RAISED);
    let clipped = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        clipped.line_segment(
            [
                egui::pos2(x, rect.bottom()),
                egui::pos2(x + rect.height(), rect.top()),
            ],
            Stroke::new(2.8_f32, BORDER),
        );
        x += 8.0;
    }
}

/// A pill painted at `anchor` (aligned by `align`). Returns its width.
fn paint_pill(
    p: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    fg: Color32,
    bg: Color32,
) -> f32 {
    let g = p.layout_no_wrap(text.to_string(), semibold(11.5), fg);
    let size = g.size() + vec2(16.0, 9.0);
    let rect = align.anchor_size(anchor, size);
    p.rect_filled(rect, Rounding::same(R_CHIP), bg);
    p.galley(rect.center() - g.size() / 2.0, g, fg);
    size.x
}

fn scanning_card(ui: &mut Ui, files: u64, found: usize, current: &str) {
    card().inner_margin(28.0_f32).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icon_tile(ui, 44.0, Icon::Search, TEXT_2);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Scanning your folders…")
                        .font(heading(22.0))
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "{} files checked · {found} candidates so far",
                        fmt_int(files)
                    ))
                    .font(regular(13.5))
                    .color(MUTED),
                );
            });
        });
        ui.add_space(18.0);
        let w = ui.available_width();
        progress_bar(ui, w, None);
        ui.add_space(10.0);
        let w = ui.available_width();
        elided(ui, current, mono(11.5), MUTED, w);
    });
}

/// Hold-to-confirm button for permanent deletion.
fn hold_button(ui: &mut Ui, start: &mut Option<f64>, preview: Option<f32>, holding: &str) -> bool {
    let size = vec2(260.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let now = ui.input(|i| i.time);
    let down = resp.is_pointer_button_down_on();
    if down {
        start.get_or_insert(now);
        ui.ctx().request_repaint();
    } else {
        *start = None;
    }
    let t = preview
        .unwrap_or_else(|| start.map(|s| ((now - s) / HOLD_SECS) as f32).unwrap_or(0.0))
        .clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(R_CTRL), RAISED);
    if t > 0.0 {
        let mut fill = rect;
        fill.set_width(rect.width() * t);
        p.rect_filled(fill, Rounding::same(R_CTRL), DANGER_LINE);
    }
    p.rect_stroke(
        rect,
        Rounding::same(R_CTRL),
        Stroke::new(1.0_f32, DANGER_LINE),
    );
    let label = if t > 0.0 {
        holding
    } else {
        "Hold to delete forever"
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(13.5),
        if t > 0.0 { TEXT } else { DANGER },
    );
    if t >= 1.0 && preview.is_none() {
        *start = None;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(fmt_int(0), "0");
        assert_eq!(fmt_int(1234), "1,234");
        assert_eq!(fmt_int(48_213), "48,213");
        assert_eq!(fmt_int(1_000_000), "1,000,000");
    }

    #[test]
    fn helpers() {
        assert_eq!(split_bytes(0), ("0".to_string(), "B".to_string()));
        assert_eq!(
            short_path(std::path::Path::new(r"C:\Users\you\Downloads\a.exe")),
            r"~\Downloads\a.exe"
        );
        assert_eq!(
            short_path(std::path::Path::new(r"D:\dev\app")),
            r"D:\dev\app"
        );
        assert_eq!(plural(1, Kind::BuildArtifact), "1 build folder");
        assert_eq!(plural(3, Kind::Installer), "3 installers");
    }

    #[test]
    fn demo_preselects_only_recommended() {
        let app = FileCleanApp::new_demo();
        assert!(!app.items.is_empty());
        assert!(app.items.iter().all(|i| i.selected == i.d.is_recommended()));
        // The 1-day-old Figma installer and 3-day-old screenshot are hidden by policy.
        assert!(app
            .items
            .iter()
            .all(|i| !i.c.file_name().starts_with("Figma")));
        assert!(app.selected_count() > 0);
    }

    #[test]
    fn selection_helpers() {
        let mut app = FileCleanApp::new_demo();
        app.select_none(None);
        assert_eq!(app.selected_count(), 0);
        app.select_recommended(Some(Kind::Installer));
        assert!(app
            .items
            .iter()
            .filter(|i| i.selected)
            .all(|i| i.c.kind == Kind::Installer));
        assert!(app.selected_count() > 0);
    }
}
