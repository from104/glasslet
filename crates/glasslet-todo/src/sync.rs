//! Google Drive sync in the app (TODO-SYNC-DESIGN §11, §14). The network
//! work runs on a thread and never holds Todo's lock while it talks to
//! Drive; what it writes reaches the window as an outside change (the
//! one-second check). Syncs at start, 5 s after a write here or by another
//! app (Clock, Day, the CLI), every 3 minutes, when the window gains focus
//! 30 s or more after the last try, and on F5 or the cloud button; backs
//! off after errors; never retries a sign-in that stopped.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use glasslet_todo_sync::Report;
use glasslet_todo_sync::glasslet_drive::{Config, Paths, account};
use glasslet_todo_sync::gtasks::service as gtasks;
use glasslet_todo_sync::service;
use slint::SharedString;

use crate::i18n::{t, tf};
use crate::{Shared, now_ms};

const EVERY: i64 = 3 * 60_000;
const AFTER_WRITE: i64 = 5_000;
const MAX_WAIT: i64 = 30 * 60_000;
/// A focus syncs when the last try is at least this old (TODO-SYNC-DESIGN §14).
const FOCUS_GAP: i64 = 30_000;

#[allow(clippy::large_enum_variant)]
enum Msg {
    Synced { manual: bool, out: Result<(Report, Option<glasslet_todo_sync::gtasks::Report>), String> },
    SignedIn(Result<String, String>),
    /// Google Tasks access asked for and the mirror turned on.
    TasksOn(Result<(), String>),
    SignedOut(Result<(), String>),
}

#[derive(Default)]
pub struct Sync {
    rx: Option<Receiver<Msg>>,
    paths: Option<Paths>,
    /// Google sync on and tasks part of it (sync.json).
    pub on: bool,
    /// Signed in (tasks may be off).
    pub google: bool,
    pub email: String,
    next: i64,
    fails: u32,
    /// When the last sync started (the focus rule counts from it).
    last_try: i64,
    /// The data folders' modification times last seen.
    seen: Option<(Option<SystemTime>, Option<SystemTime>)>,
    dirty_at: Option<i64>,
    pub error: String,
    pub auth: bool,
    pub last_ok: i64,
    pub signing_in: bool,
    /// Set to stop waiting for the browser.
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Losing values kept by merges so far.
    pub aside: usize,
    /// Also shown in Google Tasks (TODO-SYNC-DESIGN §12).
    pub gtasks: bool,
    /// The mirror's last word: an error, or why it turned itself off.
    pub gtasks_note: String,
    pub gtasks_last: i64,
}

impl Sync {
    /// Files only: the keychain is read by the sync thread.
    pub fn load() -> Sync {
        let paths = Paths::default_places();
        let mut s = Sync { paths: paths.clone(), ..Sync::default() };
        if let Some(p) = &paths {
            let c = Config::load(p);
            let st = glasslet_todo_sync::State::load(&service::state_dir(p));
            s.google = c.google;
            s.on = c.google && c.todo;
            s.email = c.email;
            s.last_ok = st.last_ok;
            s.error = st.last_error;
            s.aside = st.aside;
            let g = gtasks::status(p);
            s.gtasks = g.on;
            s.gtasks_last = g.last_ok;
            s.gtasks_note = if g.on { g.last_error } else { g.off_note };
        }
        s
    }
}

/// Something syncs: Drive's tasks, or only the Google Tasks mirror (S9).
fn runs(s: &Sync) -> bool {
    s.on || (s.google && s.gtasks)
}

fn stamps(app: &Shared) -> (Option<SystemTime>, Option<SystemTime>) {
    let a = app.borrow();
    let r = a.store.roots();
    (glasslet_shell::paths::mtime(&r.lists()), glasslet_shell::paths::mtime(&r.trash()))
}

