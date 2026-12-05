//! The FileClean desktop app.

use crate::theme::*;
use crate::thumbs::Thumbnails;
use crate::widgets::*;
use crate::{demo, theme};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, Layout, Margin, Rect, RichText, Rounding, Sense, Shape,
    Stroke, Ui,
};
use fc_core::journal::undo_moves;
use fc_core::util::{human_age, human_bytes};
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

/// Seconds the "delete permanently" button must be held.
pub const HOLD_SECS: f64 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Kind(Kind),
    Projects,
    Activity,
    Settings,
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
    pub only_recommended: bool,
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
            only_recommended: false,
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
        self.thumbs.poll(ctx);

        self.sidebar(ctx);
        self.action_bar(ctx);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(34.0, 28.0)),
            )
            .show(ctx, |ui| {
                self.header(ui);
                ui.add_space(20.0);
                match self.view {
                    View::Overview => self.overview(ui),
                    View::Kind(k) => self.kind_view(ui, k),
                    View::Projects => self.projects_view(ui),
                    View::Activity => self.activity_view(ui),
                    View::Settings => self.settings_view(ui),
                }
            });
        self.modal_ui(ctx);
        self.toast_ui(ctx);
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("nav")
            .exact_width(252.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(SIDEBAR)
                    .inner_margin(Margin::symmetric(18.0, 24.0))
                    .stroke(Stroke::new(1.0_f32, BORDER)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    logo(ui, 40.0);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(RichText::new("FileClean").font(bold(20.0)).color(TEXT));
                        ui.label(RichText::new("Declutter for builders").font(regular(12.5)).color(MUTED));
                    });
                });
                ui.add_space(28.0);
                section_label(ui, "CLEAN UP");
                self.nav_item(ui, "🏠", "Overview", None, View::Overview, TEAL);
                for k in Kind::ALL {
                    let (n, ..) = self.kind_stats(k);
                    let badge = self.stats.is_some().then_some(n);
                    self.nav_item(ui, kind_icon(k), k.label(), badge, View::Kind(k), kind_color(k));
                }
                ui.add_space(14.0);
                section_label(ui, "ORGANIZE");
                let pc = (!self.projects.is_empty()).then_some(self.projects.len());
                self.nav_item(ui, "📁", "Projects", pc, View::Projects, TEAL);
                let ac = (!self.activity.is_empty()).then_some(self.activity.len());
                self.nav_item(ui, "🕘", "Activity", ac, View::Activity, TEAL);
                self.nav_item(ui, "⚙", "Settings", None, View::Settings, TEAL);

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.label(
                        RichText::new(format!("v{}  ·  MIT licence", env!("CARGO_PKG_VERSION")))
                            .font(regular(11.5))
                            .color(FAINT),
                    );
                    ui.add_space(10.0);
                    egui::Frame::none()
                        .fill(alpha(TEAL, 14))
                        .stroke(Stroke::new(1.0_f32, alpha(TEAL, 60)))
                        .rounding(12.0_f32)
                        .inner_margin(12.0_f32)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.label(RichText::new("🛡  Safe by design").font(semibold(13.5)).color(TEAL));
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(
                                    "Nothing is removed without your confirmation. Links, junctions and system folders are never touched.",
                                )
                                .font(regular(12.0))
                                .color(MUTED),
                            );
                            });
                        });
                    if self.demo {
                        ui.add_space(10.0);
                        pill(ui, "DEMO DATA", AMBER, alpha(AMBER, 30));
                    }
                });
            });
    }

    fn nav_item(
        &mut self,
        ui: &mut Ui,
        icon: &str,
        label: &str,
        badge: Option<usize>,
        target: View,
        accent: Color32,
    ) {
        let selected = self.view == target;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, Rounding::same(10.0), alpha(accent, 24));
            p.rect_filled(
                Rect::from_min_size(rect.left_top() + vec2(0.0, 11.0), vec2(3.0, 18.0)),
                Rounding::same(2.0),
                accent,
            );
        } else if resp.hovered() {
            p.rect_filled(rect, Rounding::same(10.0), CARD);
        }
        p.text(
            rect.left_center() + vec2(16.0, 0.0),
            Align2::LEFT_CENTER,
            icon,
            regular(16.0),
            if selected { accent } else { MUTED },
        );
        p.text(
            rect.left_center() + vec2(46.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            if selected {
                semibold(14.5)
            } else {
                regular(14.5)
            },
            if selected { TEXT } else { MUTED },
        );
        if let Some(n) = badge {
            let text = fmt_int(n as u64);
            let g = p.layout_no_wrap(text, semibold(11.5), if selected { BG } else { MUTED });
            let size = vec2(g.size().x + 14.0, 20.0);
            let r =
                Rect::from_center_size(rect.right_center() - vec2(size.x / 2.0 + 10.0, 0.0), size);
            p.rect_filled(
                r,
                Rounding::same(10.0),
                if selected { accent } else { CARD_HI },
            );
            p.galley(r.center() - g.size() / 2.0, g, MUTED);
        }
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.view = target;
            self.search.clear();
        }
    }

    // ---------- header & action bar ----------

    fn header(&mut self, ui: &mut Ui) {
        let (title, subtitle) = match self.view {
            View::Overview => (
                "Overview",
                "What FileClean found in your folders".to_string(),
            ),
            View::Kind(Kind::Installer) => (
                "Installers",
                "Setup files left in Downloads — most are for apps you already installed"
                    .to_string(),
            ),
            View::Kind(Kind::Screenshot) => (
                "Screenshots",
                "Old captures and pasted images — review them before they go".to_string(),
            ),
            View::Kind(Kind::BuildArtifact) => (
                "Build artifacts",
                "node_modules, target, .venv … recreated by the next install or build".to_string(),
            ),
            View::Projects => (
                "Projects",
                "Your code folders, and copies of the same project".to_string(),
            ),
            View::Activity => (
                "Activity",
                "Everything FileClean did, from its journal".to_string(),
            ),
            View::Settings => (
                "Settings",
                "Where to look and how careful to be".to_string(),
            ),
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(bold(30.0)).color(TEXT));
                ui.label(RichText::new(subtitle).font(regular(14.5)).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match self.phase {
                    Phase::Scanning { .. } => {
                        if ghost_button(ui, "Stop scan", ROSE).clicked() {
                            self.cancel.store(true, Ordering::Relaxed);
                        }
                    }
                    Phase::Executing { .. } => {
                        primary_button(ui, "Working…", false);
                    }
                    _ => {
                        let label = if self.stats.is_none() {
                            "Scan now"
                        } else {
                            "Rescan"
                        };
                        if primary_button(ui, label, true).clicked() {
                            let ctx = ui.ctx().clone();
                            self.start_scan(&ctx);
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
        egui::TopBottomPanel::bottom("actions")
            .exact_height(78.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(34.0, 0.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(format!("{n} selected"))
                            .font(bold(17.0))
                            .color(TEXT),
                    );
                    ui.label(RichText::new("·").color(FAINT));
                    ui.label(
                        RichText::new(human_bytes(bytes))
                            .font(bold(17.0))
                            .color(TEAL),
                    );
                    ui.add_space(12.0);
                    for k in Kind::ALL {
                        let c = self
                            .items
                            .iter()
                            .filter(|i| i.selected && i.c.kind == k)
                            .count();
                        if c > 0 {
                            pill(
                                ui,
                                &format!("{} {c}", kind_icon(k)),
                                kind_color(k),
                                alpha(kind_color(k), 28),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, "Delete permanently…", ROSE).clicked() {
                            self.modal = Some(Modal::ConfirmDelete(DeleteMode::Permanent));
                        }
                        if primary_button(ui, "Move to Recycle Bin", true).clicked() {
                            self.modal = Some(Modal::ConfirmDelete(DeleteMode::RecycleBin));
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
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("Cleaning {total} items…"))
                            .font(bold(20.0))
                            .color(TEXT),
                    );
                    ui.add_space(10.0);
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
                ui.add_space(18.0);
                let mut goto = None;
                let stats: Vec<(Kind, (usize, u64, usize, u64))> = Kind::ALL
                    .iter()
                    .map(|k| (*k, self.kind_stats(*k)))
                    .collect();
                ui.columns(3, |cols| {
                    for (col, (k, (n, bytes, rec, rec_bytes))) in cols.iter_mut().zip(stats) {
                        let resp = card().show(col, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                icon_tile(ui, 40.0, kind_icon(k), kind_color(k));
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(k.label()).font(semibold(15.5)).color(TEXT),
                                    );
                                    ui.label(
                                        RichText::new(format!("{n} found · {rec} recommended"))
                                            .font(regular(12.5))
                                            .color(MUTED),
                                    );
                                });
                            });
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(human_bytes(bytes))
                                    .font(bold(30.0))
                                    .color(TEXT),
                            );
                            ui.add_space(8.0);
                            let frac = if bytes == 0 {
                                0.0
                            } else {
                                rec_bytes as f32 / bytes as f32
                            };
                            ratio_bar(ui, frac, kind_color(k));
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} safe to remove  →",
                                    human_bytes(rec_bytes)
                                ))
                                .font(regular(12.5))
                                .color(kind_color(k)),
                            );
                        });
                        let r = resp.response.interact(Sense::click());
                        if r.hovered() {
                            col.painter().rect_stroke(
                                r.rect,
                                Rounding::same(R_CARD),
                                Stroke::new(1.5_f32, alpha(kind_color(k), 160)),
                            );
                        }
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            goto = Some(View::Kind(k));
                        }
                    }
                });
                if let Some(v) = goto {
                    self.view = v;
                }
                ui.add_space(18.0);
                let mut goto_projects = false;
                ui.columns(2, |cols| {
                    let build_bytes: u64 = self.projects.iter().map(|p| p.artifact_bytes).sum();
                    let dup: usize = self.sprawl.iter().map(|g| g.older.len()).sum();
                    let resp = card().show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icon_tile(ui, 40.0, "📁", TEAL);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Projects").font(semibold(15.5)).color(TEXT),
                                );
                                ui.label(
                                    RichText::new("Keep your dev folder tidy")
                                        .font(regular(12.5))
                                        .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            stat(ui, &fmt_int(self.projects.len() as u64), "projects");
                            ui.add_space(26.0);
                            stat(ui, &dup.to_string(), "duplicate copies");
                            ui.add_space(26.0);
                            stat(ui, &human_bytes(build_bytes), "in build folders");
                        });
                    });
                    if resp.response.interact(Sense::click()).clicked() {
                        goto_projects = true;
                    }
                    card().show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icon_tile(ui, 40.0, "🛡", GREEN);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Last scan").font(semibold(15.5)).color(TEXT),
                                );
                                ui.label(
                                    RichText::new(match self.last_access_reliable {
                                        Some(true) => "Recently opened files are protected",
                                        _ => "Windows doesn't record file opens here — age is used",
                                    })
                                    .font(regular(12.5))
                                    .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        if let Some(s) = &self.stats {
                            ui.horizontal(|ui| {
                                stat(ui, &fmt_int(s.files), "files checked");
                                ui.add_space(26.0);
                                stat(
                                    ui,
                                    &format!("{:.1}s", s.elapsed_ms as f64 / 1000.0),
                                    "scan time",
                                );
                                ui.add_space(26.0);
                                stat(
                                    ui,
                                    &fmt_int(s.links_skipped + s.protected_skipped),
                                    "links & system dirs skipped",
                                );
                            });
                        }
                    });
                });
                if goto_projects {
                    self.view = View::Projects;
                }
            });
    }

    fn hero(&mut self, ui: &mut Ui) {
        let bg = ui.painter().add(Shape::Noop);
        let total: u64 = self.items.iter().map(|i| i.c.size).sum();
        let rec: u64 = self
            .items
            .iter()
            .filter(|i| i.d.is_recommended())
            .map(|i| i.c.size)
            .sum();
        let rec_n = self.items.iter().filter(|i| i.d.is_recommended()).count();
        let mut review = false;
        let inner = egui::Frame::none()
            .inner_margin(Margin::symmetric(34.0, 30.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let left_w = (ui.available_width() - 480.0).max(300.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ui.label(
                            RichText::new("READY TO RECLAIM")
                                .font(semibold(12.5))
                                .color(alpha(TEAL, 230)),
                        );
                        ui.add_space(2.0);
                        ui.label(RichText::new(human_bytes(rec)).font(bold(64.0)).color(TEXT));
                        ui.label(
                            RichText::new(format!(
                                "{rec_n} of {} items pre-selected  ·  {} found in total",
                                self.items.len(),
                                human_bytes(total)
                            ))
                            .font(regular(15.0))
                            .color(MUTED),
                        );
                        ui.add_space(22.0);
                        ui.horizontal(|ui| {
                            if primary_button(ui, "Review & clean  →", rec_n > 0).clicked() {
                                review = true;
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Nothing is removed until you confirm.")
                                    .font(regular(13.0))
                                    .color(FAINT),
                            );
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.0);
                        // Legend (fixed width so it does not swallow the row)
                        ui.allocate_ui_with_layout(
                            vec2(200.0, 190.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add_space(52.0);
                                for k in Kind::ALL {
                                    let (_, b, ..) = self.kind_stats(k);
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui
                                            .allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                        ui.painter().circle_filled(r.center(), 5.0, kind_color(k));
                                        ui.label(
                                            RichText::new(k.label())
                                                .font(regular(13.5))
                                                .color(MUTED),
                                        );
                                        ui.label(
                                            RichText::new(human_bytes(b))
                                                .font(semibold(13.5))
                                                .color(TEXT),
                                        );
                                    });
                                }
                            },
                        );
                        ui.add_space(18.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(190.0, 190.0), Sense::hover());
                        let segs: Vec<(f64, Color32)> = Kind::ALL
                            .iter()
                            .map(|k| (self.kind_stats(*k).1 as f64, kind_color(*k)))
                            .collect();
                        donut(ui, rect.center(), 78.0, 20.0, &segs);
                        ui.painter().text(
                            rect.center() - vec2(0.0, 10.0),
                            Align2::CENTER_CENTER,
                            human_bytes(total),
                            bold(22.0),
                            TEXT,
                        );
                        ui.painter().text(
                            rect.center() + vec2(0.0, 18.0),
                            Align2::CENTER_CENTER,
                            "found",
                            regular(12.5),
                            MUTED,
                        );
                    });
                });
            });
        // Paint the background into the slot reserved before the content.
        let rect = inner.response.rect;
        let shapes = vec![
            gradient_shape(rect, 22.0, rgb(16, 46, 58), rgb(40, 28, 78)),
            Shape::rect_stroke(
                rect,
                Rounding::same(22.0),
                Stroke::new(1.0_f32, alpha(TEAL, 70)),
            ),
        ];
        ui.painter().set(bg, Shape::Vec(shapes));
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

    fn empty_state(&mut self, ui: &mut Ui) {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            logo(ui, 92.0);
            ui.add_space(20.0);
            ui.label(RichText::new("Let's tidy up").font(bold(34.0)).color(TEXT));
            ui.add_space(6.0);
            ui.label(
                RichText::new("FileClean looks for leftover installers, old screenshots and build folders in:")
                    .font(regular(15.0))
                    .color(MUTED),
            );
            ui.add_space(12.0);
            for r in &self.settings.roots {
                ui.label(RichText::new(r.display().to_string()).font(regular(14.0)).color(TEXT));
            }
            if self.settings.roots.is_empty() {
                ui.label(RichText::new("No folders yet — add some in Settings.").color(AMBER));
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
        let color = kind_color(kind);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("🔍  Search by name or folder")
                    .desired_width(300.0)
                    .margin(Margin::symmetric(12.0, 8.0)),
            );
            ui.add_space(6.0);
            toggle_chip(ui, &mut self.only_recommended, "Recommended only", color);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, "Select none", MUTED).clicked() {
                    self.select_none(Some(kind));
                }
                if ghost_button(ui, "Select recommended", color).clicked() {
                    self.select_recommended(Some(kind));
                }
            });
        });
        ui.add_space(14.0);

        let q = self.search.to_lowercase();
        let idx: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.c.kind == kind)
            .filter(|(_, i)| !self.only_recommended || i.d.is_recommended())
            .filter(|(_, i)| q.is_empty() || i.c.path.to_string_lossy().to_lowercase().contains(&q))
            .map(|(n, _)| n)
            .collect();

        if idx.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(30.0);
                    ui.label(RichText::new("✨").font(regular(40.0)).color(color));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Nothing here").font(bold(20.0)).color(TEXT));
                    ui.label(
                        RichText::new(if self.stats.is_none() {
                            "Run a scan to see results."
                        } else {
                            "No matching items. Your folders look tidy."
                        })
                        .color(MUTED),
                    );
                    ui.add_space(30.0);
                });
            });
            return;
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                if kind == Kind::Screenshot {
                    let gap = 16.0;
                    let w = 214.0;
                    let cols = (((ui.available_width() + gap) / (w + gap)).floor() as usize).max(1);
                    let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
                    for chunk in idx.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for &i in chunk {
                                self.shot_card(ui, i, w);
                            }
                        });
                        ui.add_space(gap - 8.0);
                    }
                } else {
                    for &i in &idx {
                        self.row(ui, i);
                        ui.add_space(2.0);
                    }
                }
                ui.add_space(16.0);
            });
    }

    fn row(&mut self, ui: &mut Ui, i: usize) {
        let now = SystemTime::now();
        let item = &self.items[i];
        let color = kind_color(item.c.kind);
        let selected = item.selected;
        let frame = egui::Frame::none()
            .fill(if selected { alpha(color, 14) } else { CARD })
            .stroke(Stroke::new(
                1.0_f32,
                if selected { alpha(color, 110) } else { BORDER },
            ))
            .rounding(14.0_f32)
            .inner_margin(Margin::symmetric(16.0, 12.0));
        let resp = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (cr, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                paint_check(ui, cr, selected, false, color);
                ui.add_space(4.0);
                icon_tile(ui, 42.0, kind_icon(item.c.kind), color);
                ui.add_space(4.0);
                let text_w = (ui.available_width() - 300.0).max(160.0);
                ui.vertical(|ui| {
                    ui.set_width(text_w);
                    elided(ui, &item.c.display_title(), semibold(15.0), TEXT, text_w);
                    elided(
                        ui,
                        &item.c.path.display().to_string(),
                        regular(12.5),
                        FAINT,
                        text_w,
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for r in item.c.reasons.iter().take(2) {
                            pill(ui, r, MUTED, CARD_HI);
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (txt, fg) = match &item.d {
                        Decision::Recommend(_) => ("Recommended", GREEN),
                        _ => ("Review", AMBER),
                    };
                    pill(ui, txt, fg, alpha(fg, 26)).on_hover_text(item.d.why());
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.with_layout(Layout::top_down(Align::Max), |ui| {
                            ui.label(
                                RichText::new(human_bytes(item.c.size))
                                    .font(bold(16.0))
                                    .color(TEXT),
                            );
                            ui.label(
                                RichText::new(format!("{} old", human_age(item.c.age_days(now))))
                                    .font(regular(12.5))
                                    .color(MUTED),
                            );
                        });
                    });
                });
            });
        });
        let r = resp.response.interact(Sense::click());
        let path = self.items[i].c.path.clone();
        r.context_menu(|ui| {
            if ui.button("Show in Explorer").clicked() {
                sys::reveal_in_explorer(&path);
                ui.close_menu();
            }
        });
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.items[i].selected = !self.items[i].selected;
        }
    }

    fn shot_card(&mut self, ui: &mut Ui, i: usize, w: f32) {
        let now = SystemTime::now();
        let h = 206.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let item = &self.items[i];
        let selected = item.selected;
        let p = ui.painter();
        p.rect_filled(
            rect,
            Rounding::same(16.0),
            if selected { alpha(TEAL, 16) } else { CARD },
        );
        p.rect_stroke(
            rect,
            Rounding::same(16.0),
            if selected {
                Stroke::new(2.0_f32, TEAL)
            } else if resp.hovered() {
                Stroke::new(1.0_f32, alpha(TEAL, 120))
            } else {
                Stroke::new(1.0_f32, BORDER)
            },
        );
        let img_rect = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(w - 16.0, 128.0));
        let path = item.c.path.clone();
        if let Some(tex) = self.thumbs.get(&path) {
            let [tw, th] = tex.size();
            let (tw, th) = (tw as f32, th as f32);
            let target = img_rect.width() / img_rect.height();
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
            egui::Image::new((tex.id(), img_rect.size()))
                .uv(uv)
                .rounding(10.0_f32)
                .paint_at(ui, img_rect);
            if !selected {
                ui.painter()
                    .rect_filled(img_rect, Rounding::same(10.0), alpha(BG, 40));
            }
        } else {
            ui.painter()
                .rect_filled(img_rect, Rounding::same(10.0), CARD_HI);
            ui.painter().text(
                img_rect.center(),
                Align2::CENTER_CENTER,
                "🖼",
                regular(28.0),
                FAINT,
            );
            if !item.c.cloud_only {
                self.thumbs.request(&path);
            }
        }
        let item = &self.items[i];
        let p = ui.painter();
        paint_check(
            ui,
            Rect::from_min_size(img_rect.min + vec2(10.0, 10.0), vec2(22.0, 22.0)),
            selected,
            resp.hovered(),
            TEAL,
        );
        if let Some((dw, dh)) = item.c.dimensions {
            let g = p.layout_no_wrap(format!("{dw}×{dh}"), semibold(11.0), TEXT);
            let br = Rect::from_min_size(
                img_rect.right_bottom() - g.size() - vec2(18.0, 14.0),
                g.size() + vec2(10.0, 6.0),
            );
            p.rect_filled(br, Rounding::same(6.0), alpha(BG, 190));
            p.galley(br.min + vec2(5.0, 3.0), g, TEXT);
        }
        if !item.d.is_recommended() {
            let g = p.layout_no_wrap("REVIEW".into(), semibold(10.5), AMBER);
            let br = Rect::from_min_size(
                egui::pos2(img_rect.right() - g.size().x - 20.0, img_rect.top() + 10.0),
                g.size() + vec2(10.0, 6.0),
            );
            p.rect_filled(br, Rounding::same(6.0), alpha(BG, 200));
            p.galley(br.min + vec2(5.0, 3.0), g, AMBER);
        }
        let name = ellipsize(ui, &item.c.file_name(), semibold(13.5), w - 24.0);
        p.text(
            egui::pos2(rect.left() + 12.0, img_rect.bottom() + 22.0),
            Align2::LEFT_CENTER,
            name,
            semibold(13.5),
            TEXT,
        );
        p.text(
            egui::pos2(rect.left() + 12.0, img_rect.bottom() + 46.0),
            Align2::LEFT_CENTER,
            format!(
                "{}  ·  {} old",
                human_bytes(item.c.size),
                human_age(item.c.age_days(now))
            ),
            regular(12.5),
            MUTED,
        );
        let tip = format!(
            "{}\n\n{}\n{}",
            item.c.path.display(),
            item.d.why(),
            item.c.reasons.join("\n")
        );
        let resp = resp.on_hover_text(tip);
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
            self.items[i].selected = !self.items[i].selected;
        }
    }

    // ---------- projects ----------

    fn projects_view(&mut self, ui: &mut Ui) {
        if self.projects.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("No projects found yet")
                        .font(bold(18.0))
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
                        icon_tile(ui, 40.0, "📁", VIOLET);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Copies of the same project").font(semibold(16.0)).color(TEXT));
                            ui.label(
                                RichText::new(format!(
                                    "Keep the newest, move the rest into an {ARCHIVE_DIR} folder. Moves can be undone from Activity."
                                ))
                                .font(regular(12.5))
                                .color(MUTED),
                            );
                        });
                    });
                    ui.add_space(12.0);
                    for (gi, g) in self.sprawl.iter().enumerate() {
                        egui::Frame::none()
                            .fill(CARD_HI)
                            .rounding(12.0_f32)
                            .inner_margin(Margin::symmetric(14.0, 10.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&g.base).font(bold(15.0)).color(TEXT));
                                    pill(ui, &format!("keep {}", g.keep.name), GREEN, alpha(GREEN, 24));
                                    for o in &g.older {
                                        pill(ui, &format!("archive {}", o.name), AMBER, alpha(AMBER, 24));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let label = format!("Archive {}", g.older.len());
                                        if ghost_button(ui, &label, VIOLET).clicked() {
                                            archive_group = Some(gi);
                                        }
                                    });
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
                ui.add_space(18.0);
            }
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("projects")
                    .num_columns(5)
                    .spacing([28.0, 14.0])
                    .show(ui, |ui| {
                        for h in ["PROJECT", "STACK", "LAST ACTIVE", "BUILD FILES", "GIT"] {
                            ui.label(RichText::new(h).font(semibold(11.5)).color(FAINT));
                        }
                        ui.end_row();
                        for p in &self.projects {
                            let idle = now
                                .duration_since(p.last_activity)
                                .map(|d| d.as_secs_f64() / 86_400.0)
                                .unwrap_or(0.0);
                            ui.vertical(|ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&p.name).font(semibold(14.5)).color(TEXT))
                                        .extend(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(p.path.display().to_string()).font(regular(11.5)).color(FAINT),
                                    )
                                    .extend(),
                                );
                            });
                            ui.horizontal(|ui| {
                                for s in &p.stacks {
                                    pill(ui, s, TEAL, alpha(TEAL, 22));
                                }
                            });
                            let fresh = idle < 14.0;
                            ui.label(
                                RichText::new(format!("{} ago", human_age(idle)))
                                    .color(if fresh { GREEN } else { MUTED }),
                            );
                            ui.label(
                                RichText::new(human_bytes(p.artifact_bytes))
                                    .font(semibold(14.0))
                                    .color(if p.artifact_bytes > 500 * 1024 * 1024 { AMBER } else { TEXT }),
                            );
                            ui.label(RichText::new(if p.has_git { "✔" } else { "—" }).color(if p.has_git {
                                GREEN
                            } else {
                                FAINT
                            }));
                            ui.end_row();
                        }
                    });
            });
        });
        if let Some(g) = archive_group {
            self.modal = Some(Modal::ConfirmArchive(g));
        }
    }

    // ---------- activity ----------

    fn activity_view(&mut self, ui: &mut Ui) {
        let has_moves = self.activity.iter().any(|e| e.op == "move" && e.ok);
        if has_moves && ghost_button(ui, "Undo archive moves", TEAL).clicked() {
            let ctx = ui.ctx().clone();
            self.undo(&ctx);
        }
        ui.add_space(12.0);
        if self.activity.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Nothing yet").font(bold(18.0)).color(TEXT));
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
                for e in self.activity.iter().rev() {
                    let (label, color) = match (e.op.as_str(), e.ok) {
                        (_, false) => ("FAILED", ROSE),
                        ("recycle", _) => ("RECYCLED", TEAL),
                        ("delete", _) => ("DELETED", ROSE),
                        ("move", _) => ("ARCHIVED", VIOLET),
                        ("undo-move", _) => ("RESTORED", GREEN),
                        _ => ("SKIPPED", AMBER),
                    };
                    egui::Frame::none()
                        .fill(CARD)
                        .rounding(12.0_f32)
                        .inner_margin(Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                pill(ui, label, color, alpha(color, 26));
                                ui.label(RichText::new(e.path.display().to_string()).color(TEXT));
                                if let Some(err) = &e.error {
                                    ui.label(RichText::new(err).color(ROSE));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(human_bytes(e.bytes)).color(MUTED));
                                });
                            });
                        });
                    ui.add_space(4.0);
                }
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
                            .font(semibold(16.0))
                            .color(TEXT),
                    );
                    ui.add_space(8.0);
                    let mut remove = None;
                    for (n, r) in self.settings.roots.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("📁").color(TEAL));
                            ui.label(RichText::new(r.display().to_string()).color(TEXT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Remove").clicked() {
                                    remove = Some(n);
                                }
                            });
                        });
                    }
                    if let Some(n) = remove {
                        self.settings.roots.remove(n);
                    }
                    ui.add_space(6.0);
                    if ghost_button(ui, "Add folder…", TEAL).clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            if !self.settings.roots.contains(&dir) {
                                self.settings.roots.push(dir);
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut self.settings.scan_build_artifacts,
                        "Look for build folders (node_modules, target, .venv …)",
                    );
                });
                ui.add_space(14.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("How careful to be")
                            .font(semibold(16.0))
                            .color(TEXT),
                    );
                    ui.add_space(8.0);
                    let p = &mut self.settings.policy;
                    egui::Grid::new("policy")
                        .num_columns(2)
                        .spacing([24.0, 12.0])
                        .show(ui, |ui| {
                            let mut days = |ui: &mut Ui, label: &str, v: &mut u32| {
                                ui.label(RichText::new(label).color(MUTED));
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
                            ui.label(RichText::new("Screenshot confidence").color(MUTED));
                            changed_policy |= ui
                                .add(egui::Slider::new(
                                    &mut p.screenshot_min_confidence,
                                    0.3..=1.0,
                                ))
                                .changed();
                            ui.end_row();
                        });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Never touch paths containing (one per line)").color(MUTED),
                    );
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut self.exclude_text)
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
                ui.add_space(14.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Default delete action")
                            .font(semibold(16.0))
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
        let resp = egui::Modal::new(egui::Id::new("fc-modal"))
            .backdrop_color(alpha(Color32::BLACK, 170))
            .frame(card().inner_margin(28.0_f32).shadow(egui::epaint::Shadow {
                offset: vec2(0.0, 18.0),
                blur: 48.0,
                spread: 0.0,
                color: alpha(Color32::BLACK, 140),
            }))
            .show(ctx, |ui| {
                ui.set_width(500.0);
                match &modal {
                    Modal::ConfirmDelete(mode) => {
                        let n = self.selected_count();
                        let bytes = self.selected_bytes();
                        let permanent = *mode == DeleteMode::Permanent;
                        let (icon, color) = if permanent { ("🗑", ROSE) } else { ("♻", TEAL) };
                        ui.horizontal(|ui| {
                            icon_tile(ui, 48.0, icon, color);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(if permanent {
                                        format!("Delete {n} items permanently?")
                                    } else {
                                        format!("Move {n} items to the Recycle Bin?")
                                    })
                                    .font(bold(21.0))
                                    .color(TEXT),
                                );
                                ui.label(
                                    RichText::new(format!("{} will be freed", human_bytes(bytes)))
                                        .font(regular(14.0))
                                        .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(16.0);
                        let mut biggest: Vec<&Item> = self.items.iter().filter(|i| i.selected).collect();
                        biggest.sort_by_key(|i| std::cmp::Reverse(i.c.size));
                        for it in biggest.iter().take(5) {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(kind_icon(it.c.kind)).color(kind_color(it.c.kind)));
                                elided(ui, &it.c.display_title(), regular(13.5), TEXT, 330.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(human_bytes(it.c.size)).font(semibold(13.5)).color(MUTED));
                                });
                            });
                        }
                        if biggest.len() > 5 {
                            ui.label(
                                RichText::new(format!("…and {} more", biggest.len() - 5))
                                    .font(regular(12.5))
                                    .color(FAINT),
                            );
                        }
                        ui.add_space(14.0);
                        let (bg, fg, text) = if permanent {
                            (
                                alpha(ROSE, 20),
                                ROSE,
                                "This can't be undone. Space is freed immediately (this is not secure erasure). Files that changed since the scan are skipped.",
                            )
                        } else {
                            (
                                alpha(TEAL, 16),
                                TEAL,
                                "You can restore everything from the Recycle Bin. Files that changed since the scan are skipped.",
                            )
                        };
                        egui::Frame::none().fill(bg).rounding(10.0_f32).inner_margin(12.0_f32).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(text).font(regular(13.0)).color(fg));
                        });
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            if ghost_button(ui, "Cancel", MUTED).clicked() {
                                close = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if permanent {
                                    if hold_button(ui, &mut self.hold_start, self.hold_preview) {
                                        confirmed = true;
                                    }
                                } else if primary_button(ui, "Move to Recycle Bin", true).clicked() {
                                    confirmed = true;
                                }
                            });
                        });
                    }
                    Modal::ConfirmArchive(g) => {
                        let Some(group) = self.sprawl.get(*g) else {
                            close = true;
                            return;
                        };
                        ui.horizontal(|ui| {
                            icon_tile(ui, 48.0, "📁", VIOLET);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("Archive {} copies of “{}”?", group.older.len(), group.base))
                                        .font(bold(21.0))
                                        .color(TEXT),
                                );
                                ui.label(
                                    RichText::new(format!("Keeping {} (most recently active)", group.keep.name))
                                        .color(MUTED),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        for o in &group.older {
                            let dest = o.path.parent().map(|p| p.join(ARCHIVE_DIR)).unwrap_or_default();
                            ui.label(
                                RichText::new(format!("{}  →  {}", o.path.display(), dest.display()))
                                    .font(regular(13.0))
                                    .color(TEXT),
                            );
                        }
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            if ghost_button(ui, "Cancel", MUTED).clicked() {
                                close = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if primary_button(ui, "Archive (undoable)", true).clicked() {
                                    confirmed = true;
                                }
                            });
                        });
                    }
                }
            });
        if resp.should_close() && self.hold_start.is_none() {
            close = true;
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
            .anchor(Align2::RIGHT_BOTTOM, vec2(-28.0, -100.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(CARD_HI)
                    .stroke(Stroke::new(1.0_f32, alpha(TEAL, 120)))
                    .rounding(14.0_f32)
                    .inner_margin(Margin::symmetric(18.0, 14.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("✔").font(bold(16.0)).color(GREEN));
                            ui.label(RichText::new(msg).font(semibold(14.5)).color(TEXT));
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

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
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

fn section_label(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.label(RichText::new(text).font(semibold(11.0)).color(FAINT));
    });
    ui.add_space(2.0);
}

fn stat(ui: &mut Ui, value: &str, label: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).font(bold(22.0)).color(TEXT));
        ui.label(RichText::new(label).font(regular(12.0)).color(MUTED));
    });
}

