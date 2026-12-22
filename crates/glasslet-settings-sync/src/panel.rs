//! The "Google" block of every app's settings page (SUITE-SYNC-DESIGN §8,
//! GOOGLE-ACCOUNTS-DESIGN §7): the same rows, words and order in Calc,
//! Clock, Day, Memo and Todo. UI-free: each app maps [`Row`] to its own row
//! type and sends the pressed id back to [`Panel::press`].
//!
//! The rule:
//! - No account yet: `sync-account` "Google account — Sign in" (that first
//!   account is the Drive account).
//! - Else one row per account (`gacct:<id>`: its email and what it is used
//!   for). Pressing it opens its actions under it: "Use for Drive sync"
//!   (`gacct-drive:<id>`, a second press within 5 s when another account
//!   is the Drive account, since this PC's data then joins that Drive),
//!   "Sign in again" (`gacct-again:<id>`) and "Remove from this PC"
//!   (`gacct-remove:<id>`, a second press). Then `gacct-add` "Add a Google
//!   account" (Google's account chooser).
//! - `sync-settings` "Sync settings and history": the Suite-wide `settings`
//!   flag of `<config>/sync.json`. Turning it on signs in first when there
//!   is no Drive account; turning it off turns only that part off.
//! - `sync-status` "Last sync": the settings sync's state.
//! - the app's own part rows (Memo: memos; Todo: tasks, Google Tasks).
//! - `sync-now` "Sync now" while there is a Drive account.
//!
//! The UI thread only reads files (`sync.json`, the client file); the
//! keychain is touched by the sign-in, removal and switch threads only (§11).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use glasslet_drive::account::{self, Account, For, Removed, Signed};
use glasslet_drive::{Config, Paths};
use glasslet_google::drive::SCOPE_APPDATA;

use crate::auto::Shown;

/// How long a "press again" waits for the second press.
pub const ARM_MS: i64 = 5_000;

/// The sign-in itself (a fake in tests): paths, client text, for whom,
/// extra scopes, open the browser, cancel.
pub type SignIn =
    fn(&Paths, Option<&str>, &For, &[&str], &dyn Fn(&str), &AtomicBool) -> Result<Signed, String>;
/// Removing an account (a fake in tests).
pub type Remove = fn(&Paths, &str) -> Result<Removed, String>;

/// What a press needs from the app.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// Opens the browser (the app's `platform::open_url`).
    pub open: fn(&str),
    /// Runs on the sign-in thread after the first Drive sign-in: turns the
    /// app's own part on ([`settings_on`] for Calc, Clock and Day).
    pub after: fn(&Paths),
    /// The app's own sync lost the sign-in (Memo's, Todo's): the Drive
    /// account's row offers signing in again.
    pub auth_lost: bool,
    /// Scopes the app adds to a Drive sign-in: Todo's Google Tasks, so its
    /// sign-in also turns the mirror on. Only Todo asks for Tasks, so a
    /// sign-in from another app asks for no sensitive scope (Google shows
    /// no "unverified app" page for it; docs/GOOGLE-SIGN-IN.md).
    pub extra: &'static [&'static str],
}

/// Turns the settings part on (Calc's, Clock's and Day's `after`).
pub fn settings_on(p: &Paths) {
    let _ = set_flag(p, |c| c.settings = true);
}

/// Changes sync.json (read again first under its lock: another app may
/// have saved).
///
/// # Errors
///
/// A message when the settings cannot be saved.
pub fn set_flag(p: &Paths, f: impl FnOnce(&mut Config)) -> Result<(), String> {
    Config::update(p, f)
}

/// The kinds every app's settings page draws (glasslet-ui `SettingsPage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gap = 0,
    Toggle = 1,
    /// A label and a value; a press acts.
    Choice = 2,
    Info = 5,
    Button = 6,
    /// A Google account: email, its uses under it; `on` = open.
    Account = 8,
    /// An account's action; `on` = shown (grows open), value = a warning.
    Action = 9,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub on: bool,
    pub value: String,
}

impl Row {
    #[must_use]
    pub fn kind_code(&self) -> i32 {
        self.kind as i32
    }
}

enum Done {
    /// A sign-in; true when it made the first Drive account.
    Signed(Result<Signed, String>, bool),
    Removed(Result<Removed, String>),
    /// The Drive account moved (its email).
    Drive(Result<String, String>),
}

struct Job {
    rx: Receiver<Done>,
    cancel: Option<Arc<AtomicBool>>,
    /// The row it started from (shows the waiting words).
    row: String,
}

/// What a press did (for an app that wants a toast).
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Not one of the shared ids.
    No,
    /// The browser opened (or a removal or switch started).
    Started,
    Cancelled,
    /// Asks for a second press.
    Armed,
    /// A flag changed, or an account opened or shut.
    Changed,
    /// A sign-in, removal or switch is already running.
    Busy,
    /// No OAuth client: nothing can start.
    NotAvailable,
    Failed(String),
}

fn sync_row(id: String, label: String, kind: Kind, on: bool, value: String) -> Row {
    Row {
        id,
        label,
        kind,
        on,
        value,
    }
}

/// The modified time of sync.json as last read.
#[derive(Clone, Copy, PartialEq)]
enum Stamp {
    /// Not read yet (or to be read again).
    Unread,
    /// Read, and the file was not there.
    Missing,
    At(SystemTime),
}

impl Stamp {
    fn of(time: Option<SystemTime>) -> Self {
        time.map_or(Stamp::Missing, Stamp::At)
    }

    fn time(self) -> Option<SystemTime> {
        match self {
            Stamp::At(time) => Some(time),
            Stamp::Unread | Stamp::Missing => None,
        }
    }
}

/// The shared Google block's state: sync.json as last read, a job in
/// flight, the open account, a waiting "press again", and the last word.
pub struct Panel {
    paths: Option<Paths>,
    stamp: Stamp,
    pub config: Config,
    client: bool,
    job: Option<Job>,
    /// The row waiting for its second press, and until when.
    armed: String,
    armed_until: i64,
    /// The account whose actions are open ("" none).
    open: String,
    /// The last problem ("" none), shown in the status row.
    pub problem: String,
    /// Sign-ins that went well so far: an app's own sync that lost the
    /// sign-in starts again when this moves.
    pub sign_ins: u32,
    /// What the last job did, for one toast ([`Panel::take_news`]).
    news: Option<Done>,
    sign_in: SignIn,
    remove: Remove,
}

impl Panel {
    #[must_use]
    pub fn new(paths: Option<Paths>) -> Panel {
        let mut p = Panel {
            paths,
            stamp: Stamp::Unread,
            config: Config::default(),
            client: false,
            job: None,
            armed: String::new(),
            armed_until: 0,
            open: String::new(),
            problem: String::new(),
            sign_ins: 0,
            news: None,
            sign_in: account::sign_in_for,
            remove: remove_account,
        };
        p.look();
        p
    }

