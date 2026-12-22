//! When an app syncs the settings and histories on its own
//! (SUITE-SYNC-DESIGN §6): at start, 5 s after its settings or history
//! changed (by the app, the CLI or another program), every 10 minutes, and
//! after errors 1, 2, 4 … at most 30 minutes later. Quiet: nothing is
//! shown; the last error is in the state (`glasslet-cli sync status`).
//!
//! A run syncs every document (one Drive listing serves them all; the Suite
//! sync lock keeps runs apart). An app only watches its own files and
//! `shared.json`, so a change wakes the app that made it.
//!
//! [`Plan`] decides (pure, tested); [`Auto`] watches the files, reads
//! sync.json and runs the sync on a thread.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

use glasslet_drive::account::{self, Need};
use glasslet_drive::{Config, Paths};

use crate::{DOCS, Doc, project};

/// The regular sync.
pub const EVERY: i64 = 10 * 60_000;
/// After a change, once nothing changed for this long.
pub const AFTER_SAVE: i64 = 5_000;
/// The first retry after an error; it doubles up to `MAX_WAIT`.
pub const RETRY: i64 = 60_000;
pub const MAX_WAIT: i64 = 30 * 60_000;
/// Another sync held the lock: try again this soon (not an error).
pub const BUSY_WAIT: i64 = 15_000;
/// Quitting waits this long for a run in flight.
const QUIT_WAIT: Duration = Duration::from_secs(8);

/// How a run ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Synced. `wrote`: it changed this PC's files (not a change to send).
    Done { wrote: bool },
    /// Settings sync or Google sync is off.
    Off,
    /// Another sync run holds the lock.
    Busy,
    /// The sign-in stopped working: paused until sync.json changes.
    Auth,
    /// Anything else (offline included): back off.
    Failed { offline: bool, error: String },
}

/// The schedule, without clocks, files or threads.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The next regular run (0: at the first tick).
    next: i64,
    fails: u32,
    /// The watched files' synced content last seen.
    seen: Option<u64>,
    /// When they changed (the run waits `AFTER_SAVE` from the last change).
    dirty_at: Option<i64>,
    running: bool,
    /// Who the run in flight is for.
    started_for: String,
    /// Paused after a sign-in stopped working, for this account.
    auth_for: Option<String>,
    /// `glasslet-cli sync pause` holds (set before each tick).
    pub paused: bool,
    /// A "Sync now" by hand: runs through a pause.
    by_hand: bool,
}

impl Plan {
    /// Once a second. `seen`: the watched files' synced content (a hash);
    /// `who`: the account when Google sync and settings sync are on;
    /// `hold`: the app's own sync runs (it holds the Suite lock): wait.
    /// True: start a run now (then call [`Plan::done`] with its end).
    pub fn tick(&mut self, now: i64, seen: u64, who: Option<&str>, hold: bool) -> bool {
        if self.seen.is_some_and(|s| s != seen) {
            self.dirty_at = Some(now);
        }
        self.seen = Some(seen);
        if self.running || hold {
            return false;
        }
        let Some(who) = who else {
            // Off or signed out: nothing to send later either.
            self.dirty_at = None;
            return false;
        };
        if self.auth_for.as_deref() == Some(who) {
            self.dirty_at = None;
            return false;
        }
        self.auth_for = None;
        let due = (now >= self.next || self.dirty_at.is_some_and(|d| now - d >= AFTER_SAVE))
            && (self.by_hand || !self.paused);
        if due {
            self.by_hand = false;
            self.running = true;
            self.dirty_at = None;
            self.started_for = who.to_string();
        }
        due
    }

    /// The run ended. `seen`: the watched files now, taken as already
    /// synced when the run itself wrote them.
    pub fn done(&mut self, now: i64, out: &Outcome, seen: u64) {
        self.running = false;
        match out {
            Outcome::Done { wrote } => {
                self.fails = 0;
                self.next = now + EVERY;
                if *wrote {
                    self.seen = Some(seen);
                    self.dirty_at = None;
                }
            }
            Outcome::Off => {
                self.fails = 0;
                self.next = now + EVERY;
            }
            Outcome::Busy => self.next = now + BUSY_WAIT,
            Outcome::Auth => {
                self.auth_for = Some(std::mem::take(&mut self.started_for));
                self.next = now + EVERY;
            }
            Outcome::Failed { .. } => {
                self.fails += 1;
                self.next = now + glasslet_shell::time::retry_wait(RETRY, self.fails, MAX_WAIT);
            }
        }
    }