/// The header's cloud and its words.
pub fn show(app: &Shared) {
    let a = app.borrow();
    let s = &a.sync;
    // 0 off, 1 syncing, 2 fine, 3 failed, 4 sign in again.
    let (state, note) = if s.signing_in {
        (1, t("Signing in to Google…").to_string())
    } else if !runs(s) {
        (0, String::new())
    } else if s.rx.is_some() {
        (1, t("Syncing…").to_string())
    } else if s.auth {
        (4, t("Sign in to Google again").to_string())
    } else if !s.error.is_empty() {
        (3, tf("Sync failed: {}", &[&s.error]))
    } else if let Some((state, n)) = settings_problem(&a.settings_sync.shown()) {
        // The tasks are fine; the settings sync is not (quietly here).
        (state, n)
    } else if s.last_ok > 0 {
        (2, tf("Synced {}", &[&ago(now_ms() - s.last_ok)]))
    } else {
        (2, t("Sync now").to_string())
    };
    a.ui.set_sync_state(state);
    a.ui.set_sync_note(SharedString::from(format!("{note} (F5)")));
}

/// The settings row's words.
pub fn summary(s: &Sync) -> String {
    if s.signing_in {
        return t("Signing in to Google…").to_string();
    }
    if !s.on {
        return t("Off").to_string();
    }
    if s.rx.is_some() {
        t("Syncing…").to_string()
    } else if s.auth {
        t("Sign in to Google again").to_string()
    } else if !s.error.is_empty() {
        tf("Sync failed: {}", &[&s.error])
    } else if s.last_ok > 0 {
        tf("Synced {}", &[&ago(now_ms() - s.last_ok)])
    } else {
        t("Not synced yet").to_string()
    }
}

/// The settings sync's words (SUITE-SYNC-DESIGN §6): `(a problem, words)`;
/// none while off, offline or never synced.
pub fn settings_note(shown: &glasslet_settings_sync::auto::Shown) -> Option<(bool, String)> {
    use glasslet_settings_sync::auto::Shown;
    match shown {
        Shown::Hidden => None,
        Shown::Synced(at) => Some((false, tf("Synced {}", &[&ago(now_ms() - at)]))),
        Shown::SignIn => Some((true, t("Sign in to Google again").to_string())),
        Shown::Failed(e) => Some((true, tf("Sync failed: {}", &[e]))),
    }
}

/// A settings-sync problem as the header's state and words.
fn settings_problem(shown: &glasslet_settings_sync::auto::Shown) -> Option<(i32, String)> {
    let state = if *shown == glasslet_settings_sync::auto::Shown::SignIn { 4 } else { 3 };
    settings_note(shown).filter(|(bad, _)| *bad).map(|(_, n)| (state, n))
}

fn ago(ms: i64) -> String {
    let m = ms / 60_000;
    if m < 1 {
        t("just now").to_string()
    } else if m < 60 {
        tf("{} min ago", &[&m.to_string()])
    } else {
        tf("{} h ago", &[&(m / 60).to_string()])
    }
}

fn back_off(s: &mut Sync) {
    s.fails += 1;
    // 3, 6, 12 … 30 minutes.
    s.next = now_ms() + glasslet_shell::time::retry_wait(EVERY, s.fails, MAX_WAIT);
}

/// Whether a regained focus syncs: on, not paused for a sign-in, none
/// running, not backing off after an error, and the last try 30 s or more
/// ago (counted from the try, so a failing sync is not hammered).
pub fn should_sync_on_focus(now: i64, last_try: i64, running: bool, can: bool, backing_off: bool) -> bool {
    can && !running && !backing_off && now - last_try >= FOCUS_GAP
}

/// The window gained focus: sync when the rule says so.
pub fn on_focus(app: &Shared) {
    let go = {
        let a = app.borrow();
        let s = &a.sync;
        should_sync_on_focus(now_ms(), s.last_try, s.rx.is_some(), runs(s) && !s.auth, s.fails > 0 && now_ms() < s.next)
    };
    if go {
        start(app, false, false, false);
    }
}