    /// With fakes for the sign-in and the removal (tests).
    pub fn with_fakes(paths: Option<Paths>, sign_in: SignIn, remove: Remove) -> Panel {
        Panel {
            sign_in,
            remove,
            ..Panel::new(paths)
        }
    }

    #[must_use]
    pub fn paths(&self) -> Option<&Paths> {
        self.paths.as_ref()
    }

    /// Reads sync.json again when its time changed. True when it did.
    fn look(&mut self) -> bool {
        let Some(p) = &self.paths else { return false };
        let stamp = glasslet_shell::paths::mtime(&p.config_root.join("sync.json"));
        if self.stamp == Stamp::of(stamp) {
            return false;
        }
        self.stamp = Stamp::of(stamp);
        let c = Config::load(p);
        self.client = client_text(p).is_some();
        let changed = c != self.config;
        if c.account(&self.open).is_none() {
            self.open.clear();
        }
        self.config = c;
        changed
    }

    /// There is a Drive account (sync.json; the keychain is the sync
    /// thread's to check).
    #[must_use]
    pub fn signed_in(&self) -> bool {
        self.config.google
    }

    /// Settings and histories sync (a Drive account and the flag on).
    #[must_use]
    pub fn settings(&self) -> bool {
        self.config.google && self.config.settings
    }

