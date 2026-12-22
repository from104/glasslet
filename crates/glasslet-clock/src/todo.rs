//! Clock's side of Glasslet Todo (DAY-TODO-CONTRACT §10.2, §10.3,
//! TODO-DESIGN §9.2), UI-free: Todo's reminders are written by Todo's core,
//! and "완료" on a ringing finishes the task through it. Clock holds no lock
//! of its own while calling it (§10.1).

use std::io;
use std::time::Duration;

use glasslet_todo_core::{Roots, Store, WriteError};

/// Clock's UI thread waits this long for Todo's lock and tries again on a
/// later beat (CONTRACT §10.2), never the 2 s other writers wait.
const LOCK_WAIT: Duration = Duration::from_millis(400);

/// A timer's "완료" that found Todo's lock busy is tried again this long.
const RETRY_MS: i64 = 10 * 60_000;

fn store(roots: &Roots) -> Store {
    Store::load(roots.clone()).with_lock_wait(LOCK_WAIT)
}

/// Todo's folders, only when Todo has data here (never makes them).
pub fn roots() -> Option<Roots> {
    Roots::resolve(None).filter(|r| r.todo.is_dir())
}

/// Applies this PC's `done` acks not applied yet (an older Clock, or a
/// "완료" whose direct write failed) when `acks`, then writes
/// `reminders/todo.json`. Returns whether the reminders changed.
pub fn sync(roots: &Roots, now: i64, acks: bool) -> io::Result<bool> {
    // The reminders are written even when the acks could not be applied
    // (a list from a newer Glasslet, a busy lock); the error still comes back.
    let applied = if acks {
        store(roots).apply_acks(now).map(|_| ())
    } else {
        Ok(())
    };
    let changed = glasslet_todo_core::reminders::sync(roots, now)?;
    applied.map_err(|e| io::Error::other(e.to_string()))?;
    Ok(changed)
}

/// "완료" on a Todo reminder or a focus timer: finishes `open_id`
/// (`<id>[@<occurrence>]`) when that occurrence is still open, and records
/// `ack_key` (a Todo reminder's ack; none for a timer) in the same write.
pub fn done(
    roots: &Roots,
    open_id: &str,
    ack_key: Option<&str>,
    now: i64,
) -> Result<bool, WriteError> {
    store(roots).done_from_clock(open_id, ack_key, now)
}

/// A focus timer's "완료" has no ack to fall back on: when Todo's lock was
/// busy it waits in `pending` (`(open_id, first try)`) and is tried again
/// here on later beats, for up to 10 minutes. Returns whether one finished.
pub fn retry(roots: &Roots, pending: &mut Vec<(String, i64)>, now: i64) -> bool {
    let mut finished = false;
    pending.retain(|(id, since)| match done(roots, id, None, now) {
        Ok(f) => {
            finished |= f;
            false
        }
        Err(WriteError::Busy) if now - since < RETRY_MS => true,
        Err(e) => {
            log::error!("Todo done {id}: {e} (given up)");
            false
        }
    });
    finished
}

#[cfg(test)]
mod tests {
    use super::*;
    use glasslet_clock_core::cal::Date;
    use glasslet_shell::paths::DirLock;
    use glasslet_shell::reminders::{self, Ack};
    use glasslet_todo_core::{Due, NewTask, Remind, acks};

    /// One task due 2030-01-10 15:00, reminded 10 minutes before: the
    /// folder, the time now, its open occurrence and its reminder's key.
    fn setup(name: &str) -> (Roots, i64, String, String) {
        let name = format!("glasslet-clock-todo-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let roots = Roots::under(&dir);
        let now = glasslet_shell::time::now_ms();
        let new = NewTask {
            title: "보고서".into(),
            due: Some(Due::at(Date::parse("2030-01-10").unwrap(), 15, 0)),
            remind: Remind::parse("-10m"),
            ..NewTask::default()
        };
        let id = Store::load(roots.clone()).create(None, new, now).unwrap();
        let occ = format!("{id}@2030-01-10T15:00");
        let at = "2030-01-10T14:50:00+09:00";
        let key = reminders::ack_key("todo", &format!("{occ}#-10m"), at);
        (roots, now, occ, key)
    }

    /// Whether the occurrence's task is done, and how many reminders wait.
    fn state(roots: &Roots, occ: &str) -> (bool, usize) {
        let id = occ.split('@').next().unwrap();
        let done = Store::load(roots.clone()).get(id).unwrap().done;
        let list = reminders::read(&roots.reminders, "todo");
        (done, list.map_or(0, |l| l.len()))
    }

    #[test]
    fn done_from_a_ringing_finishes_the_occurrence_and_records_the_key() {
        let (roots, now, occ, key) = setup("done");
        // Another occurrence: nothing happens.
        let other = occ.replace("01-10", "01-11");
        assert!(!done(&roots, &other, None, now).unwrap());
        assert_eq!(state(&roots, &occ), (false, 1));
        assert!(done(&roots, &occ, Some(&key), now).unwrap());
        assert_eq!(state(&roots, &occ), (true, 0));
        assert!(acks::recorded(&roots).contains_key(&key));
        assert!(!sync(&roots, now, true).unwrap(), "nothing more to do");
        let _ = std::fs::remove_dir_all(roots.todo.parent().unwrap());
    }

    #[test]
    fn a_timer_done_on_a_busy_lock_is_tried_again() {
        let (roots, now, occ, _) = setup("retry");
        let wait = Duration::from_millis(100);
        let lock = || {
            DirLock::try_acquire_for(&roots.state, wait)
                .unwrap()
                .unwrap()
        };
        let held = lock();
        assert_eq!(done(&roots, &occ, None, now), Err(WriteError::Busy));
        let mut pending = vec![(occ.clone(), now)];
        assert!(!retry(&roots, &mut pending, now + 1000));
        assert_eq!(pending.len(), 1);
        drop(held);
        assert!(retry(&roots, &mut pending, now + 2000));
        assert_eq!(pending.len(), 0);
        assert!(state(&roots, &occ).0);
        // Past ten minutes a busy one is given up.
        let mut old = vec![(occ, now)];
        let _held = lock();
        assert!(!retry(&roots, &mut old, now + RETRY_MS + 1));
        assert_eq!(old.len(), 0);
        let _ = std::fs::remove_dir_all(roots.todo.parent().unwrap());
    }

    #[test]
    fn an_ack_written_without_the_done_is_applied_once() {
        let (roots, now, occ, key) = setup("acks");
        let ack = Ack {
            key: key.clone(),
            state: "done".into(),
            when: now,
            until: None,
        };
        // Clock's device id, as Clock keeps it (<state>/clock).
        let dev = reminders::device_id(&roots.state.with_file_name("clock"));
        reminders::save_acks(&roots.reminders, &dev, &[ack]).unwrap();
        sync(&roots, now, true).unwrap();
        assert_eq!(state(&roots, &occ), (true, 0));
        assert!(acks::recorded(&roots).contains_key(&key));
        let _ = std::fs::remove_dir_all(roots.todo.parent().unwrap());
    }
}
