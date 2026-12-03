//! Glasslet Memo sync (docs/MEMO-SYNC-DESIGN.md): two-way with Google
//! Drive's app data folder, never losing a memo; and moving the data
//! folder into a folder another program syncs. UI-free: the app and
//! `glasslet-cli memo sync` both use [`service`].

pub mod engine;
pub mod local;
pub use glasslet_drive::remote;
pub mod service;
pub mod state;

pub use engine::{Opts, Report};
pub use state::State;

#[cfg(test)]
mod tests;
pub use glasslet_drive;
pub use glasslet_google;