    #[must_use]
    pub fn signing_in(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.cancel.is_some())
    }

    /// A sign-in, removal or switch runs.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The Drive account's sign-in stopped working: its row signs in
    /// again. `auth_lost`: the app's own sync says so; `shown`: the
    /// settings sync.
    #[must_use]
    pub fn needs_sign_in(&self, shown: &Shown, auth_lost: bool) -> bool {
        self.config.google && (auth_lost || (self.settings() && *shown == Shown::SignIn))
    }

    /// Sign-in can start: an OAuth client built in or given.
    #[must_use]
    pub fn available(&self) -> bool {
        self.client
    }

    /// Once a second: a finished job, sync.json changed elsewhere, a
    /// "press again" timing out. True when the rows change.
    pub fn poll(&mut self, now: i64) -> bool {
        let mut changed = false;
        let done = match self.job.as_ref().map(|j| j.rx.try_recv()) {
            Some(Ok(d)) => Some(d),
            Some(Err(TryRecvError::Disconnected)) => {
                Some(Done::Signed(Err("the sign-in stopped".into()), false))
            }
            _ => None,
        };
        if let Some(d) = done {
            self.job = None;
            changed = true;
            if matches!(d, Done::Signed(Ok(_), _)) {
                self.sign_ins += 1;
            }
            let cancelled = matches!(&d, Done::Signed(Err(e), _) | Done::Drive(Err(e)) if e.contains("cancelled"));
            match &d {
                _ if cancelled => {}
                Done::Signed(Err(e), _) => log::error!("Google sign-in failed: {e}"),
                Done::Removed(Err(e)) => log::error!("removing a Google account failed: {e}"),
                Done::Drive(Err(e)) => log::error!("changing the Drive account failed: {e}"),
                _ => {}
            }
            self.problem = match &d {
                _ if cancelled => String::new(),
                Done::Signed(Err(e), _) => format!("in:{e}"),
                Done::Removed(Err(e)) => format!("out:{e}"),
                Done::Drive(Err(e)) => format!("drive:{e}"),
                _ => String::new(),
            };
            if let Done::Removed(Ok(_)) = &d {
                self.open.clear();
            }
            self.news = (!cancelled).then_some(d);
            // Force a read: the thread wrote sync.json.
            self.stamp = Stamp::Unread;
        }
        if self.armed_until != 0 && now >= self.armed_until {
            self.armed_until = 0;
            self.armed.clear();
            changed = true;
        }
        self.look() || changed
    }

    /// sync.json's time as last read: it moves when anyone signs in again
    /// (an app's own sync paused for a stopped sign-in tries again then).
    #[must_use]
    pub fn config_time(&self) -> Option<SystemTime> {
        self.stamp.time()
    }

    /// The last job's words for a toast, once: `(a problem, words)`.
    /// None for a cancel.
    pub fn take_news(&mut self, lang: &str) -> Option<(bool, String)> {
        Some(match self.news.take()? {
            Done::Signed(Ok(s), _) if s.other => (
                true,
                wf(
                    lang,
                    "Signed in as {}, not the account asked for: added it as another account",
                    &s.email,
                ),
            ),
            Done::Signed(Ok(s), true) => {
                (false, wf(lang, "Google Drive sync is on ({})", &s.email))
            }
            Done::Signed(Ok(s), false) if s.added => (false, wf(lang, "Added {}", &s.email)),
            Done::Signed(Ok(s), false) => (false, wf(lang, "Signed in again ({})", &s.email)),
            Done::Signed(Err(e), _) => (
                true,
                wf(
                    lang,
                    "Google sign-in failed: {}",
                    &word(lang, short_error(&e)),
                ),
            ),
            Done::Removed(Ok(r)) if !r.kept.is_empty() => (
                true,
                format!(
                    "{} ({})",
                    wf(
                        lang,
                        "Removed {} from this PC, but the keychain kept its sign-in",
                        &r.email
                    ),
                    r.kept.join("; ")
                ),
            ),
            Done::Removed(Ok(r)) => (
                false,
                wf(
                    lang,
                    "Removed {} from this PC. Nothing was deleted.",
                    &r.email,
                ),
            ),
            Done::Removed(Err(e)) => (true, wf(lang, "Could not remove the account: {}", &e)),
            Done::Drive(Ok(email)) => (false, wf(lang, "Google Drive sync now uses {}", &email)),
            Done::Drive(Err(e)) => (true, wf(lang, "Could not change the Drive account: {}", &e)),
        })
    }

    /// Stops a sign-in waiting for the browser (Esc, quitting). False when none waits.
    pub fn cancel(&mut self) -> bool {
        match self.job.as_mut().and_then(|j| j.cancel.take()) {
            Some(c) => {
                c.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Signs the Drive account in on a thread; `after` runs there when
    /// that made the first Drive account.
    pub fn start_sign_in(&mut self, cx: &Ctx, after: fn(&Paths)) -> Pressed {
        self.start(cx, For::Drive, after, "sync-account")
    }

    /// Signs `who` in on a thread (the browser).
    fn start(&mut self, cx: &Ctx, who: For, after: fn(&Paths), row: &str) -> Pressed {
        let Some(p) = self.paths.clone() else {
            return Pressed::No;
        };
        if self.busy() {
            return Pressed::Busy;
        }
        let Some(client) = client_text(&p) else {
            return Pressed::NotAvailable;
        };
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (open, sign_in) = (cx.open, self.sign_in);
        let first = who == For::Drive && self.config.drive.is_empty();
        // The Drive account signed in again from its row is still the Drive sign-in.
        let is_drive =
            who == For::Drive || matches!(&who, For::Account(id) if *id == self.config.drive);
        let extra: &'static [&'static str] = if is_drive { cx.extra } else { &[] };
        std::thread::spawn(move || {
            let r = sign_in(
                &p,
                client.as_deref(),
                &who,
                extra,
                &|u: &str| open(u),
                &stop,
            );
            let made = first && r.as_ref().is_ok_and(|s| s.drive);
            if made {
                after(&p);
            }
            let _ = tx.send(Done::Signed(r, made));
        });
        self.job = Some(Job {
            rx,
            cancel: Some(cancel),
            row: row.to_string(),
        });
        self.problem.clear();
        self.disarm();
        Pressed::Started
    }

    /// Signs account `acc` in for Drive's app folder, then makes it the
    /// Drive account; the same row cancels the wait.
    fn start_drive_sign_in(
        &mut self,
        cx: &Ctx,
        acc: String,
        email: String,
        first: bool,
        row: &str,
    ) -> Pressed {
        let Some(p) = self.paths.clone() else {
            return Pressed::No;
        };
        let Some(client) = client_text(&p) else {
            return Pressed::NotAvailable;
        };
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (open, sign_in, after) = (cx.open, self.sign_in, cx.after);
        let scopes: Vec<&'static str> = std::iter::once(SCOPE_APPDATA)
            .chain(cx.extra.iter().copied())
            .collect();
        std::thread::spawn(move || {
            let r = sign_in(
                &p,
                client.as_deref(),
                &For::Account(acc.clone()),
                &scopes,
                &|u: &str| open(u),
                &stop,
            )
            .and_then(|s| {
                if s.other {
                    return Err(format!("{} signed in, not {email}", s.email));
                }
                use_for_drive(&p, &acc).map(|()| email)
            });
            if first && r.is_ok() {
                after(&p);
            }
            let _ = tx.send(Done::Drive(r));
        });
        self.job = Some(Job {
            rx,
            cancel: Some(cancel),
            row: row.to_string(),
        });
        self.problem.clear();
        self.disarm();
        Pressed::Started
    }

    /// Runs `f` (a removal or a switch: the keychain and the sync lock may
    /// wait) on a thread.
    fn start_job(&mut self, row: &str, f: impl FnOnce(&Paths) -> Done + Send + 'static) -> Pressed {
        let Some(p) = self.paths.clone() else {
            return Pressed::No;
        };
        if self.busy() {
            return Pressed::Busy;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(f(&p));
        });
        self.job = Some(Job {
            rx,
            cancel: None,
            row: row.to_string(),
        });
        self.problem.clear();
        self.disarm();
        Pressed::Started
    }

    fn disarm(&mut self) {
        self.armed.clear();
        self.armed_until = 0;
    }

    /// True when `id` was armed and is still waiting: the press goes on.
    fn second_press(&mut self, id: &str, now: i64) -> bool {
        if self.armed == id && now < self.armed_until {
            return true;
        }
        self.armed = id.to_string();
        self.armed_until = now + ARM_MS;
        false
    }

    /// Changes a flag of sync.json now (a small file write) and shows it.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) -> Pressed {
        let Some(p) = self.paths.clone() else {
            return Pressed::No;
        };
        match set_flag(&p, f) {
            Ok(()) => {
                self.stamp = Stamp::Unread;
                self.look();
                Pressed::Changed
            }
            Err(e) => Pressed::Failed(e),
        }
    }

    /// A shared row pressed (`sync-account`, `sync-settings`, the account
    /// rows; `sync-now` is the app's, since what it runs differs).
    /// `Pressed::No` for other ids. `cx.auth_lost` must be
    /// [`Panel::needs_sign_in`] (as the rows show it; [`crate::auto::Auto::press`] does that).
    pub fn press(&mut self, id: &str, now: i64, cx: &Ctx) -> Pressed {
        let (what, acc) = id.split_once(':').unwrap_or((id, ""));
        match what {
            "sync-account" | "gacct-add" => {
                if self.cancel() {
                    return Pressed::Cancelled;
                }
                if self.busy() {
                    return Pressed::Busy;
                }
                if what == "gacct-add" {
                    return self.start(cx, For::New, keep, id);
                }
                // Signing in again keeps every choice as it was.
                let after = if self.config.google {
                    keep as fn(&Paths)
                } else {
                    cx.after
                };
                self.start(cx, For::Drive, after, id)
            }
            "logs-open" => {
                if let Some(d) = glasslet_shell::logfile::dir() {
                    let _ = std::fs::create_dir_all(&d);
                    (cx.open)(&d.to_string_lossy());
                }
                Pressed::Changed
            }
            "gacct" => {
                self.disarm();
                self.open = if self.open == acc {
                    String::new()
                } else {
                    acc.to_string()
                };
                Pressed::Changed
            }
            "gacct-again" => {
                if self.cancel() {
                    return Pressed::Cancelled;
                }
                self.start(cx, For::Account(acc.to_string()), keep, id)
            }
            "gacct-drive" => {
                if self.cancel() {
                    return Pressed::Cancelled;
                }
                if self.busy() {
                    return Pressed::Busy;
                }
                let Some(email) = self.config.account(acc).map(|a| a.email.clone()) else {
                    return Pressed::No;
                };
                // With a Drive account, this PC's data joins another Drive: ask twice.
                if !self.config.drive.is_empty() && !self.second_press(id, now) {
                    return Pressed::Armed;
                }
                let (acc, after) = (acc.to_string(), cx.after);
                let first = self.config.drive.is_empty();
                // Drive's app folder was never granted to it: the browser first
                // (agy design #10), then the switch, as one job.
                if !self
                    .config
                    .account(&acc)
                    .is_some_and(|a| a.has(SCOPE_APPDATA))
                {
                    return self.start_drive_sign_in(cx, acc, email, first, id);
                }
                self.start_job(id, move |p| {
                    let r = use_for_drive(p, &acc).map(|()| email);
                    if first && r.is_ok() {
                        after(p);
                    }
                    Done::Drive(r)
                })
            }
            "gacct-remove" => {
                if self.busy() {
                    return Pressed::Busy;
                }
                if !self.second_press(id, now) {
                    return Pressed::Armed;
                }
                let (acc, remove) = (acc.to_string(), self.remove);
                self.start_job(id, move |p| Done::Removed(remove(p, &acc)))
            }
            "sync-settings" => {
                if self.signing_in() {
                    self.cancel();
                    return Pressed::Cancelled;
                }
                if !self.config.google {
                    return self.start(cx, For::Drive, settings_on, "sync-account");
                }
                let on = !self.config.settings;
                self.set(|c| c.settings = on)
            }
            _ => Pressed::No,
        }
    }

    /// What an account is used for ("Drive · Calendar · Tasks").
    fn uses(&self, lang: &str, a: &Account) -> String {
        let mut u = Vec::new();
        if a.id == self.config.drive {
            u.push(word(lang, "Drive"));
        }
        if a.scopes()
            .iter()
            .any(|s| s.starts_with(account::SCOPE_CALENDAR))
        {
            u.push(word(lang, "Calendar"));
        }
        if (a.id == self.config.drive && self.config.todo_sync.gtasks)
            || (a.id != self.config.drive && a.tasks)
        {
            u.push(word(lang, "Google Tasks"));
        }
        if u.is_empty() {
            word(lang, "Signed in")
        } else {
            u.join(" · ")
        }
    }

    /// The shared rows before the app's own: a gap, the accounts, the
    /// settings switch and its last sync. `lang`: the app's language code;
    /// `shown`/`running`: the settings sync ([`crate::auto::Auto`]). Then
    /// the error log's rows (`glasslet_shell::logfile`), with or without Google.
    #[must_use]
    pub fn head(
        &self,
        lang: &str,
        now: i64,
        shown: &Shown,
        running: bool,
        auth_lost: bool,
    ) -> Vec<Row> {
        let mut rows = self.sync_rows(lang, now, shown, running, auth_lost);
        let w = |en: &'static str| word(lang, en);
        // A phone has no folder to open.
        if !cfg!(target_os = "android") {
            rows.push(Row {
                id: "logs-open".into(),
                label: w("Open the log folder"),
                kind: Kind::Button,
                on: false,
                value: String::new(),
            });
        }
        if glasslet_shell::logfile::crashed_last_time() {
            rows.push(Row {
                id: "logs-crash".into(),
                label: w("Last run"),
                kind: Kind::Info,
                on: false,
                value: w("Ended unexpectedly (see the log)"),
            });
        }
        rows
    }

    fn is_waiting(&self, row: &str) -> bool {
        self.signing_in() && self.job.as_ref().is_some_and(|j| j.row == row)
    }

    /// The rows of one Google account: its own, and its actions when open.
    fn account_rows(
        &self,
        lang: &str,
        now: i64,
        shown: &Shown,
        auth_lost: bool,
        a: &Account,
    ) -> Vec<Row> {
        let w = |en: &'static str| word(lang, en);
        let row = sync_row;
        let waiting = |r: &str| self.is_waiting(r);
        let armed = |r: &str| self.armed == r && now < self.armed_until;
        let mut rows = Vec::new();
        let open = self.open == a.id;
        let is_drive = a.id == self.config.drive;
        let value = if is_drive && self.needs_sign_in(shown, auth_lost) {
            w("Sign in again")
        } else {
            self.uses(lang, a)
        };
        rows.push(row(
            format!("gacct:{}", a.id),
            a.email.clone(),
            Kind::Account,
            open,
            value,
        ));
        if !is_drive {
            let id = format!("gacct-drive:{}", a.id);
            let v = if armed(&id) {
                wf(
                    lang,
                    "Press again: Drive sync moves to {}. This PC's memos and tasks join that Drive, settings become the ones kept there (if any); nothing leaves the old one.",
                    &a.email,
                )
            } else {
                String::new()
            };
            let label = if waiting(&id) {
                w("Waiting for the browser (press to cancel)")
            } else {
                w("Use for Drive sync")
            };
            rows.push(row(id, label, Kind::Action, open, v));
        }
        let again = format!("gacct-again:{}", a.id);
        let label = if waiting(&again) {
            w("Waiting for the browser (press to cancel)")
        } else {
            w("Sign in again")
        };
        rows.push(row(again, label, Kind::Action, open, String::new()));
        let id = format!("gacct-remove:{}", a.id);
        let v = if !armed(&id) {
            String::new()
        } else if is_drive {
            w("Press again to remove. Drive sync turns off; nothing is deleted.")
        } else {
            w("Press again to remove. What it syncs stops; nothing is deleted.")
        };
        rows.push(row(id, w("Remove from this PC"), Kind::Action, open, v));
        rows
    }

    /// The "Last sync" line.
    fn status_text(&self, lang: &str, now: i64, shown: &Shown, running: bool) -> String {
        let w = |en: &'static str| word(lang, en);
        if let Some(e) = self.problem.strip_prefix("in:") {
            wf(
                lang,
                "Google sign-in failed: {}",
                &word(lang, short_error(e)),
            )
        } else if let Some(e) = self.problem.strip_prefix("out:") {
            wf(lang, "Could not remove the account: {}", e)
        } else if let Some(e) = self.problem.strip_prefix("drive:") {
            wf(lang, "Could not change the Drive account: {}", e)
        } else if self.signing_in() {
            w("Signing in to Google…")
        } else if self.busy() {
            w("Working…")
        } else if !self.config.google {
            if self.config.accounts.is_empty() {
                w("Not signed in")
            } else {
                w("No Drive account")
            }
        } else if !self.config.settings {
            w("Off")
        } else if running {
            w("Syncing…")
        } else {
            match shown {
                Shown::SignIn => w("Sign in to Google again"),
                Shown::Failed(e) => wf(lang, "Sync failed: {}", &word(lang, short_error(e))),
                Shown::Synced(at) => wf(lang, "Synced {}", &ago(lang, now - at)),
                Shown::Hidden => w("Not synced yet"),
            }
        }
    }

    fn sync_rows(
        &self,
        lang: &str,
        now: i64,
        shown: &Shown,
        running: bool,
        auth_lost: bool,
    ) -> Vec<Row> {
        let w = |en: &'static str| word(lang, en);
        let row = sync_row;
        let gap = row(
            String::new(),
            String::new(),
            Kind::Gap,
            false,
            String::new(),
        );
        if !self.client && self.config.accounts.is_empty() {
            return vec![
                gap,
                row(
                    "sync-account".into(),
                    w("Google Drive sync"),
                    Kind::Info,
                    false,
                    w("Google sign-in is not available in this build"),
                ),
            ];
        }
        let waiting = |r: &str| self.is_waiting(r);
        let mut rows = vec![gap];
        if self.config.accounts.is_empty() {
            let v = if waiting("sync-account") {
                w("Waiting for the browser (press to cancel)")
            } else {
                w("Sign in")
            };
            rows.push(row(
                "sync-account".into(),
                w("Google account"),
                Kind::Choice,
                false,
                v,
            ));
        }
        for account in &self.config.accounts {
            rows.extend(self.account_rows(lang, now, shown, auth_lost, account));
        }
        if !self.config.accounts.is_empty() {
            let label = if waiting("gacct-add") {
                w("Waiting for the browser (press to cancel)")
            } else {
                w("Add a Google account")
            };
            rows.push(row(
                "gacct-add".into(),
                label,
                Kind::Button,
                false,
                String::new(),
            ));
        }
        let status = self.status_text(lang, now, shown, running);
        rows.push(row(
            "sync-settings".into(),
            w("Sync settings and history"),
            Kind::Toggle,
            self.settings() || waiting("sync-account"),
            String::new(),
        ));
        rows.push(row(
            "sync-status".into(),
            w("Last sync"),
            Kind::Info,
            false,
            status,
        ));
        rows
    }

    /// The shared row after the app's own: "Sync now" with a Drive account.
    #[must_use]
    pub fn tail(&self, lang: &str) -> Vec<Row> {
        if self.config.google && !self.busy() {
            vec![Row {
                id: "sync-now".into(),
                label: word(lang, "Sync now"),
                kind: Kind::Button,
                on: false,
                value: String::new(),
            }]
        } else {
            Vec::new()
        }
    }
}