fn ratio_bar(ui: &mut Ui, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(3.0), CARD_HI);
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0));
    if fill.width() > 0.5 {
        ui.painter().rect_filled(fill, Rounding::same(3.0), color);
    }
}

fn toggle_chip(ui: &mut Ui, on: &mut bool, text: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(
        text.to_string(),
        semibold(13.0),
        if *on { BG } else { MUTED },
    );
    let size = vec2(g.size().x + 26.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    if *on {
        p.rect_filled(rect, Rounding::same(17.0), color);
    } else {
        p.rect_filled(rect, Rounding::same(17.0), CARD);
        p.rect_stroke(rect, Rounding::same(17.0), Stroke::new(1.0_f32, BORDER));
    }
    p.galley(rect.center() - g.size() / 2.0, g, MUTED);
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *on = !*on;
    }
}

fn scanning_card(ui: &mut Ui, files: u64, found: usize, current: &str) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            icon_tile(ui, 48.0, "🔍", TEAL);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Scanning your folders…")
                        .font(bold(22.0))
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "{} files checked  ·  {found} candidates so far",
                        fmt_int(files)
                    ))
                    .color(MUTED),
                );
            });
        });
        ui.add_space(16.0);
        let w = ui.available_width();
        progress_bar(ui, w, None);
        ui.add_space(10.0);
        let w = ui.available_width();
        elided(ui, current, regular(12.0), FAINT, w);
    });
}

