//! Glasslet Day core: calendars as folders of .ics files (vdir), repeats
//! with exceptions, quick add, the trash, conflict copies, and the
//! reminders Clock rings. No UI; the app and `glasslet-cli day` share it.
//!
//! See docs/DAY-DESIGN.md and docs/DAY-TODO-CONTRACT.md.

pub mod drag;
pub mod event;
pub mod expand;
pub mod ics;
pub mod import;
pub mod quick;
pub mod reminders;
pub mod store;
pub mod time;
pub mod todo;

pub use event::{Event, Moment, Remind};
pub use expand::Occurrence;
pub use store::{Calendar, Change, Roots, Scope, Store, WriteError};
pub use time::{Wall, Zone};