    /// Run at the next tick (a "Sync now" button), a stopped sign-in too.
    pub fn soon(&mut self) {
        self.next = 0;
        self.fails = 0;
        self.auth_for = None;
    }

    /// A "Sync now" button: at the next tick, through a pause too.
    pub fn by_hand(&mut self) {
        self.soon();
        self.by_hand = true;
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.running
    }
}

/// The documents `app` watches: its own and the Suite's shared one.
#[must_use]
pub fn watched(app: &str) -> Vec<&'static Doc> {
    DOCS.iter()
        .filter(|d| {
            d.file == "shared.json" || d.file.strip_prefix(app).is_some_and(|r| r.starts_with('/'))
        })
        .collect()
}

/// One run, as the app's thread does it.
#[must_use]
pub fn run_once(paths: &Paths) -> Outcome {
    let config = Config::load(paths);
    if !config.google || !config.settings {
        return Outcome::Off;
    }
    let Ok(_lock) = account::lock(paths) else {
        return Outcome::Busy;
    };
    let net = glasslet_google::http::Ureq::default();
    let now = glasslet_shell::time::now_ms();
    let mut drive = match account::drive(paths, &net, now) {
        Ok(drive) => drive,
        Err(Need::Off) => return Outcome::Off,
        Err(Need::SignIn) => return Outcome::Auth,
        Err(Need::Error(e)) => {
            return Outcome::Failed {
                offline: false,
                error: e,
            };
        }
    };
    let report = crate::sync(
        &paths.config_root,
        &paths.state("settings"),
        DOCS,
        &mut drive,
        &config.email,
        now,
    );
    if report.auth {
        Outcome::Auth
    } else if report.ok() {
        Outcome::Done {
            wrote: !report.down.is_empty(),
        }
    } else {
        Outcome::Failed {
            offline: report.offline,
            error: report.errors.join("; "),
        }
    }
}

/// What an app shows of the settings sync, quietly (in its sync status or
/// a settings row): nothing while off, offline or never synced.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Hidden,
    /// Synced at (ms).
    Synced(i64),
    /// The sign-in stopped working: the app's "sign in again" words.
    SignIn,
    /// Failed for a reason other than the network: the error.
    Failed(String),
}

/// The last outcomes, as [`Shown`] needs them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub last_ok: i64,
    /// `Some("")`: the sign-in stopped; `Some(e)`: an error; offline is none.
    problem: Option<String>,
}

impl Status {
    pub fn note(&mut self, now: i64, out: &Outcome) {
        match out {
            Outcome::Done { .. } => {
                self.last_ok = now;
                self.problem = None;
            }
            Outcome::Off => self.problem = None,
            Outcome::Auth => self.problem = Some(String::new()),
            Outcome::Failed {
                offline: false,
                error,
            } => {
                // The status row shows it in a few words; the whole text here.
                log::error!("settings sync failed: {error}");
                self.problem = Some(error.clone());
            }
            // Offline or a busy lock: nothing to say.
            Outcome::Failed { offline: true, .. } | Outcome::Busy => {}
        }
    }

    /// `on`: Google sync and settings sync are on.
    #[must_use]
    pub fn shown(&self, on: bool) -> Shown {
        match (&self.problem, on) {
            (_, false) => Shown::Hidden,
            (Some(e), _) if e.is_empty() => Shown::SignIn,
            (Some(e), _) => Shown::Failed(e.clone()),
            (None, _) if self.last_ok > 0 => Shown::Synced(self.last_ok),
            (None, _) => Shown::Hidden,
        }
    }
}

/// The settings sync of one app: call [`Auto::tick`] from its timer.
pub struct Auto {
    paths: Option<Paths>,
    docs: Vec<&'static Doc>,
    plan: Plan,
    rx: Option<Receiver<Outcome>>,
    /// The watched files' and sync.json's modification times.
    stamps: Vec<Option<SystemTime>>,
    seen: u64,
    who: Option<String>,
    status: Status,
    /// The settings page's shared Google block (SUITE-SYNC-DESIGN §8).
    pub panel: crate::panel::Panel,
    /// The panel's sign-ins already acted on.
    sign_ins: u32,
}

