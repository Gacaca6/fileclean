//! `fileclean` — scan, review and clean from the terminal.
//! Every destructive command is a dry run unless `--execute` is given.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use fc_core::journal::undo_moves;
use fc_core::util::{human_age, human_ago, human_bytes};
use fc_core::*;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

#[derive(Parser)]
#[command(
    name = "fileclean",
    version,
    about = "Find and remove leftover installers, old screenshots and build clutter."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum, PartialEq)]
enum KindArg {
    Installer,
    Screenshot,
    Artifact,
}

impl From<KindArg> for Kind {
    fn from(k: KindArg) -> Self {
        match k {
            KindArg::Installer => Kind::Installer,
            KindArg::Screenshot => Kind::Screenshot,
            KindArg::Artifact => Kind::BuildArtifact,
        }
    }
}

#[derive(clap::Args)]
struct ScanArgs {
    /// Folder to scan (repeatable). Defaults to Downloads, Desktop and Screenshots.
    #[arg(long = "root", short = 'r')]
    roots: Vec<PathBuf>,
    /// Only this kind (repeatable).
    #[arg(long = "kind", short = 'k', value_enum)]
    kinds: Vec<KindArg>,
}

#[derive(Subcommand)]
enum Cmd {
    /// List what FileClean would suggest removing.
    Scan {
        #[command(flatten)]
        scan: ScanArgs,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
        /// Also show items the policy hides.
        #[arg(long)]
        all: bool,
    },
    /// Remove the recommended items (dry run unless --execute).
    Clean {
        #[command(flatten)]
        scan: ScanArgs,
        /// Actually do it.
        #[arg(long)]
        execute: bool,
        /// Delete permanently instead of moving to the Recycle Bin.
        #[arg(long)]
        permanent: bool,
        /// Skip the interactive "type yes" prompt (for scripts).
        #[arg(long)]
        yes: bool,
    },
    /// List developer projects and duplicate copies.
    Projects {
        #[command(flatten)]
        scan: ScanArgs,
        #[arg(long)]
        json: bool,
    },
    /// Move older copies of duplicated projects into an `_archive` folder (dry run unless --execute).
    Arrange {
        #[command(flatten)]
        scan: ScanArgs,
        #[arg(long)]
        execute: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Put back everything the last `arrange` moved.
    Undo {
        /// A specific journal file; defaults to the latest one with moves.
        journal: Option<PathBuf>,
    },
    /// Show what is taking space on a drive or folder.
    Space {
        /// Drive or folder to measure (default: the system drive).
        path: Option<PathBuf>,
        /// How many folder levels to print.
        #[arg(long, default_value_t = 2)]
        depth: usize,
        /// How many of the biggest folders to list.
        #[arg(long, default_value_t = 15)]
        top: usize,
        #[arg(long)]
        json: bool,
    },
    /// List developer caches (package caches, AI models, editor caches …) and clean them.
    Caches {
        #[arg(long)]
        json: bool,
        /// Ids to clean (see the list), or "recommended" for every cache that rebuilds itself.
        #[arg(long, value_delimiter = ',')]
        clean: Vec<String>,
        /// Actually delete (permanently: caches in the Recycle Bin would still use the space).
        #[arg(long)]
        execute: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Show what FileClean knows about this machine.
    Doctor,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Scan { scan, json, all } => cmd_scan(scan, json, all),
        Cmd::Clean {
            scan,
            execute,
            permanent,
            yes,
        } => cmd_clean(scan, execute, permanent, yes),
        Cmd::Projects { scan, json } => cmd_projects(scan, json),
        Cmd::Arrange { scan, execute, yes } => cmd_arrange(scan, execute, yes),
        Cmd::Undo { journal } => cmd_undo(journal),
        Cmd::Space {
            path,
            depth,
            top,
            json,
        } => cmd_space(path, depth, top, json),
        Cmd::Caches {
            json,
            clean,
            execute,
            yes,
        } => cmd_caches(json, clean, execute, yes),
        Cmd::Doctor => cmd_doctor(),
    }
}

fn run_scan(args: &ScanArgs, settings: &Settings) -> (ScanReport, Vec<PathBuf>) {
    let roots = if args.roots.is_empty() {
        settings.roots.clone()
    } else {
        args.roots.clone()
    };
    let mut opts = ScanOptions::new(roots.clone());
    if !args.kinds.is_empty() {
        opts.kinds = args.kinds.iter().map(|k| Kind::from(*k)).collect();
    } else if !settings.scan_build_artifacts {
        opts.kinds.retain(|k| *k != Kind::BuildArtifact);
    }
    let apps = InstalledApps::load_system();
    eprintln!(
        "Scanning {} folder(s)… ({} installed apps known)",
        roots.len(),
        apps.len()
    );
    let cancel = AtomicBool::new(false);
    let report = scan(&opts, &apps, &cancel, |_| {});
    eprintln!(
        "Looked at {} files in {} folders in {} ms ({} links skipped, {} errors).",
        report.stats.files,
        report.stats.dirs,
        report.stats.elapsed_ms,
        report.stats.links_skipped,
        report.stats.errors
    );
    (report, roots)
}

fn decided(report: &ScanReport, settings: &Settings) -> Vec<(Candidate, Decision)> {
    let now = SystemTime::now();
    let reliable = sys::last_access_tracking().unwrap_or(false);
    report
        .candidates
        .iter()
        .map(|c| (c.clone(), decide(c, &settings.policy, now, reliable)))
        .collect()
}

fn cmd_scan(args: ScanArgs, json: bool, all: bool) -> Result<()> {
    let settings = Settings::load();
    let (report, _) = run_scan(&args, &settings);
    let items: Vec<_> = decided(&report, &settings)
        .into_iter()
        .filter(|(_, d)| all || d.is_visible())
        .collect();
    if json {
        let out: Vec<_> = items
            .iter()
            .map(|(c, d)| serde_json::json!({ "candidate": c, "decision": d }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    let now = SystemTime::now();
    for kind in Kind::ALL {
        let group: Vec<_> = items.iter().filter(|(c, _)| c.kind == kind).collect();
        if group.is_empty() {
            continue;
        }
        let bytes: u64 = group.iter().map(|(c, _)| c.size).sum();
        println!(
            "\n== {} ({} items, {}) ==",
            kind.label(),
            group.len(),
            human_bytes(bytes)
        );
        for (c, d) in group {
            let mark = match d {
                Decision::Recommend(_) => "[x]",
                Decision::Review(_) => "[ ]",
                Decision::Hide(_) => " - ",
            };
            println!(
                "{mark} {:>9}  {:>9}  {}",
                human_bytes(c.size),
                human_age(c.age_days(now)),
                c.path.display()
            );
            println!("              {} · {}", d.why(), c.reasons.join(" · "));
        }
    }
    let recommended: u64 = items
        .iter()
        .filter(|(_, d)| d.is_recommended())
        .map(|(c, _)| c.size)
        .sum();
    println!("\nRecommended to remove: {}", human_bytes(recommended));
    Ok(())
}

fn ask_yes(prompt: &str) -> Result<bool> {
    print!("{prompt} Type \"yes\" to continue: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().eq_ignore_ascii_case("yes"))
}

fn print_outcome(out: &Outcome, journal: &Journal) {
    println!(
        "Done: {} items, {} freed. Skipped {}, failed {}.",
        out.done.len(),
        human_bytes(out.bytes),
        out.skipped.len(),
        out.failed.len()
    );
    for (p, why) in &out.skipped {
        println!("  skipped {} — {why}", p.display());
    }
    for (p, why) in &out.failed {
        println!("  failed  {} — {why}", p.display());
    }
    println!("Journal: {}", journal.path().display());
}

fn cmd_clean(args: ScanArgs, execute_it: bool, permanent: bool, yes: bool) -> Result<()> {
    let settings = Settings::load();
    let (report, roots) = run_scan(&args, &settings);
    let mode = if permanent {
        DeleteMode::Permanent
    } else {
        settings.delete_mode
    };
    let mut plan = ExecutionPlan::new(roots);
    for (c, d) in decided(&report, &settings) {
        if d.is_recommended() {
            plan.push(PlannedAction::delete(&c, mode));
        }
    }
    if plan.is_empty() {
        println!("Nothing to clean. Your folders look tidy.");
        return Ok(());
    }
    let verb = match mode {
        DeleteMode::RecycleBin => "move to the Recycle Bin",
        DeleteMode::Permanent => "PERMANENTLY DELETE",
    };
    println!(
        "Plan: {verb} {} items ({}):",
        plan.len(),
        human_bytes(plan.total_bytes())
    );
    for a in plan.items() {
        println!("  {}", a.path.display());
    }
    if !execute_it {
        println!("\nDry run — nothing was changed. Add --execute to do it.");
        return Ok(());
    }
    if !yes && !ask_yes(&format!("\nAbout to {verb} {} items.", plan.len()))? {
        bail!("cancelled");
    }
    let mut journal = Journal::create_in(&Journal::default_dir()).context("opening journal")?;
    let out = execute(
        plan.confirm(UserConfirmation::from_user_input()),
        &mut journal,
        |_, _, _| {},
    );
    print_outcome(&out, &journal);
    Ok(())
}

fn cmd_projects(args: ScanArgs, json: bool) -> Result<()> {
    let settings = Settings::load();
    let (report, _) = run_scan(&args, &settings);
    let sprawl = find_sprawl(&report.projects);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "projects": report.projects,
                "duplicates": sprawl,
            }))?
        );
        return Ok(());
    }
    let now = SystemTime::now();
    println!("\n== Projects ({}) ==", report.projects.len());
    for p in &report.projects {
        let idle = now
            .duration_since(p.last_activity)
            .map(|d| d.as_secs_f64() / 86_400.0)
            .unwrap_or(0.0);
        println!(
            "{:<28} {:<14} active {:>13}  {:>9} build files{}  {}",
            p.name,
            p.stacks.join("+"),
            human_ago(idle),
            human_bytes(p.artifact_bytes),
            if p.has_git { "  git" } else { "     " },
            p.path.display()
        );
    }
    if !sprawl.is_empty() {
        println!("\n== Duplicate copies ==");
        for g in &sprawl {
            println!("{}: keep {} ", g.base, g.keep.path.display());
            for o in &g.older {
                println!("    archive {}", o.path.display());
            }
        }
    }
    Ok(())
}