/// Every second (the beat): a finished sync, a write to send, the next run.
pub fn tick(app: &Shared) {
    let msg = {
        let mut a = app.borrow_mut();
        match a.sync.rx.as_ref().map(|r| r.try_recv()) {
            Some(Ok(m)) => {
                a.sync.rx = None;
                Some(m)
            }
            Some(Err(TryRecvError::Disconnected)) => {
                a.sync.rx = None;
                a.sync.signing_in = false;
                a.sync.error = t("the sync stopped").to_string();
                back_off(&mut a.sync);
                None
            }
            _ => None,
        }
    };
    if let Some(m) = msg {
        finished(app, m);
    }
    let now = now_ms();
    let st = stamps(app);
    let due = {
        let mut a = app.borrow_mut();
        let s = &mut a.sync;
        if s.seen != Some(st) {
            // A write while a sync runs is sent too (5 s after it ends).
            if s.seen.is_some() {
                s.dirty_at = Some(now);
            }
            s.seen = Some(st);
        }
        runs(s) && !s.auth && s.rx.is_none() && (now >= s.next || s.dirty_at.is_some_and(|d| now - d >= AFTER_WRITE))
    };
    // The settings run holds the same Suite lock: one at a time.
    if due && !app.borrow().settings_sync.running() {
        start(app, false, false, false);
    } else if now % 30_000 < 1_000 {
        show(app); // "n min ago" moves on
    }
    let changed = {
        let mut a = app.borrow_mut();
        let hold = a.sync.rx.is_some();
        a.settings_sync.tick(now, hold)
    };
    if changed {
        show(app);
        refresh_settings(app);
    }
}

/// What sync.json says now (another app may have changed it).
fn take_config(s: &mut Sync, c: &Config) {
    if s.email != c.email || s.google != c.google {
        s.auth = false;
    }
    s.google = c.google;
    s.on = c.google && c.todo;
    s.gtasks = c.google && c.gtasks;
    s.email = c.email.clone();
}

/// The question before a stopped sync goes on: the many tasks to the
/// trash when that is the stop, else the stop's own words.
fn deletes_text(r: &Report, why: &str) -> String {
    if r.trash_stop { tf("This sync sends {} tasks to the trash.", &[&r.to_trash.to_string()]) } else { tf("The sync stopped to ask first: {}", &[why]) }
}

/// The Google button: sign out, or sign in (again, when it stopped working).
pub fn google_button(google: bool, auth: bool) -> (&'static str, bool) {
    match (google, auth) {
        (true, false) => ("Sign out of Google (all Glasslet apps)", false),
        (true, true) => ("Sign in to Google again", true),
        (false, _) => ("Sign in to Google", true),
    }
}

/// A sign-in that ended because the person cancelled it (no error to show).
fn was_cancelled<T>(r: &Result<T, String>) -> bool {
    matches!(r, Err(e) if e.contains("cancelled"))
}

/// The settings button's words: while the browser is open, cancelling.
pub fn google_label(s: &Sync) -> &'static str {
    if s.signing_in { "Cancel sign-in" } else { google_button(s.google, s.auth).0 }
}

/// Stops waiting for the browser (button, Esc, closing). False when no sign-in waits.
pub fn cancel_sign_in(app: &Shared) -> bool {
    let mut a = app.borrow_mut();
    if !a.sync.signing_in {
        return false;
    }
    if let Some(c) = a.sync.cancel.take() {
        c.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    true
}

/// Sync now (F5, the cloud, settings, a question's yes).
pub fn start(app: &Shared, manual: bool, allow_deletes: bool, join_account: bool) {
    let paths = {
        let mut a = app.borrow_mut();
        if a.sync.rx.is_some() {
            if manual {
                a.toast(t("Already syncing"), 0, "");
            }
            return;
        }
        // The CLI, Memo or Settings may have signed out or in meanwhile.
        if let Some(p) = a.sync.paths.clone() {
            take_config(&mut a.sync, &Config::load(&p));
        }
        if !runs(&a.sync) {
            if manual {
                a.toast(t("Google Drive sync is off (Settings)"), 0, "");
            }
            return;
        }
        let Some(p) = a.sync.paths.clone() else { return };
        a.sync.dirty_at = None;
        a.sync.next = now_ms() + EVERY;
        a.sync.last_try = now_ms();
        if manual {
            a.sync.auth = false;
            a.settings_sync.soon();
        }
        p
    };
    // What is typed in the panel or a row is written first: the sync takes it along.
    crate::tree_ui::flush_inline(app);
    crate::flush_detail(app);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = service::sync_all(&paths, allow_deletes, join_account);
        let _ = tx.send(Msg::Synced { manual, out });
    });
    app.borrow_mut().sync.rx = Some(rx);
    show(app);
    refresh_settings(app);
}

