//! User settings, stored as TOML in the config folder.

use crate::actions::DeleteMode;
use crate::policy::Policy;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub roots: Vec<PathBuf>,
    pub delete_mode: DeleteMode,
    pub scan_build_artifacts: bool,
    pub policy: Policy,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            roots: crate::sys::default_roots(),
            delete_mode: DeleteMode::RecycleBin,
            scan_build_artifacts: true,
            policy: Policy::default(),
        }
    }
}

impl Settings {
    /// `%APPDATA%\FileClean\config\settings.toml` on Windows.
    pub fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("dev", "FileClean", "FileClean")
            .map(|d| d.config_dir().join("settings.toml"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = Self::path() else {
            return Ok(());
        };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(p, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        let s = Settings {
            roots: vec![PathBuf::from("C:/x"), PathBuf::from("D:/dev")],
            delete_mode: DeleteMode::Permanent,
            scan_build_artifacts: true,
            policy: Policy {
                exclude: vec!["keep".into()],
                ..Policy::default()
            },
        };
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = toml::from_str("scan_build_artifacts = false").unwrap();
        assert!(!s.scan_build_artifacts);
        assert_eq!(s.policy, Policy::default());
    }
}