fn cmd_arrange(args: ScanArgs, execute_it: bool, yes: bool) -> Result<()> {
    let settings = Settings::load();
    let (report, roots) = run_scan(&args, &settings);
    let mut plan = ExecutionPlan::new(roots);
    for g in find_sprawl(&report.projects) {
        for o in g.older {
            if let Some(parent) = o.path.parent() {
                let dest = parent.join(projects::ARCHIVE_DIR);
                plan.push(PlannedAction::move_into(o.path.clone(), true, 0, dest));
            }
        }
    }
    if plan.is_empty() {
        println!("No duplicate project copies found.");
        return Ok(());
    }
    println!("Plan: archive {} older project copies:", plan.len());
    for a in plan.items() {
        if let ActionKind::MoveInto(dest) = &a.action {
            println!("  {}  →  {}", a.path.display(), dest.display());
        }
    }
    if !execute_it {
        println!(
            "\nDry run — nothing was moved. Add --execute to do it (undo with `fileclean undo`)."
        );
        return Ok(());
    }
    if !yes && !ask_yes("\nMove them?")? {
        bail!("cancelled");
    }
    let mut journal = Journal::create_in(&Journal::default_dir())?;
    let out = execute(
        plan.confirm(UserConfirmation::from_user_input()),
        &mut journal,
        |_, _, _| {},
    );
    print_outcome(&out, &journal);
    Ok(())
}

