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
#[cfg(test)]
mod test_util;
pub mod time;
pub mod todo;

/// The keys `glasslet-cli day ui KEY` may send to the window (no trash, no
/// quit): one list for the CLI's check and the window's (GCAL-PARITY B).
pub const UI_KEYS: [&str; 31] = [
    "z",
    "backspace",
    "d",
    "w",
    "m",
    "x",
    "a",
    "t",
    "j",
    "n",
    "k",
    "p",
    "c",
    "q",
    "b",
    "i",
    "l",
    "h",
    "r",
    "s",
    "g",
    "?",
    "+",
    "-",
    "=",
    "help",
    "settings",
    "sync",
    "search",
    "drag-cancel",
    "unselect",
];

pub use event::{Event, Moment, Remind};
pub use expand::Occurrence;
pub use store::{Calendar, Change, Roots, Scope, Store, WriteError};
pub use time::{Wall, Zone};
