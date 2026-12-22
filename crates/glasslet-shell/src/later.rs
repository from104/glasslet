//! File writes on a thread of their own. A write waits until it is on the
//! disk (`paths::write_atomic`), and a busy disk takes seconds for that: on
//! the UI thread the window stood still meanwhile.
//!
//! One thread, in the order asked. A write still waiting when the same file
//! is written again is dropped for the newer one. [`flush`] waits for all of
//! them: before an app ends, or leaves a phone's screen.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

type Job = Box<dyn FnOnce() + Send>;

struct Queue {
    waiting: VecDeque<(PathBuf, Job)>,
    running: Option<PathBuf>,
    /// The thread is there: it ends when nothing waits.
    alive: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    waiting: VecDeque::new(),
    running: None,
    alive: false,
});
static DONE: Condvar = Condvar::new();

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `job`, which writes `path`, on the writing thread.
pub fn run(path: &Path, job: impl FnOnce() + Send + 'static) {
    let mut q = queue();
    q.waiting.retain(|(p, _)| p != path);
    q.waiting.push_back((path.to_path_buf(), Box::new(job)));
    if q.alive {
        return;
    }
    q.alive = true;
    drop(q);
    // No thread to be had: written here, as it was before.
    if std::thread::Builder::new().spawn(work).is_err() {
        work();
    }
}

/// Writes `text` to `path`; a failure goes to the log.
pub fn write(path: PathBuf, text: String) {
    run(&path.clone(), move || {
        if let Err(e) = crate::paths::write_atomic(&path, &text) {
            log::error!("cannot write {}: {e}", path.display());
        }
    });
}

/// A write of `path` waits or runs: what is on disk is not the app's last.
#[must_use]
pub fn busy(path: &Path) -> bool {
    let q = queue();
    q.running.as_deref() == Some(path) || q.waiting.iter().any(|(p, _)| p == path)
}

/// Waits until everything asked for is on the disk.
pub fn flush() {
    let mut q = queue();
    while q.alive {
        q = DONE.wait(q).unwrap_or_else(PoisonError::into_inner);
    }
}

fn work() {
    loop {
        let job = {
            let mut q = queue();
            q.running = None;
            let Some((path, job)) = q.waiting.pop_front() else {
                q.alive = false;
                DONE.notify_all();
                return;
            };
            q.running = Some(path);
            job
        };
        // A job that panics must not leave `flush` waiting for ever.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            log::error!("a file write panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn the_last_write_of_a_file_wins_and_flush_waits_for_it() {
        let dir = std::env::temp_dir().join(format!("glasslet-later-{}", std::process::id()));
        let f = dir.join("f");
        let (go, hold) = channel::<()>();
        run(&dir.join("first"), move || hold.recv().unwrap());
        run(&dir.join("bad"), || panic!("a job that fails"));
        write(f.clone(), "old".into());
        write(f.clone(), "new".into());
        assert!(busy(&f) && !f.exists());
        assert_eq!(queue().waiting.iter().filter(|(p, _)| *p == f).count(), 1);
        go.send(()).unwrap();
        flush();
        assert!(!busy(&f));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