fn finished(app: &Shared, m: Msg) {
    match m {
        Msg::Synced { manual, out } => {
            // A write here the sync did not make (it wrote nothing) is sent next.
            let wrote = matches!(&out, Ok((r, _)) if r.changed);
            let before = stamps(app);
            let mut a = app.borrow_mut();
            match out {
                Ok((r, m)) => {
                    if let Some(m) = &m {
                        gtasks_finished(&mut a, m, manual);
                    }
                    // Tasks' Drive sync off, the mirror on: the mirror's
                    // result is the sync's (state, back-off, done) (agy review #12).
                    let (m_auth, m_err) = match (&m, a.sync.on) {
                        (Some(m), false) => (m.auth, m.errors.first().cloned().or_else(|| m.blocked.clone()).or_else(|| if m.auth { None } else { m.off.clone() })),
                        _ => (false, None),
                    };
                    let auth = r.auth || m_auth;
                    a.sync.auth = auth;
                    if let Some(c) = &r.clock {
                        a.sync.error = c.clone();
                        a.toast(t("Set this PC's clock: it is more than a day off, so tasks do not sync."), 1, "");
                    } else if (r.join || r.blocked.is_some()) && !a.confirm.is_empty() {
                        // Another question is open: this one comes again at the next run.
                        a.sync.error = r.blocked.clone().unwrap_or_default();
                    } else if r.join {
                        a.sync.error = r.blocked.clone().unwrap_or_default();
                        let n = a.store.all_tasks().count();
                        let email = a.sync.email.clone();
                        a.confirm = "sync-join".into();
                        a.ui.set_confirm_title(t("Join another Google account?").into());
                        a.ui.set_confirm_text(tf("This PC's {} tasks are joined with the Drive of {}.", &[&n.to_string(), &email]).into());
                        a.ui.set_confirm_danger(false);
                        a.ui.set_confirm_yes(false);
                        a.ui.set_confirm_id("sync-join".into());
                    } else if let (Some(b), true) = (&r.blocked, r.can_allow) {
                        a.sync.error = b.clone();
                        let text = deletes_text(&r, b);
                        a.confirm = "sync-deletes".into();
                        a.ui.set_confirm_title(t("Go on with the sync?").into());
                        a.ui.set_confirm_text(text.into());
                        a.ui.set_confirm_danger(true);
                        a.ui.set_confirm_yes(false);
                        a.ui.set_confirm_id("sync-deletes".into());
                    } else if auth {
                        a.sync.error = t("Google sign-in stopped working").to_string();
                        a.toast(t("Sign in to Google again to keep syncing (Settings)."), 1, "");
                    } else if let Some(e) = r.errors.first().cloned().or_else(|| m_err.clone()) {
                        a.sync.error = e.clone();
                        // The mirror's own toast said it already.
                        if manual && !r.errors.is_empty() {
                            let msg = tf("Sync failed: {}", &[&e]);
                            a.toast(&msg, 1, "");
                        }
                    } else {
                        a.sync.error.clear();
                        a.sync.last_ok = now_ms();
                    }
                    if !r.aside.is_empty() {
                        a.sync.aside += r.aside.len();
                        a.toast(t("Merged edits from two PCs; the other values are kept (Settings › Kept values)"), 0, "");
                    }
                    if !r.restored_lists.is_empty() {
                        a.toast(t("A deleted list came back (edited on another PC)"), 0, "");
                    }
                    if !r.same_names.is_empty() && manual {
                        let msg = tf("Two lists have the same name: {}", &[&r.same_names.join(", ")]);
                        a.toast(&msg, 0, "");
                    }
                    if !r.frozen.is_empty() && manual {
                        let msg = tf("{} files left alone (glasslet-cli todo sync status)", &[&r.frozen.len().to_string()]);
                        a.toast(&msg, 1, "");
                    }
                    if let Some(w) = &r.clock_warn
                        && manual
                    {
                        let msg = tf("Sync: {}", &[w]);
                        a.toast(&msg, 0, "");
                    }
                    if r.ok() && !auth && m_err.is_none() {
                        a.sync.fails = 0;
                        a.ui.invoke_sync_done();
                    } else if !auth {
                        back_off(&mut a.sync);
                    }
                }
                Err(e) => {
                    a.sync.error = e;
                    back_off(&mut a.sync);
                    if manual {
                        let msg = tf("Sync failed: {}", &[&a.sync.error]);
                        a.toast(&msg, 1, "");
                    }
                }
            }
            let user_wrote = !wrote && a.sync.seen.is_some_and(|s| s != before);
            drop(a);
            // What the sync wrote is read now (and not sent back as a write);
            // what reading it flushes (the detail panel's text) is sent.
            crate::reload_if_changed(app);
            let st = stamps(app);
            let mut a = app.borrow_mut();
            if user_wrote || st != before {
                a.sync.dirty_at = Some(now_ms());
            }
            a.sync.seen = Some(st);
        }
        Msg::SignedOut(r) => {
            let mut a = app.borrow_mut();
            match r {
                Ok(()) => {
                    a.sync = Sync::load();
                    a.toast(t("Google Drive sync is off on this PC. Nothing was deleted."), 0, "");
                }
                Err(e) => {
                    let msg = tf("Could not sign out: {}", &[&e]);
                    a.toast(&msg, 1, "");
                }
            }
        }
        Msg::TasksOn(r) => {
            let mut a = app.borrow_mut();
            a.sync.signing_in = false;
            a.sync.cancel = None;
            if was_cancelled(&r) {
                a.toast(t("Sign-in cancelled."), 0, "");
                drop(a);
                show(app);
                refresh_settings(app);
                return;
            }
            match r {
                Ok(()) => {
                    a.sync.gtasks = true;
                    a.sync.gtasks_note.clear();
                    a.sync.next = 0;
                    a.toast(t("Tasks will also show in Google Tasks."), 0, "");
                }
                Err(e) => {
                    let msg = tf("Google sign-in failed: {}", &[&e]);
                    a.toast(&msg, 1, "");
                }
            }
        }
        Msg::SignedIn(r) => {
            let mut a = app.borrow_mut();
            a.sync.signing_in = false;
            a.sync.cancel = None;
            if was_cancelled(&r) {
                a.toast(t("Sign-in cancelled."), 0, "");
                drop(a);
                show(app);
                refresh_settings(app);
                return;
            }
            match r {
                Ok(email) => {
                    a.sync.on = true;
                    a.sync.google = true;
                    // Signing in turns the Google Tasks mirror on when Tasks access was granted (S-b).
                    if let Some(p) = a.sync.paths.clone() {
                        a.sync.gtasks = Config::load(&p).gtasks;
                    }
                    a.sync.auth = false;
                    a.sync.error.clear();
                    a.sync.email = email.clone();
                    a.sync.next = 0; // the first sync now
                    a.toast(&tf("Google Drive sync is on ({})", &[&email]), 0, "");
                }
                Err(e) => {
                    let msg = tf("Google sign-in failed: {}", &[&e]);
                    a.toast(&msg, 1, "");
                }
            }
        }
    }
    show(app);
    refresh_settings(app);
}

