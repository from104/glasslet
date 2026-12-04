//! A phone build has no installer to update (new versions come as APKs):
//! update.rs's calls, doing nothing.
use crate::Shared;

#[derive(Default)]
pub struct Upd {}

pub fn beat(_app: &Shared) {}
pub fn check(_app: &Shared, _manual: bool) {}
pub fn decline(_app: &Shared) {}
pub fn accept(_app: &Shared) {}