/// A row the panel handles whole (an account `gacct…`, the log `logs-…`):
/// the app sends it to [`Panel::press`].
#[must_use]
pub fn is_account_row(id: &str) -> bool {
    id.starts_with("gacct") || id.starts_with("logs-")
}

/// Removes an account from this PC; when it was the Drive account, every
/// part's sync state is forgotten too (as signing out did).
///
/// # Errors
///
/// A message when the account is unknown or the accounts cannot be saved.
pub fn remove_account(p: &Paths, id: &str) -> Result<Removed, String> {
    account::remove(p, id, &forget_parts)
}

/// Makes `id` the Drive account and forgets every part's sync state, so
/// each part starts over as a first sync with that Drive (inside the sync
/// lock). Todo's Google Tasks pairs follow on Todo's next run
/// (`gtasks::service::follow_drive`).
///
/// # Errors
///
/// A message when the account is unknown or the settings cannot be saved.
pub fn use_for_drive(p: &Paths, id: &str) -> Result<(), String> {
    account::set_drive(p, id, &|p, _, _| forget_parts(p))
}

/// A sign-in again: nothing more to turn on.
fn keep(_: &Paths) {}

/// Signs out of the Suite and forgets every part's sync state here, so the
/// next sign-in starts each part over as a first sync (a union). Nothing on
/// Drive or in the data folders is deleted.
///
/// # Errors
///
/// A message when the sign-in cannot be forgotten.
pub fn sign_out_all(p: &Paths) -> Result<(), String> {
    account::sign_out(p, &forget_parts)
}