/// Does nothing (no folders): for a `Default` app state.
impl Default for Auto {
    fn default() -> Auto {
        Auto::with_paths(None, "")
    }
}

impl Auto {
    /// For `app` (its config folder name: "calc", "clock", "day", "todo",
    /// "memo") in the usual places.
    #[must_use]
    pub fn new(app: &str) -> Auto {
        Auto::with_paths(Paths::default_places(), app)
    }

    #[must_use]
    pub fn with_paths(paths: Option<Paths>, app: &str) -> Auto {
        // The last good sync as the state says; an old error is not shown
        // (it may have been the network).
        let last_ok = paths
            .as_ref()
            .map_or(0, |p| crate::State::load(&p.state("settings")).last_ok);
        let panel = crate::panel::Panel::new(paths.clone());
        Auto {
            paths,
            docs: watched(app),
            plan: Plan::default(),
            rx: None,
            stamps: Vec::new(),
            seen: 0,
            who: None,
            status: Status {
                last_ok,
                problem: None,
            },
            panel,
            sign_ins: 0,
        }
    }

    fn files(&self, p: &Paths) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self
            .docs
            .iter()
            .map(|d| p.config_root.join(d.file))
            .collect();
        v.push(p.config_root.join("sync.json"));
        v
    }

    /// Reads the files again only when one's time changed.
    fn look(&mut self) {
        let Some(p) = &self.paths else { return };
        let files = self.files(p);
        let stamps: Vec<_> = files
            .iter()
            .map(|f| glasslet_shell::paths::mtime(f))
            .collect();
        if stamps == self.stamps {
            return;
        }
        self.stamps = stamps;
        let c = Config::load(p);
        // sync.json's time too: a pause for a stopped sign-in ends when
        // it changes (signing in again writes it).
        let key = format!("{}#{:?}", c.email, self.stamps.last().copied().flatten());
        self.who = (c.google && c.settings).then_some(key);
        // Only the synced part counts: a moved window is not a change.
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (d, f) in self.docs.iter().zip(&files) {
            std::fs::read_to_string(f)
                .ok()
                .and_then(|t| project(d, &t))
                .hash(&mut h);
        }
        self.seen = h.finish();
    }

    /// Once a second or so: picks up a finished run, starts the next when
    /// due. `hold`: the app's own Drive sync runs; wait for it (the same lock).
    /// True when [`Auto::shown`] or the shared Google block changed
    /// (refresh the status and the settings rows).
    pub fn tick(&mut self, now: i64, hold: bool) -> bool {
        let before = self.shown();
        let was_on = self.panel.settings();
        let block = self.panel.poll(now);
        if self.panel.sign_ins != self.sign_ins {
            // Signed in (again) here: the stopped sign-in is over.
            self.sign_ins = self.panel.sign_ins;
            self.status.problem = None;
            self.plan.soon();
        }
        if self.panel.settings() && !was_on {
            // Just signed in or turned on (here or in another app): sync now.
            self.plan.soon();
        }
        let end = match self.rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(o)) => Some(o),
            Some(Err(TryRecvError::Disconnected)) => Some(Outcome::Failed {
                offline: false,
                error: "the sync stopped".into(),
            }),
            _ => None,
        };
        if let Some(o) = end {
            self.rx = None;
            self.look();
            self.plan.done(now, &o, self.seen);
            self.status.note(now, &o);
        }
        self.look();
        let Some(p) = self.paths.clone() else {
            return false;
        };
        self.plan.paused = glasslet_shell::sync_pause::until(&p.state_root, now).is_some();
        if self.plan.tick(now, self.seen, self.who.as_deref(), hold) {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(run_once(&p));
            });
            self.rx = Some(rx);
        }
        self.shown() != before || block
    }

    /// The shared Google block's rows before the app's own (see
    /// [`crate::panel`]). `auth_lost`: the app's own sync lost the sign-in.
    #[must_use]
    pub fn head(&self, lang: &str, now: i64, auth_lost: bool) -> Vec<crate::panel::Row> {
        self.panel.head(
            lang,
            now,
            &self.status.shown(true),
            self.running(),
            auth_lost,
        )
    }

    /// A shared row pressed (see [`crate::panel::Panel::press`]); "Sign in
    /// again" when the rows say so.
    pub fn press(&mut self, id: &str, now: i64, cx: &crate::panel::Ctx) -> crate::panel::Pressed {
        let cx = crate::panel::Ctx {
            auth_lost: self
                .panel
                .needs_sign_in(&self.status.shown(true), cx.auth_lost),
            ..*cx
        };
        self.panel.press(id, now, &cx)
    }

    /// The shared rows after the app's own ("Sync now").
    #[must_use]
    pub fn tail(&self, lang: &str) -> Vec<crate::panel::Row> {
        self.panel.tail(lang)
    }

    /// What to show of the settings sync now.
    #[must_use]
    pub fn shown(&self) -> Shown {
        self.status.shown(self.who.is_some())
    }

    /// A run is in flight (the app's own sync should wait: the same lock).
    #[must_use]
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }

    /// A "Sync now": run at the next tick (through `sync pause` too).
    pub fn soon(&mut self) {
        self.plan.by_hand();
    }

    /// Quitting: waits a little for a run in flight, so what it sent is
    /// remembered (else the next run sends it again).
    pub fn finish_before_quit(&mut self) {
        glasslet_shell::later::flush();
        self.panel.cancel();
        if let Some(rx) = self.rx.take() {
            let _ = rx.recv_timeout(QUIT_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Option<&str> = Some("a@b");

    /// Ticks once a second from `from` to `to` (inclusive); the times it starts.
    fn run(p: &mut Plan, from: i64, to: i64, seen: u64, who: Option<&str>) -> Vec<i64> {
        (from..=to)
            .step_by(1000)
            .filter(|&t| p.tick(t, seen, who, false))
            .collect()
    }

    #[test]
    fn a_pause_holds_automatic_runs_but_not_sync_now() {
        let mut p = Plan {
            paused: true,
            ..Plan::default()
        };
        assert!(!p.tick(1_000, 7, ME, false), "paused: no automatic run");
        p.by_hand();
        assert!(p.tick(2_000, 7, ME, false), "sync now runs through it");
        p.done(3_000, &Outcome::Done { wrote: false }, 7);
        assert_eq!(run(&mut p, 4_000, 3_000 + 2 * EVERY, 7, ME).len(), 0);
        p.paused = false;
        assert!(
            p.tick(3_000 + 2 * EVERY, 7, ME, false),
            "the pause over: due again"
        );
    }

    #[test]
    fn runs_at_start_then_every_10_minutes() {
        let mut p = Plan::default();
        assert!(p.tick(1_000, 7, ME, false), "the first tick");
        assert!(!p.tick(2_000, 7, ME, false), "one at a time");
        p.done(3_000, &Outcome::Done { wrote: false }, 7);
        assert_eq!(run(&mut p, 4_000, 3_000 + EVERY, 7, ME), [3_000 + EVERY]);
    }

    #[test]
    fn a_save_runs_5_s_after_the_last_change() {
        let mut p = Plan::default();
        p.tick(0, 1, ME, false);
        p.done(0, &Outcome::Done { wrote: false }, 1);
        assert!(!p.tick(10_000, 2, ME, false), "changed: wait");
        assert!(
            !p.tick(13_000, 3, ME, false),
            "changed again: wait from here"
        );
        assert!(!p.tick(17_000, 3, ME, false));
        assert!(p.tick(18_000, 3, ME, false), "5 s after the last change");
    }

    #[test]
    fn its_own_downloads_are_not_a_change() {
        let mut p = Plan::default();
        p.tick(0, 1, ME, false);
        p.done(1_000, &Outcome::Done { wrote: true }, 2);
        assert_eq!(run(&mut p, 2_000, 60_000, 2, ME).len(), 0);
    }

    #[test]
    fn errors_back_off_1_2_4_8_16_30_minutes() {
        let mut p = Plan::default();
        let mut waits = Vec::new();
        let mut t = 0;
        for _ in 0..7 {
            assert!(p.tick(t, 0, ME, false));
            p.done(
                t,
                &Outcome::Failed {
                    offline: true,
                    error: "network".into(),
                },
                0,
            );
            let next = p.next;
            assert!(!p.tick(next - 1, 0, ME, false));
            waits.push((next - t) / 60_000);
            t = next;
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        assert!(p.tick(t, 0, ME, false));
        p.done(t, &Outcome::Done { wrote: false }, 0);
        assert_eq!(p.next - t, EVERY, "a good run resets the back-off");
    }

    #[test]
    fn signed_out_or_off_skips_quietly_and_runs_once_on() {
        let mut p = Plan::default();
        assert_eq!(run(&mut p, 0, 30_000, 1, None).len(), 0);
        assert!(
            !p.tick(31_000, 2, None, false),
            "a change while off is not kept"
        );
        assert!(p.tick(32_000, 2, ME, false), "turned on: at once");
    }

    #[test]
    fn waits_while_the_apps_own_sync_runs() {
        let mut p = Plan::default();
        assert!(!p.tick(0, 1, ME, true), "held at start");
        assert!(!p.tick(1_000, 2, ME, true), "a change while held is kept");
        assert!(p.tick(1_000, 2, ME, false), "the first run is still due");
        p.done(2_000, &Outcome::Done { wrote: false }, 2);
        assert!(!p.tick(3_000, 3, ME, true));
        assert!(!p.tick(9_000, 3, ME, true), "held past 5 s");
        assert!(p.tick(9_000, 3, ME, false), "the change goes once let go");
    }

    #[test]
    fn the_status_is_quiet_about_the_network() {
        let mut st = Status::default();
        assert_eq!(st.shown(true), Shown::Hidden, "never synced");
        st.note(5, &Outcome::Done { wrote: false });
        assert_eq!(st.shown(true), Shown::Synced(5));
        assert_eq!(st.shown(false), Shown::Hidden, "off");
        st.note(
            9,
            &Outcome::Failed {
                offline: true,
                error: "network: dns".into(),
            },
        );
        st.note(9, &Outcome::Busy);
        assert_eq!(
            st.shown(true),
            Shown::Synced(5),
            "offline and busy say nothing"
        );
        st.note(
            10,
            &Outcome::Failed {
                offline: false,
                error: "server answered 500".into(),
            },
        );
        assert_eq!(st.shown(true), Shown::Failed("server answered 500".into()));
        st.note(11, &Outcome::Auth);
        assert_eq!(st.shown(true), Shown::SignIn);
        st.note(12, &Outcome::Done { wrote: true });
        assert_eq!(st.shown(true), Shown::Synced(12));
    }

    #[test]
    fn busy_tries_again_soon_without_backing_off() {
        let mut p = Plan::default();
        p.tick(0, 0, ME, false);
        p.done(0, &Outcome::Busy, 0);
        assert_eq!(p.next, BUSY_WAIT);
        assert_eq!(p.fails, 0);
    }

    #[test]
    fn a_stopped_sign_in_waits_for_another_sign_in() {
        let mut p = Plan::default();
        p.tick(0, 0, ME, false);
        p.done(0, &Outcome::Auth, 0);
        assert!(
            run(&mut p, 1_000, 2 * EVERY, 5, ME).is_empty(),
            "paused, changes too"
        );
        assert!(
            p.tick(2 * EVERY + 1_000, 5, Some("c@d"), false),
            "another sign-in"
        );
        let mut q = Plan::default();
        q.tick(0, 0, ME, false);
        q.done(0, &Outcome::Auth, 0);
        q.soon();
        assert!(q.tick(1_000, 0, ME, false), "Sync now tries again");
    }

    #[test]
    fn each_app_watches_its_own_files_and_the_shared_one() {
        let names = |app| watched(app).iter().map(|d| d.file).collect::<Vec<_>>();
        assert_eq!(
            names("calc"),
            ["shared.json", "calc/settings.json", "calc/history.csv"]
        );
        assert_eq!(names("clock"), ["shared.json", "clock/settings.json"]);
        assert_eq!(names("memo"), ["shared.json", "memo/settings.json"]);
        assert_eq!(names("day"), ["shared.json", "day/settings.json"]);
        assert_eq!(names("todo"), ["shared.json", "todo/settings.json"]);
        assert_eq!(
            names("cal"),
            ["shared.json"],
            "a prefix of another name is not its folder"
        );
    }
}