fn cmd_undo(path: Option<PathBuf>) -> Result<()> {
    let dir = Journal::default_dir();
    let path = match path {
        Some(p) => p,
        None => Journal::latest_with_moves(&dir).context("no journal with moves found")?,
    };
    let entries = Journal::read(&path)?;
    let mut journal = Journal::create_in(&dir)?;
    let (restored, errors) = undo_moves(&entries, &mut journal);
    println!("Restored {restored} item(s) from {}", path.display());
    for e in errors {
        println!("  could not restore: {e}");
    }
    Ok(())
}

/// A copy of `n` with folders below `depth` levels dropped.
fn trimmed(n: &SpaceNode, depth: usize) -> SpaceNode {
    SpaceNode {
        children: if depth == 0 {
            Vec::new()
        } else {
            n.children.iter().map(|c| trimmed(c, depth - 1)).collect()
        },
        ..n.clone()
    }
}

fn print_tree(n: &SpaceNode, total: u64, depth: usize, indent: usize) {
    for c in &n.children {
        if c.bytes * 200 < total {
            continue; // under 0.5% of the drive
        }
        let tag = if c.system { "  (system)" } else { "" };
        println!(
            "{:>10}  {}{}{tag}",
            human_bytes(c.bytes),
            "  ".repeat(indent),
            c.name
        );
        if depth > 1 {
            print_tree(c, total, depth - 1, indent + 1);
        }
    }
}