/// Each part's sync state, as `glasslet-cli sync off` clears it: the
/// settings' base, Memo's state file, and Todo's documents as
/// `glasslet_todo_sync::service::clear` does (its account and folder are
/// kept: a sign-in as someone else is still asked about). Done by file here
/// so Calc and Clock need not carry the Todo sync engine; the test checks it
/// against Todo's own `State`.
pub fn forget_parts(p: &Paths) {
    crate::clear_state(p);
    let _ = std::fs::remove_file(p.state("memo").join("sync-google.json"));
    let todo = p.state("todo");
    let _ = std::fs::remove_dir_all(todo.join("sync-base"));
    let _ = std::fs::remove_dir_all(todo.join("sync-base-prev"));
    let file = todo.join(TODO_STATE);
    if let Some(serde_json::Value::Object(o)) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        let mut keep = serde_json::Map::new();
        keep.insert("v".into(), 1.into());
        for k in ["root", "account"] {
            if let Some(v) = o.get(k) {
                keep.insert(k.into(), v.clone());
            }
        }
        let _ = glasslet_shell::paths::write_atomic(
            &file,
            &(serde_json::Value::Object(keep).to_string() + "\n"),
        );
    }
}

/// Todo's sync state file (`glasslet_todo_sync::state::FILE`).
const TODO_STATE: &str = "sync-drive.json";

/// A Google OAuth client: the Suite's file or the built-in one (`Some(None)`),
/// else the newest `client_secret_*.json` in Downloads (a desktop's first
/// sign-in, MEMO-SYNC-DESIGN §3). Files only.
pub fn client_text(p: &Paths) -> Option<Option<String>> {
    if glasslet_google::oauth::has_client(&p.config_root) {
        return Some(None);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dl = PathBuf::from(home).join("Downloads");
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dl)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("client_secret")
                && std::path::Path::new(&n).extension() == Some("json".as_ref())
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    let (_, f) = found.pop()?;
    std::fs::read_to_string(f).ok().map(Some)
}

/// "n min ago" in the block's words.
#[must_use]
pub fn ago(lang: &str, ms: i64) -> String {
    let m = ms / 60_000;
    if m < 1 {
        word(lang, "just now")
    } else if m < 60 {
        wf(lang, "{} min ago", &m.to_string())
    } else {
        wf(lang, "{} h ago", &(m / 60).to_string())
    }
}

/// The block's words, the same in every app: English, or Korean when `lang`
/// is Korean (the apps' other languages fall back to English).
const WORDS: &[(&str, &str)] = &[
    ("Google Drive sync", "구글 드라이브 동기화"),
    (
        "Google sign-in is not available in this build",
        "이 빌드에서는 구글 로그인을 쓸 수 없습니다",
    ),
    ("Google account", "구글 계정"),
    ("Sign in", "로그인"),
    ("Sign in again", "다시 로그인"),
    ("Signed in", "로그인함"),
    (
        "Waiting for the browser (press to cancel)",
        "브라우저를 기다리는 중 (누르면 취소)",
    ),
    ("Sync settings and history", "설정과 기록 동기화"),
    ("Last sync", "마지막 동기화"),
    ("Open the log folder", "로그 폴더 열기"),
    ("Last run", "지난 실행"),
    (
        "Ended unexpectedly (see the log)",
        "비정상 종료됨 (로그 참고)",
    ),
    ("Sync now", "지금 동기화"),
    ("Not signed in", "로그인 안 함"),
    ("Off", "꺼짐"),
    ("Syncing…", "동기화하는 중…"),
    ("Signing in to Google…", "구글 로그인 중…"),
    ("Sign in to Google again", "구글에 다시 로그인해 주십시오"),
    ("Not synced yet", "아직 동기화 안 함"),
    ("Sync failed: {}", "동기화 실패: {}"),
    ("Synced {}", "{} 동기화함"),
    ("Google sign-in failed: {}", "구글 로그인 실패: {}"),
    ("could not reach the network", "네트워크에 연결하지 못함"),
    (
        "the browser did not come back in time",
        "브라우저에서 제때 돌아오지 않음",
    ),
    (
        "Google did not accept the sign-in",
        "구글이 로그인을 받지 않음",
    ),
    ("the server answered with an error", "서버가 오류로 답함"),
    (
        "could not write the files here",
        "이 기기에 파일을 쓰지 못함",
    ),
    (
        "an unexpected error (see the error log)",
        "예상하지 못한 오류 (오류 로그 참고)",
    ),
    (
        "Google Drive sync is on ({})",
        "구글 드라이브 동기화를 켰습니다 ({})",
    ),
    (
        "Signed in as {}, not the account asked for: added it as another account",
        "고른 계정이 아니라 {}(으)로 로그인해서 다른 계정으로 추가했습니다",
    ),
    ("Added {}", "{} 계정을 추가했습니다"),
    ("Signed in again ({})", "다시 로그인했습니다 ({})"),
    (
        "Removed {} from this PC. Nothing was deleted.",
        "이 PC에서 {} 계정을 뺐습니다. 지운 것은 없습니다.",
    ),
    (
        "Removed {} from this PC, but the keychain kept its sign-in",
        "이 PC에서 {} 계정을 뺐지만 키체인에 로그인이 남았습니다",
    ),
    (
        "Could not remove the account: {}",
        "계정을 빼지 못했습니다: {}",
    ),
    (
        "Google Drive sync now uses {}",
        "이제 {} 계정으로 드라이브 동기화를 합니다",
    ),
    (
        "Could not change the Drive account: {}",
        "드라이브 계정을 바꾸지 못했습니다: {}",
    ),
    ("Drive", "드라이브"),
    ("Calendar", "캘린더"),
    ("Google Tasks", "구글 Tasks"),
    ("Use for Drive sync", "드라이브 동기화에 쓰기"),
    (
        "Press again: Drive sync moves to {}. This PC's memos and tasks join that Drive, settings become the ones kept there (if any); nothing leaves the old one.",
        "한 번 더 누르면 드라이브 동기화를 {} 계정으로 옮깁니다. 이 PC의 메모·할 일은 그 드라이브에 합쳐지고, 설정은 그 드라이브에 있던 것으로 바뀝니다(있으면). 원래 드라이브에서 빠지는 것은 없습니다.",
    ),
    ("Remove from this PC", "이 PC에서 빼기"),
    (
        "Press again to remove. Drive sync turns off; nothing is deleted.",
        "한 번 더 누르면 뺍니다. 드라이브 동기화가 꺼지고, 지우는 것은 없습니다.",
    ),
    (
        "Press again to remove. What it syncs stops; nothing is deleted.",
        "한 번 더 누르면 뺍니다. 이 계정의 동기화가 멈추고, 지우는 것은 없습니다.",
    ),
    ("Add a Google account", "구글 계정 추가"),
    ("Working…", "처리하는 중…"),
    ("No Drive account", "드라이브 계정 없음"),
    ("just now", "방금"),
    ("{} min ago", "{}분 전"),
    ("{} h ago", "{}시간 전"),
    // The apps' own part rows (same words where they share a meaning).
    ("Sync memos", "메모 동기화"),
    ("Sync tasks", "할 일 동기화"),
    ("Memos", "메모"),
    ("Tasks", "할 일"),
];