/// What the Google Tasks mirror did, told.
fn gtasks_finished(a: &mut crate::App, m: &glasslet_todo_sync::gtasks::Report, manual: bool) {
    if let Some(off) = &m.off {
        a.sync.gtasks = false;
        a.sync.gtasks_note = off.clone();
        a.toast(t("The Google Tasks mirror turned off: Google no longer accepts the sign-in (Settings)."), 1, "");
        return;
    }
    if m.aside > 0 {
        a.sync.aside += m.aside;
        a.toast(t("Edited here and in Google Tasks; this PC's values won, Google's are kept (Settings › Kept values)"), 0, "");
    }
    // Google lists taken in at the first import, joined by name with a list here: said once.
    let joined: Vec<&str> = m.lists_taken.iter().filter(|(_, j)| *j).map(|(t, _)| t.as_str()).collect();
    if !joined.is_empty() {
        let msg = tf("Google Tasks lists joined with the lists of the same name here: {}", &[&joined.join(", ")]);
        a.toast(&msg, 0, "");
    }
    // Lists of one name folded into one, so Google Tasks has one list.
    if !m.lists_joined.is_empty() {
        let msg = tf("Lists of the same name joined into one (Google Tasks): {}", &[&gtasks::joined_names(&m.lists_joined)]);
        a.toast(&msg, 0, "");
    }
    for n in &m.notes {
        let msg = tf("Google Tasks: {}", &[n]);
        a.toast(&msg, 0, "");
    }
    if let Some(b) = &m.blocked {
        a.sync.gtasks_note = b.clone();
        if a.confirm.is_empty() {
            a.confirm = "sync-deletes".into();
            a.ui.set_confirm_title(t("Go on with the sync?").into());
            a.ui.set_confirm_text(t("Many tasks were deleted in Google Tasks. Move them to the trash here too?").into());
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id("sync-deletes".into());
        }
    } else if let Some(e) = m.errors.first() {
        a.sync.gtasks_note = e.clone();
        if manual {
            let msg = tf("Google Tasks: {}", &[e]);
            a.toast(&msg, 1, "");
        }
    } else {
        a.sync.gtasks_note.clear();
        a.sync.gtasks_last = now_ms();
    }
    if m.cut {
        // A big first mirror goes on in steps without waiting three minutes
        // (not after a rate limit or the day's cap: those wait).
        a.sync.next = a.sync.next.min(now_ms() + 15_000);
    }
}

