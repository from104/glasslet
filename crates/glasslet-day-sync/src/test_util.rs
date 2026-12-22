//! Shared by the tests: an account, and a store in a temp folder that syncs it.

use std::path::PathBuf;

use glasslet_day_core::store::{Roots, Store};
use glasslet_day_core::{Event, Moment, Zone};

use crate::account::{Account, Kind, State};
use crate::engine::{Report, sync_account};
use crate::remote::Remote;

pub fn account(id: &str, kind: Kind) -> Account {
    Account {
        id: id.into(),
        kind,
        name: id.into(),
        url: String::new(),
        user: String::new(),
        calendars: vec![],
        on: true,
        ignored: vec![],
        email: String::new(),
        suite: String::new(),
    }
}

/// A one-day event with no UID yet.
pub fn all_day(title: &str, date: &str) -> Event {
    let d = glasslet_cal_core::Date::parse(date).unwrap();
    let (start, end) = (Moment::Day(d), Moment::Day(d.add_days(1)));
    Event::new("", title, start, end, Zone::Floating)
}

/// This side of a sync: a scratch store, removed at the end.
pub struct Here {
    pub base: PathBuf,
    pub store: Store,
    pub acc: Account,
    pub state: State,
}

impl Here {
    pub fn new(kind: Kind) -> Here {
        let name = format!("glasslet-sync-{}", glasslet_shell::id::new());
        let base = std::env::temp_dir().join(name);
        Here {
            store: Store::load(Roots::under(&base)),
            base,
            acc: account("a", kind),
            state: State::default(),
        }
    }

    pub fn sync(&mut self, srv: &mut dyn Remote) -> Report {
        sync_account(&mut self.store, &mut self.acc, srv, &mut self.state, 0)
    }

    /// The local calendar linked to `remote`.
    pub fn local(&self, remote: &str) -> String {
        let mut links = self.acc.calendars.iter();
        links.find(|l| l.remote == remote).unwrap().local.clone()
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}
