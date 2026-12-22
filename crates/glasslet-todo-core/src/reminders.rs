//! Todo's reminders for Clock: `<data>/reminders/todo.json` (CONTRACT §5,
//! §10.2; TODO-DESIGN §9.2).
//!
//! One writer, [`sync`]: after every write (inside the lock, from the
//! store), and by Clock after the final ack of a Todo reminder and once a
//! day. It writes, for each task with a due and a reminder:
//! - the reminder of its **open occurrence** while it is still ahead, and
//! - a **past** one already in the file, while it is within 24 hours, the
//!   occurrence is still open (not finished, not deleted) and its reminder
//!   is the same. Acks are not read. A reminder whose time passed before
//!   it was ever written is not written (Clock would report it missed).
//!
//! Item: `{"id":"<id>@<occ>#<remind>","at":…,"title":…,
//! "open":{"app":"todo","id":"<id>@<occ>"},"actions":["done","open"]}`,
//! no `rrule`. `at` is the floating due + the reminder in the zone of the
//! moment. Sorted; written only when the text changes.

use std::fs;
use std::io;

use glasslet_shell::paths::DirLock;
use glasslet_shell::reminders::{self, Item, Open};

use crate::model::Task;
use crate::store::{DAY_MS, Roots, Store};
use crate::time::{Due, Zone};

const SOURCE: &str = "todo";

fn make(task: &Task, list: &str, due: Due, at: i64, zone: &Zone) -> Option<Item> {
    let remind = task.remind.as_ref()?;
    Some(Item {
        id: format!("{}#{}", task.occ_id(), remind.text()),
        at: zone.rfc3339(at),
        title: task.title.clone(),
        note: match due.time {
            Some((h, m)) if list.is_empty() => format!("{h:02}:{m:02}"),
            Some((h, m)) => format!("{h:02}:{m:02} · {list}"),
            None => list.to_string(),
        },
        open: Some(Open {
            app: SOURCE.into(),
            id: task.occ_id(),
        }),
        actions: vec!["done".into(), "open".into()],
        rrule: None,
        extra: serde_json::Map::default(),
    })
}

/// The open task an item id points at, still with the same reminder.
fn find<'a>(store: &'a Store, id: &str) -> Option<(&'a Task, &'a str, Due)> {
    let (base, rel) = id.rsplit_once('#')?;
    let (tid, occ) = glasslet_shell::id::split(base);
    let due = Due::parse(occ?)?;
    let (li, at) = store.find(tid)?;
    let t = store.task(li, at)?;
    let ok = matches!(at, crate::store::At::Open(_))
        && !t.done
        && t.due == Some(due)
        && t.remind.as_ref().is_some_and(|r| r.text() == rel);
    ok.then_some((t, store.lists[li].list.name.as_str(), due))
}

/// The items to write now, given the ones in the file.
#[must_use]
pub fn items(store: &Store, now: i64, previous: &[Item]) -> Vec<Item> {
    let z = &store.zone;
    let mut out: Vec<Item> = Vec::new();
    // Past ones already written, unchanged, within 24 hours.
    for p in previous {
        let Some(at) = p.at_ms() else { continue };
        if at > now || at <= now - DAY_MS {
            continue;
        }
        if let Some((t, list, due)) = find(store, &p.id)
            && t.remind.as_ref().is_some_and(|r| r.at(&due, z) == at)
            && let Some(mut it) = make(t, list, due, at, z)
        {
            it.at.clone_from(&p.at);
            out.push(it);
        }
    }
    // The open occurrence's reminder still ahead.
    for e in &store.lists {
        for t in &e.list.items {
            let (Some(due), Some(r)) = (t.due, t.remind.as_ref()) else {
                continue;
            };
            if t.done {
                continue;
            }
            let at = r.at(&due, z);
            if at > now
                && let Some(it) = make(t, &e.list.name, due, at, z)
                && !out.iter().any(|x| x.id == it.id)
            {
                out.push(it);
            }
        }
    }
    out.sort_by(|a, b| a.at_ms().cmp(&b.at_ms()).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Writes `todo.json` from `store` (the caller holds Todo's lock). Returns
/// whether the file changed.
pub(crate) fn sync_locked(store: &Store, now: i64) -> io::Result<bool> {
    let dir = &store.roots().reminders;
    let previous = reminders::read(dir, SOURCE).unwrap_or_default();
    let next = items(store, now, &previous);
    // Our own conflict copies are derived data: remove them.
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("todo")
                && crate::store::has_ext(&n, "json")
                && n != "todo.json"
                && crate::store::is_conflict_name(&n)
            {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let text = reminders::to_text(&next);
    let file = reminders::file(dir, SOURCE);
    if fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
        return Ok(false);
    }
    if next.is_empty() && !file.exists() {
        return Ok(false);
    }
    reminders::save(dir, SOURCE, &next)?;
    Ok(true)
}

/// Reads Todo's data and writes `todo.json` (Clock, the app at start, the CLI),
/// in the system zone.
///
/// # Errors
///
/// When the data folder cannot be read or written, or stays busy.
pub fn sync(roots: &Roots, now: i64) -> io::Result<bool> {
    sync_in(roots, now, Zone::system())
}

/// [`sync`] in a given zone (tests).
///
/// # Errors
///
/// When the data folder cannot be read or written, or stays busy.
pub fn sync_in(roots: &Roots, now: i64, zone: Zone) -> io::Result<bool> {
    // Short wait: Clock calls this on its own beat and tries again later.
    let _l = DirLock::try_acquire_for(&roots.state, std::time::Duration::from_millis(400))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Todo's data is busy"))?;
    let mut store = Store::load(roots.clone());
    store.zone = zone;
    sync_locked(&store, now)
}
