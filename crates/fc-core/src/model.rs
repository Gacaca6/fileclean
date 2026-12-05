use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

/// What kind of clutter a candidate is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Installer,
    Screenshot,
    BuildArtifact,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Installer, Kind::Screenshot, Kind::BuildArtifact];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Installer => "Installers",
            Kind::Screenshot => "Screenshots",
            Kind::BuildArtifact => "Build artifacts",
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Kind::Installer => "installer",
            Kind::Screenshot => "screenshot",
            Kind::BuildArtifact => "build artifact",
        }
    }
}

/// Whether the app an installer sets up is already on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStatus {
    InstalledAlready,
    NotInstalled,
}

/// A file or folder the scanner thinks might be clutter, with the evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub path: PathBuf,
    pub kind: Kind,
    pub is_dir: bool,
    pub size: u64,
    pub created: SystemTime,
    /// For build artifacts this is the owning project's last activity.
    pub modified: SystemTime,
    pub accessed: Option<SystemTime>,
    /// 0.0 – 1.0: how sure the classifier is.
    pub confidence: f32,
    /// Human-readable reasons, shown in the UI.
    pub reasons: Vec<String>,
    /// Product name for installers, project name for artifacts.
    pub title: Option<String>,
    pub install_status: Option<InstallStatus>,
    pub dimensions: Option<(u32, u32)>,
    /// OneDrive (or similar) placeholder: contents were not read.
    pub cloud_only: bool,
}

impl Candidate {
    /// Age in days, measured from the earlier of created/modified
    /// (copying a file resets its creation time).
    pub fn age_days(&self, now: SystemTime) -> f64 {
        let t = self.created.min(self.modified);
        now.duration_since(t)
            .map(|d| d.as_secs_f64() / 86_400.0)
            .unwrap_or(0.0)
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    pub fn display_title(&self) -> String {
        self.title.clone().unwrap_or_else(|| self.file_name())
    }
}
