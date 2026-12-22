//! Day's view of Glasslet Todo (DAY-TODO-CONTRACT §3, §10.1, §10.3):
//! Copied from glasslet-cli/src/todo_source.rs (keep the two the same).
//! [`TodoCore`] implements `glasslet_day_core::todo::TodoSource` over
//! glasslet-todo-core. Day's core does not depend on Todo's, so the adapter
//! lives with the caller (the orphan rule); it uses nothing of the CLI, so
//! the Day app can copy this file as it is.
//!
//! Every call reads Todo's files afresh (a [`Store`] per call): the trait
//! takes `&self`, and a fresh read is what the contract asks of a write
//! anyway. The caller must not hold Day's lock while calling the writing
//! methods (§10.1: one lock at a time).

use std::path::Path;

use glasslet_cal_core::Date;
use glasslet_day_core::todo::{DueItem, TodoSource};
use glasslet_todo_core::store::At;
use glasslet_todo_core::{Due, Expect, Link, NewTask, Roots, Store};

pub struct TodoCore {
    roots: Option<Roots>,
    /// The default list's name if a create makes it ("할일" / "Tasks").
    default_name: String,
}

impl TodoCore {
    /// The same folders as `glasslet-cli todo` with these options
    /// (`GLASSLET_TODO_DIR`, `--data-dir`, `--config-dir`, the `data_dir` setting).
    pub fn new(config_dir: Option<&Path>, data_dir: Option<&Path>, lang: &str) -> TodoCore {
        TodoCore {
            roots: Roots::resolve_with(config_dir, data_dir),
            default_name: if lang == "ko" { "할일" } else { "Tasks" }.into(),
        }
    }

    /// Exactly these folders (tests, a scratch run).
    #[cfg(test)]
    pub fn with_roots(roots: Roots) -> TodoCore {
        TodoCore {
            roots: Some(roots),
            default_name: "할일".into(),
        }
    }

    fn store(&self) -> Option<Store> {
        let roots = self.roots.clone()?;
        let mut s = Store::load(roots);
        s.default_name.clone_from(&self.default_name);
        Some(s)
    }

    fn now() -> i64 {
        glasslet_shell::time::now_ms()
    }
}

/// The full due of `expect_due` for task `id` (`<id>[@occ]` allowed):
/// for finishing, the open occurrence's due when its date is `expect_due`;
/// for opening again, the finished task's due, or the repeat's finished
/// occurrence (history row) on that date.
fn expect_for(s: &Store, id: &str, expect_due: Option<Date>, done: bool) -> Result<Expect, String> {
    let (li, at) = s.find(id).ok_or_else(|| format!("no task {id}"))?;
    let t = s.task(li, at).ok_or_else(|| format!("no task {id}"))?;
    let matches = |d: Option<Due>| match (expect_due, d) {
        (None, None) => true,
        (Some(e), Some(d)) => d.date == e,
        _ => false,
    };
    if done || t.done {
        return if matches(t.due) {
            Ok(Expect::Due(t.due))
        } else {
            Err(format!(
                "{id}: the open occurrence is not due on {}",
                expect_due.map_or("(no date)".into(), |d| d.to_string())
            ))
        };
    }
    // Opening again a repeat's finished occurrence: its history row.
    let prefix = format!("{id}@");
    let hist = s.lists[li].done.iter().flat_map(|d| d.data.history.iter());
    let occ = hist
        .filter(|h| h.id.starts_with(&prefix))
        .filter_map(|h| h.split().1)
        .find(|d| matches(Some(*d)));
    match (occ, at) {
        (Some(d), At::Open(_)) => Ok(Expect::Due(Some(d))),
        _ => Err(format!(
            "{id}: no finished occurrence on {}",
            expect_due.map_or("(no date)".into(), |d| d.to_string())
        )),
    }
}

