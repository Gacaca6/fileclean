//! The filtering policy: a pure function from a candidate to a decision.

use crate::model::{Candidate, InstallStatus, Kind};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub screenshot_min_age_days: u32,
    pub screenshot_min_confidence: f32,
    pub installer_min_age_days: u32,
    /// Installers for apps that are *not* installed are only suggested after this long.
    pub installer_unused_age_days: u32,
    pub artifact_min_idle_days: u32,
    /// If last-access tracking works, files opened this recently are never pre-selected.
    pub recent_open_days: u32,
    /// Case-insensitive substrings; any path containing one is ignored.
    pub exclude: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            screenshot_min_age_days: 14,
            screenshot_min_confidence: 0.6,
            installer_min_age_days: 3,
            installer_unused_age_days: 60,
            artifact_min_idle_days: 30,
            recent_open_days: 7,
            exclude: Vec::new(),
        }
    }
}

/// What the UI should do with a candidate.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "decision", content = "why", rename_all = "snake_case")]
pub enum Decision {
    /// Shown and pre-selected.
    Recommend(String),
    /// Shown, not pre-selected.
    Review(String),
    /// Not shown.
    Hide(String),
}

impl Decision {
    pub fn is_recommended(&self) -> bool {
        matches!(self, Decision::Recommend(_))
    }
    pub fn is_visible(&self) -> bool {
        !matches!(self, Decision::Hide(_))
    }
    pub fn why(&self) -> &str {
        match self {
            Decision::Recommend(s) | Decision::Review(s) | Decision::Hide(s) => s,
        }
    }
}

pub fn decide(c: &Candidate, p: &Policy, now: SystemTime, last_access_reliable: bool) -> Decision {
    let path_l = c.path.to_string_lossy().to_lowercase();
    if p.exclude
        .iter()
        .any(|x| !x.trim().is_empty() && path_l.contains(&x.trim().to_lowercase()))
    {
        return Decision::Hide("Excluded by your settings".into());
    }
    let age = c.age_days(now);

    let decision = match c.kind {
        Kind::Screenshot => {
            if c.confidence < 0.3 {
                Decision::Hide("Not confident it is a screenshot".into())
            } else if age < p.screenshot_min_age_days as f64 {
                Decision::Hide(format!("Newer than {} days", p.screenshot_min_age_days))
            } else if c.confidence >= p.screenshot_min_confidence {
                Decision::Recommend(format!(
                    "Screenshot older than {} days",
                    p.screenshot_min_age_days
                ))
            } else {
                Decision::Review("Might be a screenshot — check it".into())
            }
        }
        Kind::Installer => {
            if age < p.installer_min_age_days as f64 {
                Decision::Hide(format!(
                    "Downloaded in the last {} days",
                    p.installer_min_age_days
                ))
            } else if c.install_status == Some(InstallStatus::InstalledAlready) {
                Decision::Recommend("The app is already installed".into())
            } else if age >= p.installer_unused_age_days as f64 {
                Decision::Review(format!(
                    "Not installed, and untouched for {}+ days",
                    p.installer_unused_age_days
                ))
            } else {
                Decision::Hide("Not installed yet — you may still need it".into())
            }
        }
        Kind::BuildArtifact => {
            if age >= p.artifact_min_idle_days as f64 {
                Decision::Recommend(format!(
                    "Project idle for {}+ days — rebuilds on demand",
                    p.artifact_min_idle_days
                ))
            } else {
                Decision::Review("Project was active recently".into())
            }
        }
    };

    if let (Decision::Recommend(_), true, false, Some(acc)) =
        (&decision, last_access_reliable, c.is_dir, c.accessed)
    {
        let since = now
            .duration_since(acc)
            .map(|d| d.as_secs_f64() / 86_400.0)
            .unwrap_or(0.0);
        if since < p.recent_open_days as f64 {
            return Decision::Review(format!("Opened in the last {} days", p.recent_open_days));
        }
    }
    decision
}