/// The settings row's words for the mirror.
pub fn gtasks_summary(s: &Sync) -> String {
    if !s.gtasks && !s.gtasks_note.is_empty() {
        // Turned itself off (the full reason: glasslet-cli todo sync status).
        t("Off · sign in again").to_string()
    } else if !s.gtasks_note.is_empty() {
        s.gtasks_note.clone()
    } else if !s.gtasks {
        t("Off").to_string()
    } else if s.gtasks_last > 0 {
        tf("Synced {}", &[&ago(now_ms() - s.gtasks_last)])
    } else {
        t("Not synced yet").to_string()
    }
}

/// "Also show in Google Tasks" on or off. On asks Google for Tasks access
/// first (the browser) when the sign-in has none.
pub fn toggle_gtasks(app: &Shared) {
    let (paths, on, google, busy) = {
        let a = app.borrow();
        (a.sync.paths.clone(), !a.sync.gtasks, a.sync.google, a.sync.rx.is_some() || a.sync.signing_in)
    };
    let Some(paths) = paths else { return };
    if cancel_sign_in(app) {
        return;
    }
    if on && !google {
        app.borrow_mut().toast(t("Sign in to Google first."), 1, "");
        return;
    }
    // No Tasks access yet, or Google stopped taking the sign-in: ask again.
    let again = !app.borrow().sync.gtasks_note.is_empty();
    if on && (!gtasks::has_scope(&paths) || again) {
        if busy {
            app.borrow_mut().toast(t("Already syncing"), 0, "");
            return;
        }
        let (tx, rx) = channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let open = |url: &str| crate::platform::open_url(url);
            let r = gtasks::sign_in_until(&paths, &open, &stop).and_then(|_| if gtasks::has_scope(&paths) { gtasks::set_on(&paths, true, &[]) } else { Err(t("Google did not grant Tasks access").to_string()) });
            let _ = tx.send(Msg::TasksOn(r));
        });
        let mut a = app.borrow_mut();
        a.sync.signing_in = true;
        a.sync.cancel = Some(cancel);
        a.sync.rx = Some(rx);
        a.toast(t("Allow Google Tasks in your browser."), 0, "");
        drop(a);
        show(app);
        refresh_settings(app);
        return;
    }
    match gtasks::set_on(&paths, on, &[]) {
        Ok(()) => {
            let mut a = app.borrow_mut();
            a.sync.gtasks = on;
            a.sync.gtasks_note.clear();
            if on {
                a.sync.next = 0;
            }
        }
        Err(e) => {
            let msg = tf("Could not change it: {}", &[&e]);
            app.borrow_mut().toast(&msg, 1, "");
        }
    }
    show(app);
    refresh_settings(app);
}

