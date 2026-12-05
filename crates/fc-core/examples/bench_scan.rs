//! Scan-speed benchmark: builds a synthetic tree of N files and times a scan.
//!
//! cargo run --release -p fc-core --example bench_scan -- 100000

use fc_core::{scan, InstalledApps, ScanOptions};
use std::fs;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(50_000);
    let tmp = std::env::temp_dir().join(format!("fileclean-bench-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);

    let t = Instant::now();
    let per_dir = 200;
    for i in 0..n {
        let dir = tmp.join(format!(
            "d{:03}/sub{:03}",
            i / (per_dir * 50),
            (i / per_dir) % 50
        ));
        if i % per_dir == 0 {
            fs::create_dir_all(&dir).expect("create dir");
        }
        let name = match i % 10 {
            0 => format!("Screenshot 2026-01-01 {i:06}.png"),
            1 => format!("setup-{i}.exe"),
            2 => format!("image ({i}).png"),
            _ => format!("file-{i}.txt"),
        };
        let mut f = fs::File::create(dir.join(name)).expect("create file");
        f.write_all(b"MZ benchmark").expect("write");
    }
    let build_s = t.elapsed().as_secs_f64();

    let cancel = AtomicBool::new(false);
    let apps = InstalledApps::default();
    // Warm-up pass (fills the OS cache), then the measured pass.
    let _ = scan(&ScanOptions::new(vec![tmp.clone()]), &apps, &cancel, |_| {});
    let t = Instant::now();
    let report = scan(&ScanOptions::new(vec![tmp.clone()]), &apps, &cancel, |_| {});
    let secs = t.elapsed().as_secs_f64();

    println!("files created     : {n} in {build_s:.1}s");
    println!("files scanned     : {}", report.stats.files);
    println!("folders scanned   : {}", report.stats.dirs);
    println!("candidates        : {}", report.candidates.len());
    println!("scan time (warm)  : {:.3}s", secs);
    println!(
        "throughput        : {:.0} files/s",
        report.stats.files as f64 / secs
    );
    let _ = fs::remove_dir_all(&tmp);
    assert_eq!(report.stats.files as usize, n, "every file must be visited");
}
