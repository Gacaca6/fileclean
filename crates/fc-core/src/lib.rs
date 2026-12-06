//! FileClean core library.
//!
//! The pipeline is: [`scan`] walks the chosen folders and produces
//! [`Candidate`]s, [`policy::decide`] says which ones are worth removing, the UI
//! builds an [`actions::ExecutionPlan`] from what the user ticked, and only a
//! [`actions::ConfirmedPlan`] can be executed.
//!
//! Nothing in this crate deletes or moves a file except [`actions::execute`].

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod actions;
pub mod classify;
pub mod devcache;
pub mod installed;
pub mod journal;
pub mod model;
pub mod policy;
pub mod projects;
pub mod safety;
pub mod scan;
pub mod settings;
pub mod space;
pub mod sys;
pub mod util;

pub use actions::{
    execute, ActionKind, ConfirmedPlan, DeleteMode, ExecutionPlan, Outcome, PlannedAction,
    UserConfirmation,
};
pub use devcache::{find_caches, CacheGroup, CacheItem, CacheSafety, DevCache};
pub use installed::{InstalledApp, InstalledApps};
pub use journal::{Journal, JournalEntry};
pub use model::{Candidate, InstallStatus, Kind};
pub use policy::{decide, Decision, Policy};
pub use projects::{find_sprawl, Project, SprawlGroup};
pub use safety::Guard;
pub use scan::{scan, ScanEvent, ScanOptions, ScanReport, ScanStats};
pub use settings::Settings;
pub use space::{scan_space, SpaceNode, SpaceOptions, SpaceProgress, SpaceScan};