/// A safety question answered yes.
pub fn confirmed(app: &Shared, c: &str) -> bool {
    match c {
        "sync-deletes" => start(app, true, true, false),
        "sync-join" => start(app, true, false, true),
        _ => return false,
    }
    true
}

/// A Google OAuth client: the Suite's file or built-in one (`Some(None)`),
/// else the newest `client_secret_*.json` in Downloads.
fn client_text(p: &Paths) -> Option<Option<String>> {
    if glasslet_todo_sync::glasslet_google::oauth::has_client(&p.config_root) {
        return Some(None);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dl = PathBuf::from(home).join("Downloads");
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dl)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("client_secret") && n.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    let (_, f) = found.pop()?;
    std::fs::read_to_string(f).ok().map(Some)
}

/// Sign in (the Suite's one sign-in; tasks sync turns on, and the Google
/// Tasks mirror too: its scope is asked in the same consent, S-b) or out.
pub fn sign_in_or_out(app: &Shared) {
    let (sign_in, paths, busy, fresh) = {
        let a = app.borrow();
        (google_button(a.sync.google, a.sync.auth).1, a.sync.paths.clone(), a.sync.rx.is_some() || a.sync.signing_in, !a.sync.google)
    };
    let Some(paths) = paths else { return };
    // The button while the browser is open: stop waiting for it.
    if cancel_sign_in(app) {
        return;
    }
    if busy {
        app.borrow_mut().toast(t("Already syncing"), 0, "");
        return;
    }
    let (tx, rx) = channel();
    if !sign_in {
        std::thread::spawn(move || {
            let r = account::sign_out(&paths).map(|_| service::clear(&paths));
            let _ = tx.send(Msg::SignedOut(r));
        });
    } else {
        let Some(client) = client_text(&paths) else {
            app.borrow_mut().toast(t("First download the Google OAuth client file (glasslet-cli sync --help)."), 1, "");
            return;
        };
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let open = |url: &str| crate::platform::open_url(url);
            // "Sign in again" keeps the person's mirror choice; a first sign-in turns it on.
            // "Sign in again" also keeps the Drive sync of tasks as it was (agy 2차 #6c).
            let extra: &[&str] = if fresh { &[glasslet_todo_sync::gtasks::SCOPE] } else { &[] };
            let r = account::sign_in_until(&paths, client.as_deref(), extra, &open, &stop).and_then(|email| if fresh { service::set_on(&paths, true).map(|_| email) } else { Ok(email) });
            if fresh && r.is_ok() && gtasks::has_scope(&paths) {
                // Tasks access declined is no failure: the mirror just stays off.
                let _ = gtasks::set_on(&paths, true, &[]);
            }
            let _ = tx.send(Msg::SignedIn(r));
        });
        let mut a = app.borrow_mut();
        a.sync.signing_in = true;
        a.sync.cancel = Some(cancel);
        a.toast(t("Finish signing in to Google in your browser."), 0, "");
    }
    app.borrow_mut().sync.rx = Some(rx);
    show(app);
    refresh_settings(app);
}

