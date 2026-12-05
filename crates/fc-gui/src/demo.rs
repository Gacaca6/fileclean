//! Sample data for `--demo` mode and for the UI screenshots generated in CI.
//! Nothing here touches the disk.

use eframe::egui::{Color32, ColorImage};
use fc_core::{Candidate, InstallStatus, Kind, Project, ScanStats};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const MB: u64 = 1024 * 1024;

fn ago(days: f64) -> SystemTime {
    SystemTime::now() - Duration::from_secs_f64(days * 86_400.0)
}

fn home(rel: &str) -> PathBuf {
    PathBuf::from(format!(r"C:\Users\you\{rel}"))
}

fn base(path: PathBuf, kind: Kind, size: u64, days: f64) -> Candidate {
    Candidate {
        path,
        kind,
        is_dir: kind == Kind::BuildArtifact,
        size,
        created: ago(days),
        modified: ago(days),
        accessed: None,
        confidence: 0.95,
        reasons: vec![],
        title: None,
        install_status: None,
        dimensions: None,
        cloud_only: false,
    }
}

fn installer(
    file: &str,
    title: &str,
    mb: u64,
    days: f64,
    installed: Option<&str>,
    engine: &str,
) -> Candidate {
    let mut c = base(
        home(&format!(r"Downloads\{file}")),
        Kind::Installer,
        mb * MB,
        days,
    );
    c.title = Some(title.to_string());
    if let Some(v) = installed {
        c.reasons.push(format!("Already installed: {title} {v}"));
        c.install_status = Some(InstallStatus::InstalledAlready);
    } else {
        c.install_status = Some(InstallStatus::NotInstalled);
    }
    c.reasons
        .push(format!("Built with the {engine} installer engine"));
    c
}

fn shot(i: usize, days: f64, kb: u64, dims: (u32, u32), generic: bool) -> Candidate {
    let name = if generic {
        format!("image ({}).png", i + 2)
    } else {
        let d = ago(days);
        let secs = d
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let t = (secs + i as u64 * 15_473) % 86_400;
        format!(
            "Screenshot {} {:02}{:02}{:02}.png",
            civil_date(secs),
            t / 3600,
            (t / 60) % 60,
            t % 60
        )
    };
    let folder = if generic {
        "Downloads"
    } else {
        r"Pictures\Screenshots"
    };
    let mut c = base(
        home(&format!(r"{folder}\{name}")),
        Kind::Screenshot,
        kb * 1024,
        days,
    );
    c.dimensions = Some(dims);
    if generic {
        c.confidence = 0.4;
        c.reasons = vec!["Generic pasted-image name (common with AI chats)".into()];
    } else {
        c.reasons = vec![
            "Saved in a screenshots folder".into(),
            "Named like a screenshot".into(),
            format!("Exactly a screen resolution ({}×{})", dims.0, dims.1),
        ];
    }
    c
}

