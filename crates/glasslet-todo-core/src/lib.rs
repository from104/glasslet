//! Glasslet Todo core: lists of tasks with dues, reminders and repeats,
//! quick add, the five views, search, the trash, conflict copies, and the
//! reminders Clock rings. No UI; the app, `glasslet-cli todo`, Day and
//! Clock share it. It does not depend on glasslet-day-core.
//!
//! See docs/TODO-DESIGN.md and docs/DAY-TODO-CONTRACT.md (§10 first).

pub mod acks;
pub mod due;
pub mod extra;
pub mod merge;
pub mod model;
pub mod ops;
pub mod order;
pub mod quick;
pub mod reminders;
pub mod repeat;
pub mod search;
pub mod share;
pub mod store;
pub mod sync;
pub mod ticks;
pub mod time;
pub mod tree;
pub mod views;

#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tree_tests;

pub use due::DueItem;
pub use model::{Link, List, Remind, Repeat, RepeatFrom, Task};
pub use ops::{Change, Expect, NewTask, Place};
pub use store::{At, Roots, Store, WriteError};
pub use time::{Due, Zone};
pub use tree::{Sort, TreeRow};
pub use views::{Group, Head, Row, View};
