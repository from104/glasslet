//! Shared by the tests: moments from text, events, and a scratch store.

use crate::store::{Change, Roots, Store};
use crate::{Event, Moment, Zone};

/// `2026-12-03T15:00`, or a day: `2026-12-03`.
pub fn m(s: &str) -> Moment {
    Moment::parse_rid(s).unwrap()
}

pub fn seoul() -> Zone {
    Zone::Named("Asia/Seoul".into())
}

pub fn event(title: &str, start: &str, end: &str, zone: Zone) -> Event {
    Event::new("", title, m(start), m(end), zone)
}

pub fn new_title(t: &str) -> Change {
    Change {
        title: Some(t.into()),
        ..Change::default()
    }
}

pub fn new_start(s: &str) -> Change {
    Change {
        start: Some(m(s)),
        ..Change::default()
    }
}

/// A store with one calendar in a temp folder, removed at the end.
pub struct Scratch {
    base: std::path::PathBuf,
    pub roots: Roots,
    pub s: Store,
    pub cal: String,
}

impl Scratch {
    pub fn new() -> Scratch {
        let name = format!("glasslet-day-test-{}", glasslet_shell::id::new());
        let base = std::env::temp_dir().join(name);
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        Scratch {
            base,
            roots,
            s,
            cal,
        }
    }

    /// The same folder as another program reads it.
    pub fn again(&self) -> Store {
        Store::load(self.roots.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}