fn ellipsize(ui: &Ui, text: &str, font: egui::FontId, max_w: f32) -> String {
    let fits = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), TEXT)
            .size()
            .x
            <= max_w
    };
    if fits(text) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if fits(&cand) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Hold-to-confirm button for permanent deletion.
fn hold_button(ui: &mut Ui, start: &mut Option<f64>, preview: Option<f32>) -> bool {
    let size = vec2(230.0, 42.0);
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
    p.rect_filled(rect, Rounding::same(12.0), alpha(ROSE, 26));
    if t > 0.0 {
        let mut fill = rect;
        fill.set_width(rect.width() * t);
        p.rect_filled(fill, Rounding::same(12.0), ROSE);
    }
    p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, ROSE));
    let label = if t > 0.0 {
        "Keep holding…"
    } else {
        "Hold to delete forever"
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        semibold(14.5),
        if t > 0.5 { BG } else { ROSE },
    );
    if t >= 1.0 && preview.is_none() {
        *start = None;
        return true;
    }
    false
}

fn gradient_shape(rect: Rect, rounding: f32, a: Color32, b: Color32) -> Shape {
    use eframe::egui::epaint::Mesh;
    use std::f32::consts::TAU;
    let r = rounding.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.right_bottom() - vec2(r, r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 0.25),
        (rect.left_top() + vec2(r, r), 0.5),
        (rect.right_top() + vec2(-r, r), 0.75),
    ];
    let mut pts = Vec::new();
    for (c, start) in corners {
        for i in 0..=8 {
            let t = (start + i as f32 / 8.0 * 0.25) * TAU;
            pts.push(c + vec2(t.cos(), t.sin()) * r);
        }
    }
    let color_at = |p: egui::Pos2| {
        let t = ((p.x - rect.left()) / rect.width() * 0.7
            + (p.y - rect.top()) / rect.height() * 0.3)
            .clamp(0.0, 1.0);
        lerp_color(a, b, t)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for p in &pts {
        mesh.colored_vertex(*p, color_at(*p));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    Shape::mesh(mesh)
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