/// `YYYY-MM-DD` from unix seconds (no date crate needed).
fn civil_date(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn artifact(project: &str, dir: &str, label: &str, mb: u64, idle: f64) -> Candidate {
    let mut c = base(
        home(&format!(r"dev\{project}\{dir}")),
        Kind::BuildArtifact,
        mb * MB,
        idle,
    );
    c.confidence = 1.0;
    c.title = Some(format!("{project} · {label}"));
    c.reasons = vec![
        format!("{label} of “{project}”"),
        "Recreated automatically by the next build/install".into(),
    ];
    c
}

pub fn candidates() -> Vec<Candidate> {
    let mut v = vec![
        installer(
            "VSCodeUserSetup-x64-1.95.3.exe",
            "Microsoft Visual Studio Code",
            96,
            41.0,
            Some("1.95.3"),
            "Inno Setup",
        ),
        installer(
            "Docker Desktop Installer.exe",
            "Docker Desktop",
            612,
            74.0,
            Some("4.36.0"),
            "Squirrel",
        ),
        installer(
            "node-v22.11.0-x64.msi",
            "Node.js",
            30,
            22.0,
            Some("22.11.0"),
            "WiX",
        ),
        installer(
            "Git-2.47.0-64-bit.exe",
            "Git",
            65,
            63.0,
            Some("2.47.0"),
            "Inno Setup",
        ),
        installer(
            "python-3.13.0-amd64.exe",
            "Python 3.13.0 (64-bit)",
            27,
            35.0,
            Some("3.13.0"),
            "WiX",
        ),
        installer(
            "CursorUserSetup-x64-0.42.3.exe",
            "Cursor",
            125,
            18.0,
            Some("0.42.3"),
            "Inno Setup",
        ),
        installer("OllamaSetup.exe", "Ollama", 760, 96.0, None, "Inno Setup"),
        installer("Figma-Setup.exe", "Figma", 118, 1.0, None, "Squirrel"),
    ];
    let shots: [(f64, u64, (u32, u32), bool); 16] = [
        (22.0, 412, (1920, 1080), false),
        (25.0, 1830, (2560, 1440), false),
        (31.0, 655, (1920, 1080), false),
        (38.0, 2210, (2560, 1440), false),
        (44.0, 380, (1920, 1080), false),
        (52.0, 940, (1920, 1080), false),
        (61.0, 1260, (2560, 1440), false),
        (73.0, 515, (1920, 1080), false),
        (88.0, 720, (1920, 1080), false),
        (102.0, 1480, (2560, 1440), false),
        (130.0, 610, (1920, 1080), false),
        (175.0, 2050, (2560, 1440), false),
        (210.0, 830, (1920, 1080), false),
        (19.0, 260, (1280, 800), true),
        (27.0, 190, (1024, 640), true),
        (3.0, 600, (1920, 1080), false),
    ];
    for (i, (days, kb, dims, generic)) in shots.into_iter().enumerate() {
        v.push(shot(i, days, kb, dims, generic));
    }
    v.extend([
        artifact("rust-cli-tool", "target", "Rust build output", 2_350, 41.0),
        artifact(
            "kinyarwanda-nlp",
            ".venv",
            "Python virtual environment",
            1_120,
            95.0,
        ),
        artifact(
            "portfolio-site",
            "node_modules",
            "Node.js dependencies",
            812,
            64.0,
        ),
        artifact(
            "todo-app-v2",
            "node_modules",
            "Node.js dependencies",
            420,
            120.0,
        ),
        artifact(
            "todo-app",
            "node_modules",
            "Node.js dependencies",
            388,
            160.0,
        ),
        artifact("saas-starter", ".next", "Next.js build cache", 380, 3.0),
        artifact(
            "fileclean-site",
            "node_modules",
            "Node.js dependencies",
            290,
            1.0,
        ),
    ]);
    v
}

pub fn projects() -> Vec<Project> {
    let p = |name: &str, stacks: &[&str], git: bool, idle: f64, mb: u64| Project {
        path: home(&format!(r"dev\{name}")),
        name: name.to_string(),
        stacks: stacks.iter().map(|s| s.to_string()).collect(),
        has_git: git,
        last_activity: ago(idle),
        artifact_bytes: mb * MB,
    };
    let mut v = vec![
        p("fileclean-site", &["Node"], true, 1.0, 290),
        p("saas-starter", &["Node"], true, 3.0, 380),
        p("todo-app-final", &["Node"], false, 9.0, 0),
        p("rust-cli-tool", &["Rust"], true, 41.0, 2_350),
        p("portfolio-site", &["Node"], true, 64.0, 812),
        p("kinyarwanda-nlp", &["Python"], true, 95.0, 1_120),
        p("landing-page-copy", &["Node"], false, 110.0, 0),
        p("todo-app-v2", &["Node"], true, 120.0, 420),
        p("todo-app", &["Node"], true, 160.0, 388),
        p("landing-page", &["Node"], true, 200.0, 0),
    ];
    v.sort_by_key(|p| std::cmp::Reverse(p.last_activity));
    v
}

pub fn stats() -> ScanStats {
    ScanStats {
        files: 48_213,
        dirs: 6_120,
        links_skipped: 3,
        protected_skipped: 1,
        errors: 0,
        elapsed_ms: 1_840,
        cancelled: false,
    }
}

// ---------- procedural screenshot thumbnails ----------

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: Color32) -> Self {
        Self {
            w,
            h,
            px: vec![bg; w * h],
        }
    }
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: Color32) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                self.px[yy * self.w + xx] = c;
            }
        }
    }
    fn vgrad(&mut self, a: Color32, b: Color32) {
        for y in 0..self.h {
            let t = y as f32 / self.h as f32;
            let l = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * t) as u8;
            let c = Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()));
            for x in 0..self.w {
                self.px[y * self.w + x] = c;
            }
        }
    }
    fn image(self) -> ColorImage {
        ColorImage {
            size: [self.w, self.h],
            pixels: self.px,
        }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() as usize) % (hi - lo).max(1)
    }
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// A small fake "screenshot": code editor, chat, browser, terminal or error dialog.
pub fn fake_screenshot(seed: usize) -> ColorImage {
    let (w, h) = (384, 216);
    let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ ((seed as u64 + 1) * 0x1000_0001));
    let accents = [
        rgb(126, 166, 152),
        rgb(138, 150, 190),
        rgb(184, 160, 106),
        rgb(190, 132, 132),
        rgb(120, 150, 190),
    ];
    match seed % 5 {
        0 => {
            // Code editor
            let mut c = Canvas::new(w, h, rgb(30, 31, 42));
            c.rect(0, 0, w, 16, rgb(22, 23, 32));
            c.rect(0, 16, 64, h, rgb(25, 26, 36));
            for i in 0..8 {
                c.rect(10, 26 + i * 14, r.range(24, 46), 5, rgb(70, 74, 96));
            }
            for line in 0..17 {
                let y = 24 + line * 11;
                let mut x = 76 + r.range(0, 4) * 12;
                for _ in 0..r.range(2, 6) {
                    let len = r.range(14, 60);
                    c.rect(x, y, len, 5, accents[r.range(0, 5)]);
                    x += len + 6;
                }
            }
            c.image()
        }
        1 => {
            // AI chat
            let mut c = Canvas::new(w, h, rgb(246, 247, 251));
            c.rect(0, 0, 80, h, rgb(233, 235, 243));
            for i in 0..7 {
                c.rect(10, 18 + i * 18, r.range(36, 62), 7, rgb(196, 200, 214));
            }
            let mut y = 16;
            for i in 0..5 {
                let bw = r.range(110, 230);
                let bh = r.range(18, 40);
                if i % 2 == 0 {
                    c.rect(w - bw - 20, y, bw, bh, rgb(126, 166, 152));
                } else {
                    c.rect(96, y, bw, bh, rgb(224, 227, 238));
                }
                y += bh + 10;
            }
            c.rect(96, h - 30, w - 116, 18, rgb(255, 255, 255));
            c.image()
        }
        2 => {
            // Browser
            let mut c = Canvas::new(w, h, rgb(250, 250, 252));
            c.rect(0, 0, w, 26, rgb(223, 226, 234));
            c.rect(60, 6, w - 120, 14, rgb(255, 255, 255));
            let mut hero = Canvas::new(w - 40, 70, rgb(0, 0, 0));
            hero.vgrad(accents[seed % 5], rgb(92, 100, 128));
            for y in 0..70 {
                for x in 0..(w - 40) {
                    c.px[(36 + y) * w + 20 + x] = hero.px[y * (w - 40) + x];
                }
            }
            for i in 0..3 {
                c.rect(20 + i * 118, 120, 108, 80, rgb(236, 238, 244));
                c.rect(28 + i * 118, 130, 60, 6, rgb(150, 156, 174));
                c.rect(28 + i * 118, 142, 84, 5, rgb(190, 195, 210));
            }
            c.image()
        }
        3 => {
            // Terminal
            let mut c = Canvas::new(w, h, rgb(13, 14, 19));
            c.rect(0, 0, w, 14, rgb(36, 38, 48));
            for line in 0..18 {
                let y = 22 + line * 10;
                c.rect(10, y, 6, 5, rgb(126, 166, 152));
                let color = if line == 14 {
                    rgb(190, 132, 132)
                } else {
                    rgb(170, 176, 190)
                };
                c.rect(22, y, r.range(40, 300), 5, color);
            }
            c.image()
        }
        _ => {
            // Error dialog on a desktop
            let mut c = Canvas::new(w, h, rgb(0, 0, 0));
            c.vgrad(rgb(38, 48, 68), rgb(52, 46, 64));
            c.rect(92, 50, 200, 116, rgb(250, 250, 252));
            c.rect(92, 50, 200, 22, rgb(190, 132, 132));
            c.rect(108, 86, 160, 6, rgb(120, 124, 140));
            c.rect(108, 100, 120, 6, rgb(160, 164, 178));
            c.rect(212, 136, 64, 18, rgb(120, 150, 190));
            c.image()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn civil_dates() {
        assert_eq!(super::civil_date(0), "1970-01-01");
        assert_eq!(super::civil_date(1_733_356_800), "2024-12-05");
    }
}
