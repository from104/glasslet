//! Google Tasks mirror (TODO-SYNC-DESIGN §12, phase 3): open tasks and
//! the last week's finished ones also shown in Google Tasks, two-way.
//! Drive stays the source; Tasks is a window that holds less (no tags,
//! stars, repeat rules, reminders or due times).

pub mod api;
#[cfg(test)]
pub(crate) mod fake;
pub mod gstate;
pub mod mirror;
pub mod pairs;
pub mod service;

pub use api::{Google, SCOPE, TasksApi};
pub use mirror::{Opts, Report};

#[cfg(test)]
mod tests;