/// Tasks in Drive sync on or off (the sign-in stays).
pub fn toggle_tasks(app: &Shared) {
    let Some(p) = app.borrow().sync.paths.clone() else { return };
    let on = !app.borrow().sync.on;
    if !app.borrow().sync.google && on {
        sign_in_or_out(app);
        return;
    }
    match service::set_on(&p, on) {
        Ok(()) => {
            let mut a = app.borrow_mut();
            a.sync.on = on;
            if on {
                a.sync.next = 0;
            }
        }
        Err(e) => {
            let msg = tf("Could not change it: {}", &[&e]);
            app.borrow_mut().toast(&msg, 1, "");
        }
    }
    show(app);
    refresh_settings(app);
}

/// The folder of values kept aside by merges.
pub fn open_kept(app: &Shared) {
    let dir = app.borrow().store.roots().trash().join("conflicts");
    let _ = std::fs::create_dir_all(&dir);
    crate::platform::open_url(&dir.to_string_lossy());
}

fn refresh_settings(app: &Shared) {
    if app.borrow().ui.get_page() == "settings" {
        crate::pages::settings_rows(app);
    }
}

/// Quitting: waits a little for a sync in flight, so what it did is
/// remembered (else the next sync settles it again, safely).
pub fn finish_before_quit(app: &Shared) {
    let signing = app.borrow().sync.signing_in;
    cancel_sign_in(app);
    let rx = app.borrow_mut().sync.rx.take();
    if let (Some(rx), false) = (rx, signing) {
        let _ = rx.recv_timeout(std::time::Duration::from_secs(8));
    }
    app.borrow_mut().settings_sync.finish_before_quit();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_focus_syncs_only_30_s_after_the_last_try() {
        let t = 1_000_000;
        assert!(should_sync_on_focus(t, t - 30_000, false, true, false));
        assert!(should_sync_on_focus(t, 0, false, true, false), "never synced yet");
        assert!(!should_sync_on_focus(t, t - 29_999, false, true, false), "synced just now");
        assert!(!should_sync_on_focus(t, 0, true, true, false), "one is running");
        assert!(!should_sync_on_focus(t, 0, false, false, false), "off or sign in again");
        assert!(!should_sync_on_focus(t, 0, false, true, true), "backing off after an error");
    }

    #[test]
    fn retries_wait_3_6_12_24_30_minutes() {
        let mins: Vec<i64> = (1..=6).map(|f| glasslet_shell::time::retry_wait(EVERY, f, MAX_WAIT) / 60_000).collect();
        assert_eq!(mins, [3, 6, 12, 24, 30, 30]);
    }

    #[test]
    fn a_stopped_sign_in_offers_signing_in_again() {
        assert_eq!(google_button(true, false), ("Sign out of Google (all Glasslet apps)", false));
        assert_eq!(google_button(true, true), ("Sign in to Google again", true));
        assert_eq!(google_button(false, false).1, true);
    }

    #[test]
    fn a_waiting_sign_in_offers_cancelling() {
        let s = Sync { signing_in: true, ..Sync::default() };
        assert_eq!(google_label(&s), "Cancel sign-in");
        assert_eq!(google_label(&Sync::default()), "Sign in to Google");
        assert!(was_cancelled::<String>(&Err("cancelled".into())));
        assert!(!was_cancelled::<String>(&Err("Google refused".into())));
        assert!(!was_cancelled(&Ok("a@b.c".to_string())));
    }

    #[test]
    fn the_question_tells_the_stop_it_is() {
        let r = Report { to_trash: 1, blocked: Some("this sync would delete 50 tasks for good (emptied on another PC)".into()), ..Report::default() };
        assert!(deletes_text(&r, r.blocked.as_deref().unwrap()).contains("50"));
        let r = Report { to_trash: 12, trash_stop: true, ..Report::default() };
        assert!(deletes_text(&r, "").contains("12"));
    }

    #[test]
    fn sync_json_changed_elsewhere_is_taken() {
        let mut s = Sync { google: true, on: true, email: "alice@example.com".into(), auth: true, ..Sync::default() };
        let c = Config { google: true, todo: true, email: "bob@example.com".into(), ..Config::default() };
        take_config(&mut s, &c);
        assert!(s.email == "bob@example.com" && !s.auth && s.on);
        take_config(&mut s, &Config::default());
        assert!(!s.google && !s.on);
    }
}
