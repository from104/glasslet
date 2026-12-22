//! Dues for Day and Clock (CONTRACT §3, §10.6), and links (§2, §10.5).

use std::collections::BTreeMap;

use glasslet_cal_core::Date;
use serde_json::{Value, json};

use crate::model::{Link, Task};
use crate::store::{Key, Store, WriteError};

/// A due task as Day and Clock show it (the shape of Day's `todo::DueItem`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueItem {
    pub id: String,
    pub title: String,
    pub due: Date,
    /// A floating wall time.
    pub time: Option<(u8, u8)>,
    pub done: bool,
    /// `(id, name)` of the list.
    pub list: (String, String),
    pub tint: String,
    pub star: bool,
    pub recurring: bool,
}

impl Store {
    /// Tasks due from `from` to `to` (both days included), finished ones
    /// too; a repeat shows its open occurrence only. Finished tasks older
    /// than 7 days are included when `.done.json` files are loaded
    /// ([`Store::load_done`]).
    #[must_use]
    pub fn due_between(&self, from: Date, to: Date) -> Vec<DueItem> {
        let mut out: Vec<DueItem> = self
            .all_tasks()
            .filter_map(|(li, _, t)| {
                let d = t.due?;
                if d.date < from || d.date > to {
                    return None;
                }
                let l = &self.lists[li].list;
                Some(DueItem {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    due: d.date,
                    time: d.time,
                    done: t.done,
                    list: (l.id.clone(), l.name.clone()),
                    tint: glasslet_shell::tint::canonical(&l.tint)
                        .unwrap_or("forest")
                        .to_string(),
                    star: t.star,
                    recurring: t.recurring(),
                })
            })
            .collect();
        out.sort_by(|a, b| {
            (a.due, a.time.is_some(), a.time, !a.star, &a.id).cmp(&(
                b.due,
                b.time.is_some(),
                b.time,
                !b.star,
                &b.id,
            ))
        });
        out
    }

    /// Tasks that link to `app/id` (also to an occurrence `id@…` of it), over
    /// what is loaded: open and recent tasks, and `.done.json` when loaded.
    #[must_use]
    pub fn links_to(&self, app: &str, id: &str) -> Vec<String> {
        // `@` starts an occurrence only before a date (CONTRACT §2): `ev1`
        // is not `ev1@google.com`.
        let mut out: Vec<String> = self
            .all_tasks()
            .filter(|(_, _, t)| {
                t.links.iter().any(|l| {
                    l.app == app && (l.id == id || glasslet_shell::id::split(&l.id).0 == id)
                })
            })
            .map(|(_, _, t)| t.id.clone())
            .collect();
        out.dedup();
        out
    }

    /// A memo was renamed or moved (`old` → `new`; a folder moves what is
    /// under it): its links follow. Returns how many tasks changed.
    ///
    /// # Errors
    ///
    /// `WriteError` when a task cannot be read or written.
    pub fn relink(&mut self, old: &str, new: &str, now: i64) -> Result<usize, WriteError> {
        self.load_done();
        let (old, new) = (old.to_string(), new.to_string());
        self.write(now, &[], |s, tx| {
            s.load_done();
            let stamp = s.zone.rfc3339(now);
            let under = format!("{}/", old.trim_end_matches('/'));
            let mut n = 0;
            for e in &mut s.lists {
                // A newer format is never written (the others still follow).
                if e.read_only() {
                    continue;
                }
                let lid = e.list.id.clone();
                let fix = |t: &mut Task| {
                    let mut hit = false;
                    for l in t.links.iter_mut().filter(|l| l.app == "memo") {
                        if l.id == old {
                            l.id.clone_from(&new);
                            hit = true;
                        } else if let Some(rest) = l.id.strip_prefix(&under) {
                            l.id = format!("{}/{rest}", new.trim_end_matches('/'));
                            hit = true;
                        }
                    }
                    if hit {
                        t.updated.clone_from(&stamp);
                    }
                    hit
                };
                let a = e.list.items.iter_mut().map(fix).filter(|h| *h).count();
                let b = e.done.as_mut().filter(|d| !d.bad).map_or(0, |d| {
                    d.data.items.iter_mut().map(fix).filter(|h| *h).count()
                });
                if a > 0 {
                    tx.touch(Key::List(lid.clone()));
                }
                if b > 0 {
                    tx.touch(Key::Done(lid));
                }
                n += a + b;
            }
            Ok(n)
        })
    }
}

/// For `--json` (TODO-DESIGN §14): one task with its list, due (local
/// offset, `tz: null`), next reminder and URI.
#[must_use]
pub fn task_json(store: &Store, task: &Task) -> Value {
    let zone = &store.zone;
    let list = store.list_of(&task.id);
    let mut json_task = task.to_json();
    json_task["due"] = task.due.map_or(Value::Null, |d| d.json(zone));
    json_task["tz"] = Value::Null;
    json_task["list"] = list.map_or(Value::Null, |l| json!({"id": l.id, "name": l.name}));
    json_task["tint"] = json!(
        list.and_then(|l| glasslet_shell::tint::canonical(&l.tint))
            .unwrap_or("forest")
    );
    json_task["recurring"] = json!(task.recurring());
    json_task["remind_at"] = match (task.due, &task.remind) {
        (Some(d), Some(r)) if !task.done => json!(zone.rfc3339(r.at(&d, zone))),
        _ => Value::Null,
    };
    json_task["uri"] = json!(Link::new("todo", &task.id).uri());
    json_task
}

/// Counts for the side bar: open tasks per list id.
#[must_use]
pub fn open_counts(store: &Store) -> BTreeMap<String, usize> {
    store
        .lists
        .iter()
        .map(|e| {
            (
                e.list.id.clone(),
                e.list.items.iter().filter(|t| !t.done).count(),
            )
        })
        .collect()
}