fn cmd_space(path: Option<PathBuf>, depth: usize, top: usize, json: bool) -> Result<()> {
    let drives = sys::fixed_drives();
    let root = path
        .or_else(|| {
            std::env::var_os("SystemDrive")
                .map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy())))
        })
        .or_else(|| drives.first().map(|d| d.root.clone()))
        .context("no drive to measure; pass a path")?;
    let progress = SpaceProgress::default();
    let scan = scan_space(
        &root,
        &SpaceOptions::default(),
        &AtomicBool::new(false),
        &progress,
    );
    let disk = sys::disk_space(&root);
    if json {
        let out = serde_json::json!({
            "path": root,
            "disk": disk.map(|(total, free)| serde_json::json!({"total": total, "free": free})),
            "drives": drives,
            "stats": scan.stats,
            "hotspots": scan.root.hotspots(top).iter().map(|n| serde_json::json!({
                "path": n.path, "bytes": n.bytes, "files": n.files, "system": n.system,
            })).collect::<Vec<_>>(),
            "tree": trimmed(&scan.root, depth),
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    for d in &drives {
        println!(
            "{}  {} free of {}",
            d.root.display(),
            human_bytes(d.free),
            human_bytes(d.total)
        );
    }
    println!(
        "\n{} in {} files under {} ({:.1} s, {} folders unreadable, {} links not followed)\n",
        human_bytes(scan.root.bytes),
        scan.stats.files,
        root.display(),
        scan.stats.elapsed_ms as f64 / 1000.0,
        scan.stats.unreadable,
        scan.stats.links_skipped
    );
    print_tree(&scan.root, scan.root.bytes.max(1), depth, 0);
    println!("\nBiggest folders:");
    for n in scan.root.hotspots(top) {
        println!("{:>10}  {}", human_bytes(n.bytes), n.path.display());
    }
    Ok(())
}

fn cmd_caches(json: bool, clean: Vec<String>, execute_it: bool, yes: bool) -> Result<()> {
    let caches = find_caches(&AtomicBool::new(false));
    let now = SystemTime::now();
    if json && clean.is_empty() {
        println!("{}", serde_json::to_string_pretty(&caches)?);
        return Ok(());
    }
    if clean.is_empty() {
        let total: u64 = caches.iter().map(|c| c.bytes).sum();
        println!("{} in developer caches\n", human_bytes(total));
        for c in &caches {
            let used = c
                .last_used
                .and_then(|t| now.duration_since(t).ok())
                .map(|d| human_ago(d.as_secs_f64() / 86_400.0))
                .unwrap_or_default();
            let how = match c.spec.safety {
                CacheSafety::Rebuilds => "rebuilds itself",
                CacheSafety::Review => "review",
                CacheSafety::UseTool => "use the tool",
            };
            println!(
                "{:>10}  {:<16} {:<28} {:<16} {}",
                human_bytes(c.bytes),
                c.id(),
                c.spec.name,
                how,
                used
            );
            if let Some(cmd) = &c.spec.command {
                println!("{:>10}  {:<16} $ {cmd}", "", "");
            }
        }
        println!("\nClean with: fileclean caches --clean <id>[,<id>] (or --clean recommended)");
        return Ok(());
    }
    let want = |c: &DevCache| {
        clean.iter().any(|w| {
            w.eq_ignore_ascii_case(c.id())
                || (w.eq_ignore_ascii_case("recommended") && c.spec.safety == CacheSafety::Rebuilds)
        })
    };
    let chosen: Vec<&DevCache> = caches.iter().filter(|c| want(c)).collect();
    for c in &chosen {
        if !c.deletable() {
            println!(
                "{}: FileClean does not delete this. {}",
                c.spec.name,
                c.spec.command.as_deref().unwrap_or("")
            );
        }
    }
    let plan = devcache::plan_for(
        chosen
            .iter()
            .flat_map(|c| c.items.iter().map(move |i| (*c, i))),
    );
    if plan.is_empty() {
        println!("Nothing to clean.");
        return Ok(());
    }
    println!(
        "Plan: PERMANENTLY DELETE {} items ({}) from: {}",
        plan.len(),
        human_bytes(plan.total_bytes()),
        chosen
            .iter()
            .filter(|c| c.deletable())
            .map(|c| c.spec.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if !execute_it {
        println!("\nDry run — nothing was changed. Add --execute to do it.");
        return Ok(());
    }
    if !yes
        && !ask_yes(&format!(
            "\nAbout to permanently delete {} items.",
            plan.len()
        ))?
    {
        bail!("cancelled");
    }
    let mut journal = Journal::create_in(&Journal::default_dir()).context("opening journal")?;
    let out = execute(
        plan.confirm(UserConfirmation::from_user_input()),
        &mut journal,
        |_, _, _| {},
    );
    print_outcome(&out, &journal);
    Ok(())
}

fn cmd_doctor() -> Result<()> {
    let settings = Settings::load();
    let apps = InstalledApps::load_system();
    println!("FileClean {}", env!("CARGO_PKG_VERSION"));
    println!(
        "Settings file:     {}",
        Settings::path()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    );
    println!("Journal folder:    {}", Journal::default_dir().display());
    println!("Installed apps:    {}", apps.len());
    println!(
        "Last-access times: {}",
        match sys::last_access_tracking() {
            Some(true) => "recorded by Windows (used to protect recently opened files)",
            Some(false) => "NOT recorded on this machine (ignored)",
            None => "unknown (ignored)",
        }
    );
    println!("Delete mode:       {:?}", settings.delete_mode);
    println!("Folders scanned:");
    for r in &settings.roots {
        println!("  {}", r.display());
    }
    Ok(())
}