/// One of the block's words in `lang`.
#[must_use]
pub fn word(lang: &str, en: &'static str) -> String {
    if lang.starts_with("ko")
        && let Some((_, ko)) = WORDS.iter().find(|(e, _)| *e == en)
    {
        return (*ko).to_string();
    }
    en.to_string()
}

/// An error in a few words, by kind (an English key of [`WORDS`]). The whole
/// text goes to the error log where the error is first met.
#[must_use]
pub fn short_error(e: &str) -> &'static str {
    let l = e.to_ascii_lowercase();
    if l.starts_with("network") || l.contains("network: ") {
        "could not reach the network"
    } else if l.contains("timed out waiting for the browser") {
        "the browser did not come back in time"
    } else if l.contains("sign-in failed")
        || l.contains("invalid_grant")
        || l.contains("access_denied")
    {
        "Google did not accept the sign-in"
    } else if l.contains("server answered") || l.contains("could not read the server") {
        "the server answered with an error"
    } else if l.contains("os error") || l.contains("permission denied") {
        "could not write the files here"
    } else {
        "an unexpected error (see the error log)"
    }
}

/// [`word`] with its `{}` filled.
#[must_use]
pub fn wf(lang: &str, en: &'static str, arg: &str) -> String {
    word(lang, en).replacen("{}", arg, 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glasslet_drive::account::{Key, id_of};

    fn scratch(name: &str) -> Paths {
        let d = std::env::temp_dir().join(format!(
            "glasslet-panel-{name}-{}",
            glasslet_shell::id::new()
        ));
        std::fs::create_dir_all(&d).unwrap();
        // A client file, so sign-in is available without a built-in one.
        std::fs::write(d.join("google-client.json"), "{}").unwrap();
        Paths::under(d)
    }

    /// Adds `email` as an account (the Drive account when `drive`).
    fn add(p: &Paths, email: &str, drive: bool) -> String {
        let id = id_of(email);
        set_flag(p, |c| {
            c.accounts.push(Account {
                id: id.clone(),
                email: email.into(),
                keys: vec![Key {
                    k: format!("google-{id}"),
                    scopes: vec![SCOPE_APPDATA.into()],
                }],
                tasks: false,
            });
            if drive {
                c.drive = id.clone();
            }
        })
        .unwrap();
        id
    }

    /// The browser always comes back as a@b.
    fn fake_in(
        p: &Paths,
        _c: Option<&str>,
        who: &For,
        _x: &[&str],
        _o: &dyn Fn(&str),
        _s: &AtomicBool,
    ) -> Result<Signed, String> {
        let c = Config::load(p);
        let id = id_of("a@b");
        let added = c.account(&id).is_none();
        if added {
            add(p, "a@b", false);
        }
        let drive = Config::update(p, |c| {
            if *who == For::Drive && c.drive.is_empty() {
                c.drive = id.clone();
            }
            c.drive == id
        })?;
        let asked = match who {
            For::Drive => c.drive.clone(),
            For::Account(a) => a.clone(),
            For::New => String::new(),
        };
        Ok(Signed {
            id: id.clone(),
            email: "a@b".into(),
            added,
            drive,
            other: !asked.is_empty() && asked != id,
        })
    }

    fn fake_wait(
        _p: &Paths,
        _c: Option<&str>,
        _w: &For,
        _x: &[&str],
        _o: &dyn Fn(&str),
        s: &AtomicBool,
    ) -> Result<Signed, String> {
        while !s.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("sign-in cancelled".into())
    }

    fn fake_remove(p: &Paths, id: &str) -> Result<Removed, String> {
        Config::update(p, |c| {
            let email = c.account(id).map(|a| a.email.clone()).unwrap_or_default();
            let was_drive = c.drive == id;
            c.accounts.retain(|a| a.id != id);
            Removed {
                email,
                was_drive,
                kept: Vec::new(),
            }
        })
    }

    fn cx() -> Ctx {
        Ctx {
            open: |_| {},
            after: settings_on,
            auth_lost: false,
            extra: &[],
        }
    }

    fn settle(p: &mut Panel) {
        for _ in 0..400 {
            p.poll(0);
            if !p.busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the job never ended");
    }

    fn has_client(p: &Paths) -> bool {
        glasslet_google::oauth::has_client(&p.config_root)
    }

    fn ids(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| r.id.clone()).collect()
    }

    static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn fake_in_asking(
        paths: &Paths,
        client: Option<&str>,
        who: &For,
        scopes: &[&str],
        open: &dyn Fn(&str),
        cancel: &AtomicBool,
    ) -> Result<Signed, String> {
        *ASKED.lock().unwrap() = scopes.iter().map(ToString::to_string).collect();
        fake_in(paths, client, who, scopes, open, cancel)
    }

    #[test]
    fn only_the_app_that_adds_a_scope_asks_for_it() {
        let p = scratch("extra");
        if !has_client(&p) {
            return;
        }
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in_asking, fake_remove);
        assert_eq!(a.start_sign_in(&cx(), settings_on), Pressed::Started);
        settle(&mut a);
        assert!(
            ASKED.lock().unwrap().is_empty(),
            "Memo, Calc, Clock, Day add nothing"
        );
        let todo = Ctx {
            extra: &["tasks"],
            ..cx()
        };
        assert_eq!(a.start_sign_in(&todo, settings_on), Pressed::Started);
        settle(&mut a);
        assert_eq!(
            *ASKED.lock().unwrap(),
            ["tasks"],
            "Todo's Drive sign-in adds Google Tasks"
        );
    }

    #[test]
    fn the_settings_switch_signs_in_then_turns_on_and_off_alone() {
        let p = scratch("switch");
        if !has_client(&p) {
            return; // the client file name differs: nothing to start
        }
        set_flag(&p, |c| c.settings = false).unwrap();
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Started);
        settle(&mut a);
        assert!(
            a.signed_in() && a.settings(),
            "the first account is the Drive account; settings on"
        );
        assert_eq!(
            a.take_news("en"),
            Some((false, "Google Drive sync is on (a@b)".into()))
        );
        set_flag(&p, |c| c.memos = true).unwrap();
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Changed);
        let c = Config::load(&p);
        assert!(
            c.google && !c.settings && c.memos,
            "off turns only the settings part off"
        );
    }

    #[test]
    fn removing_asks_for_a_second_press_and_says_what_stops() {
        let p = scratch("out");
        let id = add(&p, "a@b", true);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        let rm = format!("gacct-remove:{id}");
        assert_eq!(
            a.press(&format!("gacct:{id}"), 1_000, &cx()),
            Pressed::Changed
        );
        let rows = a.head("en", 1_000, &Shown::Hidden, false, false);
        assert!(
            rows.iter().any(|r| r.id == rm && r.on),
            "its actions are open"
        );
        assert_eq!(a.press(&rm, 1_000, &cx()), Pressed::Armed);
        let rows = a.head("en", 1_000, &Shown::Hidden, false, false);
        assert_eq!(
            rows.iter().find(|r| r.id == rm).unwrap().value,
            "Press again to remove. Drive sync turns off; nothing is deleted."
        );
        // Too late: asks again.
        assert_eq!(a.press(&rm, 1_000 + ARM_MS, &cx()), Pressed::Armed);
        assert_eq!(a.press(&rm, 2_000 + ARM_MS, &cx()), Pressed::Started);
        settle(&mut a);
        assert!(!a.signed_in() && a.config.accounts.is_empty());
        assert_eq!(
            a.take_news("en"),
            Some((
                false,
                "Removed a@b from this PC. Nothing was deleted.".into()
            ))
        );
        assert_eq!(a.take_news("en"), None, "told once");
        assert_eq!(
            ids(&a.head("en", 0, &Shown::Hidden, false, false))[1],
            "sync-account",
            "no account: one sign-in row"
        );
    }

    #[test]
    fn moving_drive_sync_asks_twice_only_when_one_is_set() {
        let p = scratch("drive");
        let a_id = add(&p, "a@x", false);
        let b_id = add(&p, "b@y", false);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        // No Drive account yet: the first choice needs no second press.
        assert_eq!(
            a.press(&format!("gacct-drive:{a_id}"), 0, &cx()),
            Pressed::Started
        );
        settle(&mut a);
        assert_eq!(a.config.drive, a_id);
        assert_eq!(
            a.take_news("en"),
            Some((false, "Google Drive sync now uses a@x".into()))
        );
        let mv = format!("gacct-drive:{b_id}");
        assert_eq!(a.press(&mv, 0, &cx()), Pressed::Armed);
        let w = a
            .head("ko", 0, &Shown::Hidden, false, false)
            .into_iter()
            .find(|r| r.id == mv)
            .unwrap()
            .value;
        assert!(w.contains("b@y") && w.contains("합쳐지고"), "{w}");
        assert_eq!(a.press(&mv, 1, &cx()), Pressed::Started);
        settle(&mut a);
        assert_eq!(a.config.drive, b_id);
        // The Drive account has no "use for Drive" row.
        assert!(
            !ids(&a.head("en", 0, &Shown::Hidden, false, false))
                .contains(&format!("gacct-drive:{b_id}"))
        );
    }

    /// The browser grants the asked account what was asked.
    fn fake_grant(
        p: &Paths,
        _c: Option<&str>,
        who: &For,
        x: &[&str],
        _o: &dyn Fn(&str),
        _s: &AtomicBool,
    ) -> Result<Signed, String> {
        let For::Account(id) = who else {
            return Err("not asked for an account".into());
        };
        let email = Config::update(p, |c| {
            let mut a = c.account(id).cloned().unwrap();
            a.keys.push(Key {
                k: format!("google-{id}-2"),
                scopes: x.iter().map(ToString::to_string).collect(),
            });
            c.accounts.retain(|b| b.id != *id);
            c.accounts.push(a.clone());
            a.email
        })?;
        Ok(Signed {
            id: id.clone(),
            email,
            added: false,
            drive: false,
            other: false,
        })
    }

    #[test]
    fn a_drive_choice_without_the_app_folder_asks_google_first() {
        let p = scratch("grant");
        let id = id_of("c@z");
        set_flag(&p, |c| {
            c.accounts.push(Account {
                id: id.clone(),
                email: "c@z".into(),
                keys: vec![Key {
                    k: format!("google-{id}"),
                    scopes: vec![account::SCOPE_TASKS.into()],
                }],
                tasks: false,
            });
        })
        .unwrap();
        let mut a = Panel::with_fakes(Some(p.clone()), fake_grant, fake_remove);
        assert_eq!(
            a.press(&format!("gacct-drive:{id}"), 0, &cx()),
            Pressed::Started
        );
        settle(&mut a);
        assert_eq!(a.config.drive, id);
        assert!(a.config.account(&id).unwrap().has(SCOPE_APPDATA));
    }

    #[test]
    fn a_waiting_sign_in_is_cancelled_by_the_same_row() {
        let p = scratch("cancel");
        if !has_client(&p) {
            return;
        }
        let mut a = Panel::with_fakes(Some(p.clone()), fake_wait, fake_remove);
        assert_eq!(a.press("sync-account", 0, &cx()), Pressed::Started);
        assert!(a.signing_in());
        assert_eq!(
            a.head("en", 0, &Shown::Hidden, false, false)[1].value,
            "Waiting for the browser (press to cancel)"
        );
        assert_eq!(a.press("sync-account", 0, &cx()), Pressed::Cancelled);
        settle(&mut a);
        assert!(a.problem.is_empty(), "a cancel is no error");
        assert_eq!(a.take_news("en"), None, "nor a toast");
        assert!(!a.signed_in());
    }

    #[test]
    fn adding_an_account_that_is_already_here_keeps_one_row() {
        let p = scratch("add");
        if !has_client(&p) {
            return;
        }
        add(&p, "a@b", true);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        assert_eq!(a.press("gacct-add", 0, &cx()), Pressed::Started);
        settle(&mut a);
        assert_eq!(a.config.accounts.len(), 1);
        assert_eq!(
            a.take_news("en"),
            Some((false, "Signed in again (a@b)".into()))
        );
        // "Sign in again" for another account that comes back as a@b: told.
        let c_id = add(&p, "c@d", false);
        a.poll(0);
        assert_eq!(
            a.press(&format!("gacct-again:{c_id}"), 0, &cx()),
            Pressed::Started
        );
        settle(&mut a);
        assert!(
            a.take_news("en")
                .is_some_and(|(bad, w)| bad && w.contains("not the account asked for"))
        );
    }

    #[test]
    fn another_apps_change_shows_at_the_next_poll() {
        let p = scratch("other");
        add(&p, "a@b", true);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        let mut b = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        a.poll(0);
        b.poll(0);
        let on = !b.settings();
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Changed);
        // Times can be equal within a coarse clock: force the read like a later tick would.
        b.stamp = Stamp::Unread;
        assert!(b.poll(0));
        assert_eq!(b.settings(), on);
    }

    #[test]
    fn no_client_is_one_line() {
        let d =
            std::env::temp_dir().join(format!("glasslet-panel-none-{}", glasslet_shell::id::new()));
        let p = Paths::under(d);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_remove);
        // Without any client (built-in or given), and no Downloads file.
        a.client = false;
        let rows = a.head("ko", 0, &Shown::Hidden, false, false);
        assert_eq!(ids(&rows), ["", "sync-account", "logs-open"]);
        assert_eq!(rows[1].value, "이 빌드에서는 구글 로그인을 쓸 수 없습니다");
        assert_eq!(a.tail("ko").len(), 0);
    }

    #[test]
    fn rows_are_in_one_order_with_one_wording() {
        let p = scratch("rows");
        let a_id = add(&p, "a@b", true);
        let c_id = add(&p, "c@d", false);
        set_flag(&p, |c| c.todo_sync.gtasks = true).unwrap();
        let a = Panel::with_fakes(Some(p), fake_in, fake_remove);
        let r = a.head("ko", 120_000, &Shown::Synced(0), false, false);
        let want: Vec<String> = [
            "",
            &format!("gacct:{a_id}"),
            &format!("gacct-again:{a_id}"),
            &format!("gacct-remove:{a_id}"),
            &format!("gacct:{c_id}"),
            &format!("gacct-drive:{c_id}"),
            &format!("gacct-again:{c_id}"),
            &format!("gacct-remove:{c_id}"),
            "gacct-add",
            "sync-settings",
            "sync-status",
            "logs-open",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(ids(&r), want);
        assert_eq!(
            (r[1].label.as_str(), r[1].value.as_str()),
            ("a@b", "드라이브 · 구글 Tasks")
        );
        assert!(
            r.iter().filter(|x| x.kind == Kind::Action).all(|x| !x.on),
            "actions shut"
        );
        assert_eq!(r[10].value, "2분 전 동기화함");
        assert_eq!(a.tail("en")[0].label, "Sync now");
        // A stopped sign-in shows on the Drive account while the settings part is on.
        assert_eq!(
            a.head("en", 0, &Shown::SignIn, false, false)[1].value,
            "Sign in again"
        );
        let mut a = a;
        a.config.settings = false;
        assert_eq!(
            a.head("en", 0, &Shown::SignIn, false, false)[1].value,
            "Drive · Google Tasks"
        );
    }

    #[test]
    fn sign_in_again_is_what_the_press_does() {
        let p = scratch("again");
        set_flag(&p, |c| c.settings = true).unwrap();
        let id = add(&p, "a@b", true);
        let mut a = Panel::with_fakes(Some(p), fake_in, fake_remove);
        let shown = Shown::SignIn;
        assert_eq!(
            a.head("en", 0, &shown, false, false)[1].value,
            "Sign in again"
        );
        assert_eq!(
            a.press(&format!("gacct-again:{id}"), 0, &cx()),
            Pressed::Started
        );
        settle(&mut a);
        assert_eq!(a.sign_ins, 1, "a sign-in that went well is counted");
        assert_eq!(
            a.take_news("en"),
            Some((false, "Signed in again (a@b)".into()))
        );
    }

    #[test]
    fn forgetting_parts_clears_todo_like_its_own_clear() {
        use glasslet_todo_sync::state::{DocState, FILE};
        assert_eq!(FILE, TODO_STATE);
        let p = scratch("forget");
        let todo = p.state("todo");
        std::fs::create_dir_all(todo.join("sync-base")).unwrap();
        let mut st = glasslet_todo_sync::State {
            root: "/r".into(),
            account: "a@b".into(),
            last_ok: 5,
            aside: 3,
            frozen: vec!["x".into()],
            ..Default::default()
        };
        st.docs.insert(
            "x".into(),
            DocState {
                id: "1".into(),
                ..Default::default()
            },
        );
        st.save(&todo).unwrap();
        std::fs::create_dir_all(p.state("memo")).unwrap();
        std::fs::write(p.state("memo").join("sync-google.json"), "{}").unwrap();
        forget_parts(&p);
        let st = glasslet_todo_sync::State::load(&todo);
        assert_eq!((st.root.as_str(), st.account.as_str()), ("/r", "a@b"));
        assert!(st.docs.is_empty() && st.last_ok == 0 && st.aside == 0 && st.frozen.is_empty());
        assert!(!todo.join("sync-base").exists());
        assert!(!p.state("memo").join("sync-google.json").exists());
    }

    #[test]
    fn a_later_sign_in_keeps_the_scopes_granted_before() {
        let saved = vec![
            account::SCOPE_TASKS.to_string(),
            "https://example/extra".to_string(),
        ];
        let s = account::wanted_scopes(&saved, &[]);
        assert!(
            s.iter().any(|x| x == "https://example/extra")
                && s.iter().any(|x| x == account::SCOPE_TASKS)
        );
    }

    #[test]
    fn errors_show_in_a_few_words() {
        assert_eq!(
            wf(
                "ko",
                "Google sign-in failed: {}",
                &word(
                    "ko",
                    short_error("network: io: Permission denied (os error 13)")
                )
            ),
            "구글 로그인 실패: 네트워크에 연결하지 못함"
        );
        assert_eq!(short_error("network: dns"), "could not reach the network");
        assert_eq!(
            short_error("timed out waiting for the browser"),
            "the browser did not come back in time"
        );
        assert_eq!(
            short_error("sign-in failed: invalid_grant"),
            "Google did not accept the sign-in"
        );
        assert_eq!(
            short_error("server answered 500: x"),
            "the server answered with an error"
        );
        assert_eq!(
            short_error("odd"),
            "an unexpected error (see the error log)"
        );
        for k in [
            "could not reach the network",
            "the browser did not come back in time",
            "Google did not accept the sign-in",
            "the server answered with an error",
            "could not write the files here",
            "an unexpected error (see the error log)",
        ] {
            assert_ne!(word("ko", k), k, "{k} has Korean");
        }
    }
}
