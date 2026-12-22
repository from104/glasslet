//! Glasslet Day's cloud sync (DAY-DESIGN §31): Google Calendar API and
//! CalDAV, accounts with secrets in the OS keychain, and a two-way engine
//! that keeps both sides. UI-free; the app and `glasslet-cli day` use it.

pub mod account;
pub mod caldav;
pub mod engine;
pub mod google;
pub use glasslet_google;
pub use glasslet_google::http;
pub mod remote;
pub mod service;
#[cfg(test)]
mod test_util;

pub use account::{Account, Accounts, Kind, State};
pub use engine::{Report, sync_account};
