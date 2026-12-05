//! Property tests: no matter the inputs, the policy never pre-selects
//! something younger than the configured minimum age.

use fc_core::*;
use proptest::prelude::*;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

fn candidate(kind: Kind, age_days: f64, confidence: f32, installed: bool) -> Candidate {
    let now = SystemTime::now();
    let t = now - Duration::from_secs_f64(age_days * 86_400.0);
    Candidate {
        path: PathBuf::from("C:/Users/x/Downloads/f"),
        kind,
        is_dir: kind == Kind::BuildArtifact,
        size: 1,
        created: t,
        modified: t,
        accessed: None,
        confidence,
        reasons: vec![],
        title: None,
        install_status: Some(if installed {
            InstallStatus::InstalledAlready
        } else {
            InstallStatus::NotInstalled
        }),
        dimensions: None,
        cloud_only: false,
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Installer),
        Just(Kind::Screenshot),
        Just(Kind::BuildArtifact)
    ]
}

proptest! {
    #[test]
    fn never_recommends_young_files(
        k in kind(),
        age in 0.0f64..400.0,
        conf in 0.0f32..1.0,
        installed in any::<bool>(),
        min_shot in 0u32..60,
        min_inst in 0u32..60,
        min_art in 0u32..120,
    ) {
        let p = Policy {
            screenshot_min_age_days: min_shot,
            installer_min_age_days: min_inst,
            artifact_min_idle_days: min_art,
            ..Policy::default()
        };
        let c = candidate(k, age, conf, installed);
        let d = decide(&c, &p, SystemTime::now(), false);
        if d.is_recommended() {
            let min = match k {
                Kind::Screenshot => min_shot,
                Kind::Installer => min_inst,
                Kind::BuildArtifact => min_art,
            } as f64;
            // Small tolerance: `now` is sampled twice.
            prop_assert!(age + 0.001 >= min, "{k:?} aged {age} recommended with min {min}");
        }
        if k == Kind::Screenshot && d.is_recommended() {
            prop_assert!(conf >= p.screenshot_min_confidence);
        }
        if k == Kind::Installer && d.is_recommended() {
            prop_assert!(installed);
        }
    }

    #[test]
    fn exclusions_always_win(k in kind(), age in 0.0f64..400.0) {
        let p = Policy { exclude: vec!["downloads".into()], ..Policy::default() };
        let d = decide(&candidate(k, age, 1.0, true), &p, SystemTime::now(), false);
        prop_assert!(!d.is_visible());
    }
}
