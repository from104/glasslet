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

#[cfg(test)]
mod tests {
    use super::*;
    use glasslet_cal_core::rule::Rule;
    use glasslet_todo_core::{Repeat, RepeatFrom};

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(name: &str) -> (Tmp, TodoCore) {
        let p = std::env::temp_dir().join(format!(
            "glasslet-cli-todo-source-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        (Tmp(p.clone()), TodoCore::with_roots(Roots::under(&p)))
    }

    #[test]
    fn create_list_and_finish_by_date() {
        let (_t, src) = tmp("plain");
        assert!(!src.available());
        assert_eq!(
            src.due_between(d("2030-01-01"), d("2030-12-31")),
            [] as [glasslet_day_core::todo::DueItem; 0]
        );
        let id = src
            .create(
                "회의 준비",
                d("2030-01-10"),
                Some((15, 0)),
                "glasslet:day/EV1@2030-01-10T15:00",
            )
            .unwrap();
        assert!(src.available());
        let due = src.due_between(d("2030-01-10"), d("2030-01-10"));
        assert_eq!(due.len(), 1);
        assert_eq!(
            (due[0].id.as_str(), due[0].time, due[0].done),
            (id.as_str(), Some((15, 0)), false)
        );
        assert_eq!(src.links_to("EV1"), vec![id.clone()]);
        // Another date: nothing is written.
        assert!(src.set_done(&id, Some(d("2030-01-11")), true).is_err());
        assert!(!src.due_between(d("2030-01-10"), d("2030-01-10"))[0].done);
        src.set_done(&id[..16], Some(d("2030-01-10")), true)
            .unwrap();
        assert!(src.due_between(d("2030-01-10"), d("2030-01-10"))[0].done);
        assert!(
            src.set_done(&id, Some(d("2030-01-10")), true).is_err(),
            "twice is no change"
        );
        src.set_done(&id, Some(d("2030-01-10")), false).unwrap();
        assert!(!src.due_between(d("2030-01-10"), d("2030-01-10"))[0].done);
    }

    #[test]
    fn a_repeat_finishes_and_reopens_one_occurrence() {
        let (t, src) = tmp("repeat");
        let mut s = Store::load(Roots::under(&t.0));
        let rule = Rule::weekly(&[0]);
        let new = NewTask {
            title: "주간 보고".into(),
            due: Some(Due::at(d("2030-01-07"), 10, 0)),
            repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
            ..NewTask::default()
        };
        let id = s.create(None, new, glasslet_shell::time::now_ms()).unwrap();
        src.set_done(&id, Some(d("2030-01-07")), true).unwrap();
        let open = src.due_between(d("2030-01-01"), d("2030-01-31"));
        assert_eq!(open.len(), 1, "the open occurrence only");
        assert_eq!(open[0].due, d("2030-01-14"));
        // The finished occurrence opens again by its date; another date does nothing.
        assert!(src.set_done(&id, Some(d("2030-01-21")), false).is_err());
        src.set_done(&id, Some(d("2030-01-07")), false).unwrap();
        assert_eq!(
            src.due_between(d("2030-01-01"), d("2030-01-31"))[0].due,
            d("2030-01-07")
        );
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
