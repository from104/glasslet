//! The Suite's Google Drive sync base (SUITE-SYNC-DESIGN §2, §9): one
//! sign-in for every app (keychain `glasslet` / `google-drive`, scopes
//! `drive.appdata` plus what an app adds, such as Todo's Google Tasks),
//! `<config>/sync.json` with what syncs, the sync lock, the [`Remote`]
//! trait every engine talks to, and a fake Drive for tests.
//!
//! Rule for every engine: the sync lock only keeps two sync runs apart. No
//! app save takes it; local files are written under the app's own short
//! write lock, network requests outside it.

pub mod account;
pub mod fake;
pub mod remote;

pub use account::{Config, Paths, Status, TodoSync};
pub use glasslet_google;
pub use remote::{RFile, Remote};

/// One part of `glasslet-cli sync` (memos, settings, Todo…): each app's
/// sync crate gives one, the CLI runs them in turn under one lock.
pub trait Part {
    /// Short name for reports ("memos", "settings", "todo").
    fn name(&self) -> &'static str;
    /// On in sync.json.
    fn on(&self, c: &Config) -> bool;
    /// Forget this part's last-sync state (signing out).
    fn clear(&self, _p: &Paths) {}
    /// Last sync and error, as JSON (`glasslet-cli sync status`).
    fn status(&self, _p: &Paths) -> serde_json::Value {
        serde_json::Value::Null
    }
    /// Sync now. `allow_deletes`: the user said go on past a safety stop.
    fn run(&self, p: &Paths, allow_deletes: bool) -> PartReport;
}

/// What a [`Part`] tells the CLI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartReport {
    /// One line for people.
    pub line: String,
    /// The same as JSON for agents.
    pub json: serde_json::Value,
    pub ok: bool,
    /// Stopped by a safety check the user may wave through.
    pub blocked: bool,
    /// The sign-in no longer works.
    pub auth: bool,
}