impl TodoSource for TodoCore {
    fn due_between(&self, from: Date, to: Date) -> Vec<DueItem> {
        if !self.available() {
            return Vec::new();
        }
        let Some(mut s) = self.store() else {
            return Vec::new();
        };
        // Finished tasks older than a week are in `.done.json`: read them so
        // a past period shows what was done then.
        s.load_done();
        s.due_between(from, to)
            .into_iter()
            .map(|t| DueItem {
                id: t.id,
                title: t.title,
                due: t.due,
                time: t.time,
                done: t.done,
                list: t.list,
                tint: t.tint,
                star: t.star,
                recurring: t.recurring,
            })
            .collect()
    }

    fn set_done(&self, id: &str, expect_due: Option<Date>, done: bool) -> Result<(), String> {
        let mut s = self.store().ok_or("no home folder")?;
        let full = s.resolve_loading(id).map_err(|e| e.to_string())?;
        s.load_done();
        let expect = expect_for(&s, &full, expect_due, done)?;
        let now = Self::now();
        let changed = if done {
            s.done(&full, expect, now)
        } else {
            s.undone(&full, expect, now)
        }
        .map_err(|e| e.to_string())?;
        if changed {
            Ok(())
        } else {
            Err(format!(
                "{full}: nothing to change (already {})",
                if done { "finished" } else { "open" }
            ))
        }
    }

    fn create(
        &self,
        title: &str,
        due: Date,
        time: Option<(u8, u8)>,
        link: &str,
    ) -> Result<String, String> {
        let mut s = self.store().ok_or("no home folder")?;
        let link = Link::from_uri(link).ok_or_else(|| format!("not a link: {link}"))?;
        let new = NewTask {
            title: title.to_string(),
            due: Some(Due { date: due, time }),
            links: vec![link],
            ..NewTask::default()
        };
        s.create(None, new, Self::now()).map_err(|e| e.to_string())
    }

    fn links_to(&self, day_id: &str) -> Vec<String> {
        if !self.available() {
            return Vec::new();
        }
        let Some(mut s) = self.store() else {
            return Vec::new();
        };
        s.load_done();
        s.links_to("day", day_id)
    }

    fn available(&self) -> bool {
        self.roots.as_ref().is_some_and(|r| r.todo.is_dir())
    }
}

/// Repeats: the tests of glasslet-cli's copy.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_list_and_finish_by_date() {
        let root = std::env::temp_dir().join(format!("glasslet-day-due-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let src = TodoCore::with_roots(Roots::under(&root));
        let day = Date::parse("2030-01-10").unwrap();
        let other = Date::parse("2030-01-11").unwrap();
        let due = || src.due_between(day, day);
        assert!(!src.available() && due().is_empty());
        let link = "glasslet:day/EV1@2030-01-10T15:00";
        let id = src.create("회의 준비", day, Some((15, 0)), link).unwrap();
        assert!(src.available());
        assert_eq!(due().len(), 1);
        assert_eq!((&due()[0].id, due()[0].time), (&id, Some((15, 0))));
        assert_eq!(src.links_to("EV1"), [id.as_str()]);
        // Another date: nothing is written.
        assert!(src.set_done(&id, Some(other), true).is_err());
        assert!(!due()[0].done);
        src.set_done(&id[..16], Some(day), true).unwrap();
        assert!(due()[0].done);
        assert!(src.set_done(&id, Some(day), true).is_err(), "twice");
        src.set_done(&id, Some(day), false).unwrap();
        assert!(!due()[0].done);
        let _ = std::fs::remove_dir_all(&root);
    }
}

thread_local! {
    static LAST_STAMP: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Whether Todo's list files changed since the last call (Day app only:
/// the 1 s watch also covers Todo's folder, so a task finished in Todo,
/// Clock or the CLI shows here, CONTRACT §10.1). The first call says no.
pub fn todo_changed() -> bool {
    use std::hash::{Hash, Hasher};
    let Some(roots) = Roots::resolve_with(None, None) else {
        return false;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Ok(rd) = std::fs::read_dir(roots.todo.join("lists")) {
        let mut v: Vec<_> = rd
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((e.file_name(), m.len(), m.modified().ok()))
            })
            .collect();
        v.sort();
        v.hash(&mut h);
    }
    let stamp = h.finish() | 1;
    LAST_STAMP.with(|c| {
        let old = c.replace(stamp);
        old != 0 && old != stamp
    })
}
