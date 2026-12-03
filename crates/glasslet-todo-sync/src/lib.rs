//! Glasslet Todo sync (docs/TODO-SYNC-DESIGN.md): two-way with Google
//! Drive's app data folder, merged task by task with
//! `glasslet_todo_core::merge`, never losing a task. UI-free: the app,
//! `glasslet-cli todo sync` and `glasslet-cli sync` share [`service`].
//!
//! Locks: the Suite's sync lock keeps two sync runs apart; Todo's own lock
//! is held only while this PC's files are read or written, never while
//! Drive is asked anything.

pub mod backup;
pub mod engine;
pub mod gtasks;
pub mod service;
pub mod state;

pub use engine::{Opts, Report};
pub use state::State;

pub use glasslet_drive;
pub use glasslet_google;

#[cfg(test)]
mod tests;
