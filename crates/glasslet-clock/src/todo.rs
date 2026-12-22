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
    use glasslet_shell::reminders::{self, Ack};
    use glasslet_todo_core::{Due, NewTask, Remind};

    struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn setup(name: &str) -> (Tmp, Roots, String, i64) {
        let p =
            std::env::temp_dir().join(format!("glasslet-clock-todo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let roots = Roots::under(&p);
        let now = glasslet_shell::time::now_ms();
        let new = NewTask {
            title: "보고서".into(),
            due: Some(Due::at(Date::parse("2030-01-10").unwrap(), 15, 0)),
            remind: Remind::parse("-10m"),
            ..NewTask::default()
        };
        let id = Store::load(roots.clone()).create(None, new, now).unwrap();
        (Tmp(p), roots, id, now)
    }

    fn reminder_ids(roots: &Roots) -> Vec<String> {
        reminders::read(&roots.reminders, "todo")
            .unwrap_or_default()
            .into_iter()
            .map(|i| i.id)
            .collect()
    }

    #[test]
    fn done_from_a_ringing_finishes_the_occurrence_and_records_the_key() {
        let (_t, roots, id, now) = setup("done");
        let occ = format!("{id}@2030-01-10T15:00");
        assert_eq!(reminder_ids(&roots), vec![format!("{occ}#-10m")]);
        let key = reminders::ack_key("todo", &format!("{occ}#-10m"), "2030-01-10T14:50:00+09:00");
        // Another occurrence: nothing happens.
        assert!(!done(&roots, &format!("{id}@2030-01-11T15:00"), None, now).unwrap());
        assert!(done(&roots, &occ, Some(&key), now).unwrap());
        let s = Store::load(roots.clone());
        assert!(s.get(&id).unwrap().done);
        assert!(glasslet_todo_core::acks::recorded(&roots).contains_key(&key));
        // The finished task's reminder is gone; a second sync changes nothing.
        assert_eq!(reminder_ids(&roots), [] as [std::string::String; 0]);
        assert!(!sync(&roots, now, true).unwrap());
    }

    #[test]
    fn a_timer_done_on_a_busy_lock_is_tried_again() {
        let (_t, roots, id, now) = setup("retry");
        let occ = format!("{id}@2030-01-10T15:00");
        let lock = glasslet_shell::paths::DirLock::try_acquire_for(
            &roots.state,
            Duration::from_millis(100),
        )
        .unwrap()
        .unwrap();
        let t0 = std::time::Instant::now();
        assert_eq!(done(&roots, &occ, None, now), Err(WriteError::Busy));
        assert!(t0.elapsed() < Duration::from_millis(1500), "the short wait");
        let mut pending = vec![(occ.clone(), now)];
        assert!(!retry(&roots, &mut pending, now + 1000));
        assert_eq!(pending.len(), 1);
        drop(lock);
        assert!(retry(&roots, &mut pending, now + 2000));
        assert_eq!(pending, [] as [(std::string::String, i64); 0]);
        assert!(Store::load(roots.clone()).get(&id).unwrap().done);
        // Past ten minutes a busy one is given up.
        let mut old = vec![(occ, now)];
        let _lock = glasslet_shell::paths::DirLock::try_acquire_for(
            &roots.state,
            Duration::from_millis(100),
        )
        .unwrap()
        .unwrap();
        assert!(!retry(&roots, &mut old, now + RETRY_MS + 1));
        assert_eq!(old, [] as [(std::string::String, i64); 0]);
    }

    #[test]
    fn an_ack_written_without_the_done_is_applied_once() {
        let (t, roots, id, now) = setup("acks");
        let occ = format!("{id}@2030-01-10T15:00");
        let key = reminders::ack_key("todo", &format!("{occ}#-10m"), "2030-01-10T14:50:00+09:00");
        // Clock's device id and acks, as Clock keeps them (<state>/clock).
        let dev = reminders::device_id(&t.0.join("state/clock"));
        reminders::save_acks(
            &roots.reminders,
            &dev,
            &[Ack {
                key: key.clone(),
                state: "done".into(),
                when: now,
                until: None,
            }],
        )
        .unwrap();
        sync(&roots, now, true).unwrap();
        assert!(Store::load(roots.clone()).get(&id).unwrap().done);
        assert!(glasslet_todo_core::acks::recorded(&roots).contains_key(&key));
        assert_eq!(reminder_ids(&roots), [] as [std::string::String; 0]);
    }
}
