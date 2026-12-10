//! Google access shared by the Suite's apps (Day's calendar sync, Memo's
//! Drive sync): a small HTTPS transport, OAuth 2.0 for installed apps, and
//! Drive's app data folder. UI-free.

pub mod drive;
pub mod hash;
pub mod http;
pub mod oauth;
pub mod page;
