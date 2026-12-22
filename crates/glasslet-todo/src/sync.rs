//! Google Drive sync in the app (TODO-SYNC-DESIGN §11, §14). The network
//! work runs on a thread and never holds Todo's lock while it talks to
//! Drive; what it writes reaches the window as an outside change (the
//! one-second check). Syncs at start, 5 s after a write here or by another
//! app (Clock, Day, the CLI), every 3 minutes, when the window gains focus
//! 30 s or more after the last try, and on F5 or the cloud button; backs
//! off after errors; never retries a sign-in that stopped.

mod done;

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use glasslet_todo_sync::Report;
use glasslet_todo_sync::glasslet_drive::{Config, Paths};
use glasslet_todo_sync::gtasks::service as gtasks;
use glasslet_todo_sync::service;
use slint::SharedString;

use crate::app::{Shared, now_ms};
use crate::i18n::{t, tf};
use done::finished;

const EVERY: i64 = 3 * 60_000;
const AFTER_WRITE: i64 = 5_000;
const MAX_WAIT: i64 = 30 * 60_000;
/// A focus syncs when the last try is at least this old (TODO-SYNC-DESIGN §14).
const FOCUS_GAP: i64 = 30_000;

enum Msg {
    Synced {
        manual: bool,
        out: Box<Result<(Report, Option<glasslet_todo_sync::gtasks::Report>), String>>,
    },
    /// Google Tasks access asked for and the mirror turned on (`Some`:
    /// another account's than the Drive account's).
    TasksOn(Option<String>, Result<(), String>),
    /// A mirror switched on or off on a thread (it waits for the sync lock).
    Switched(Result<(), String>),
}

/// What of Google sync is on (sync.json).
#[derive(Default)]
pub struct Parts {
    /// Signed in (tasks may be off).
    pub google: bool,
    /// Google sync on and tasks part of it.
    pub tasks: bool,
    /// Also shown in Google Tasks (TODO-SYNC-DESIGN §12).
    pub gtasks: bool,
}

#[derive(Default)]
pub struct Sync {
    rx: Option<Receiver<Msg>>,
    paths: Option<Paths>,
    pub parts: Parts,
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
    /// sync.json's time last acted on (a new sign-in anywhere moves it).
    seen_cfg: Option<std::time::SystemTime>,
    /// Asking Google for Tasks access in the browser (the Suite's own
    /// sign-in is the shared panel's: `settings_sync.panel`).
    pub signing_in: bool,
    /// A Google Tasks mirror being switched: its row (`""` the Drive
    /// account's, else the account id) and the state it goes to, shown
    /// at once while the thread waits for the sync lock.
    pub switching: Option<(String, bool)>,
    /// Set to stop waiting for the browser.
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Losing values kept by merges so far.
    pub aside: usize,
    /// The mirror's last word: an error, or why it turned itself off.
    pub gtasks_note: String,
    pub gtasks_last: i64,
}

impl Sync {
    /// Files only: the keychain is read by the sync thread.
    pub fn load() -> Sync {
        let paths = Paths::default_places();
        let mut s = Sync {
            paths: paths.clone(),
            ..Sync::default()
        };
        if let Some(p) = &paths {
            let c = Config::load(p);
            let st = glasslet_todo_sync::State::load(&service::state_dir(p));
            s.parts.google = c.google;
            s.parts.tasks = c.google && c.todo_sync.todo;
            s.email = c.email;
            s.last_ok = st.last_ok;
            s.error = st.last_error;
            s.aside = st.aside;
            let g = gtasks::status(p);
            s.parts.gtasks = g.on;
            s.gtasks_last = g.last_ok;
            s.gtasks_note = if g.on { g.last_error } else { g.off_note };
        }
        s
    }
}

/// Something syncs: Drive's tasks, or only the Google Tasks mirror (S9).
fn runs(s: &Sync) -> bool {
    s.parts.tasks || (s.parts.google && s.parts.gtasks)
}

fn stamps(app: &Shared) -> (Option<SystemTime>, Option<SystemTime>) {
    let a = app.borrow();
    let r = a.store.roots();
    (
        glasslet_shell::paths::mtime(&r.lists()),
        glasslet_shell::paths::mtime(&r.trash()),
    )
}

/// The header's cloud and its words.
pub fn show(app: &Shared) {
    let a = app.borrow();
    let s = &a.sync;
    // 0 off, 1 syncing, 2 fine, 3 failed, 4 sign in again.
    let (state, note) = if s.signing_in || a.settings_sync.panel.signing_in() {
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

/// The tasks part's words (its settings row).
pub fn summary(s: &Sync) -> String {
    if !s.parts.tasks {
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
    let state = if *shown == glasslet_settings_sync::auto::Shown::SignIn {
        4
    } else {
        3
    };
    settings_note(shown)
        .filter(|(bad, _)| *bad)
        .map(|(_, n)| (state, n))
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
pub fn should_sync_on_focus(
    now: i64,
    last_try: i64,
    running: bool,
    can: bool,
    backing_off: bool,
) -> bool {
    can && !running && !backing_off && now - last_try >= FOCUS_GAP
}

/// The window gained focus: sync when the rule says so.
pub fn on_focus(app: &Shared) {
    let go = {
        let a = app.borrow();
        let s = &a.sync;
        should_sync_on_focus(
            now_ms(),
            s.last_try,
            s.rx.is_some(),
            runs(s) && !s.auth,
            s.fails > 0 && now_ms() < s.next,
        )
    };
    // `glasslet-cli sync pause` holds focus syncs too.
    if go && !glasslet_shell::sync_pause::paused_now() {
        start(app, false, false, false);
    }
}

/// Every second (the beat): a finished sync, a write to send, the next run.
pub fn tick(app: &Shared) {
    let msg = {
        let mut a = app.borrow_mut();
        match a.sync.rx.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
            Some(Ok(m)) => {
                a.sync.rx = None;
                Some(m)
            }
            Some(Err(TryRecvError::Disconnected)) => {
                a.sync.rx = None;
                a.sync.signing_in = false;
                a.sync.switching = None;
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
        runs(s)
            && !s.auth
            && s.rx.is_none()
            && (now >= s.next || s.dirty_at.is_some_and(|d| now - d >= AFTER_WRITE))
            // `glasslet-cli sync pause`: read only when a sync is due.
            && !glasslet_shell::sync_pause::paused_now()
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
        let changed = a.settings_sync.tick(now, hold);
        if changed {
            // sync.json changed here, in another app or the CLI.
            take_panel(&mut a);
        }
        changed
    };
    if changed {
        show(app);
        refresh_settings(app);
    }
}

/// sync.json as the shared panel read it; a sign-in (again) there ends a
/// stopped sign-in here and syncs now.
fn take_panel(a: &mut crate::app::App) {
    let c = a.settings_sync.panel.config.clone();
    take_config(&mut a.sync, &c);
    // sync.json changed (here, another app or the CLI): a sync paused for a
    // stopped sign-in tries again, as the settings sync does (auto.rs).
    let t = a.settings_sync.panel.config_time();
    if t != a.sync.seen_cfg {
        let first = a.sync.seen_cfg.is_none();
        a.sync.seen_cfg = t;
        if !first && a.sync.auth {
            a.sync.auth = false;
            a.sync.error.clear();
            a.sync.next = 0;
        }
    }
    // A sign-in's or sign-out's end, for when Settings is closed.
    if let Some((bad, words)) = a.settings_sync.panel.take_news(crate::i18n::lang()) {
        a.toast(&words, i32::from(bad), "");
    }
}

/// What sync.json says now (another app may have changed it).
fn take_config(s: &mut Sync, c: &Config) {
    if s.email != c.email || s.parts.google != c.google {
        s.auth = false;
    }
    if c.google && c.todo_sync.todo && !s.parts.tasks {
        s.next = 0; // the first sync now
    }
    s.parts.google = c.google;
    s.parts.tasks = c.google && c.todo_sync.todo;
    s.parts.gtasks = c.google && c.todo_sync.gtasks;
    s.email.clone_from(&c.email);
}

/// Stops waiting for the browser (button, Esc, closing). False when no sign-in waits.
pub fn cancel_sign_in(app: &Shared) -> bool {
    let mut a = app.borrow_mut();
    if a.settings_sync.panel.cancel() {
        return true;
    }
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
                // The settings and histories still go now, as in Memo.
                a.settings_sync.soon();
                if !a.settings_sync.panel.settings() {
                    a.toast(t("Google Drive sync is off (Settings)"), 0, "");
                }
            }
            return;
        }
        let Some(p) = a.sync.paths.clone() else {
            return;
        };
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
    crate::detail::flush_detail(app);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = service::sync_all(&paths, allow_deletes, join_account);
        let _ = tx.send(Msg::Synced {
            manual,
            out: Box::new(out),
        });
    });
    app.borrow_mut().sync.rx = Some(rx);
    show(app);
    refresh_settings(app);
}

/// The settings row's words for the mirror.
pub fn gtasks_summary(s: &Sync) -> String {
    if !s.parts.gtasks && !s.gtasks_note.is_empty() {
        // Turned itself off (the full reason: glasslet-cli todo sync status).
        t("Off · sign in again").to_string()
    } else if !s.gtasks_note.is_empty() {
        s.gtasks_note.clone()
    } else if !s.parts.gtasks {
        t("Off").to_string()
    } else if s.gtasks_last > 0 {
        tf("Synced {}", &[&ago(now_ms() - s.gtasks_last)])
    } else {
        t("Not synced yet").to_string()
    }
}

/// A mirror's switch as its row shows it: the state it goes to while
/// switching (`who`: `""` the Drive account's mirror, else the account id).
pub fn switch_shown(s: &Sync, who: &str, on: bool) -> bool {
    match &s.switching {
        Some((w, to)) if w == who => *to,
        _ => on,
    }
}

/// "Also show in Google Tasks" on or off. On asks Google for Tasks access
/// first (the browser) when the sign-in has none.
pub fn toggle_gtasks(app: &Shared) {
    let (paths, on, google, busy) = {
        let a = app.borrow();
        (
            a.sync.paths.clone(),
            !a.sync.parts.gtasks,
            a.sync.parts.google,
            a.sync.rx.is_some() || a.sync.signing_in || a.settings_sync.panel.busy(),
        )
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
            let r = gtasks::sign_in_until(&paths, &open, &stop).and_then(|_| {
                if gtasks::has_scope(&paths) {
                    gtasks::set_on(&paths, true, &[])
                } else {
                    Err(t("Google did not grant Tasks access").to_string())
                }
            });
            let _ = tx.send(Msg::TasksOn(None, r));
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
    switch(app, busy, String::new(), on, move || {
        gtasks::set_on(&paths, on, &[])
    });
}

/// Switches a mirror on a thread: the switch takes the sync lock, which a
/// run may hold for a while (agy implementation audit #10). The row shows
/// `on` at once and goes back if the switch fails.
fn switch(
    app: &Shared,
    busy: bool,
    who: String,
    on: bool,
    f: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    if busy {
        app.borrow_mut().toast(t("Already syncing"), 0, "");
        return;
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(Msg::Switched(f()));
    });
    let mut a = app.borrow_mut();
    a.sync.switching = Some((who, on));
    a.sync.rx = Some(rx);
    drop(a);
    show(app);
    refresh_settings(app);
}

/// The Google accounts other than the Drive account, with their Tasks mirror.
pub fn others(s: &Sync) -> Vec<gtasks::AccountStatus> {
    s.paths
        .as_ref()
        .map(gtasks::others_status)
        .unwrap_or_default()
}

/// Another account's Google Tasks lists here, on or off
/// (docs/GOOGLE-ACCOUNTS-DESIGN.md §6). On asks Google for that account's
/// Tasks access first (the browser) when it has none.
pub fn toggle_gtasks_for(app: &Shared, id: &str) {
    let (paths, busy) = {
        let a = app.borrow();
        (
            a.sync.paths.clone(),
            a.sync.rx.is_some() || a.sync.signing_in || a.settings_sync.panel.busy(),
        )
    };
    let Some(paths) = paths else { return };
    if cancel_sign_in(app) {
        return;
    }
    let Some(st) = gtasks::others_status(&paths)
        .into_iter()
        .find(|s| s.id == id)
    else {
        return;
    };
    let on = !st.on;
    if on && (!st.scope || !st.last_error.is_empty()) {
        if busy {
            app.borrow_mut().toast(t("Already syncing"), 0, "");
            return;
        }
        let (tx, rx) = channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let (id, email) = (id.to_string(), st.email.clone());
        std::thread::spawn(move || {
            let open = |url: &str| crate::platform::open_url(url);
            let r = gtasks::sign_in_account(&paths, &id, &open, &stop)
                .and_then(|()| gtasks::set_on_for(&paths, &id, true));
            let _ = tx.send(Msg::TasksOn(Some(email), r));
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
    let id = id.to_string();
    switch(app, busy, id.clone(), on, move || {
        gtasks::set_on_for(&paths, &id, on)
    });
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

/// What a shared row needs from Todo: signing in from Todo turns the
/// tasks on, and the Google Tasks mirror when Tasks access was granted (S-b).
pub fn ctx(app: &Shared) -> glasslet_settings_sync::panel::Ctx {
    glasslet_settings_sync::panel::Ctx {
        open: crate::platform::open_url,
        after: tasks_on,
        auth_lost: app.borrow().sync.auth,
        extra: &[glasslet_todo_sync::gtasks::SCOPE],
    }
}

fn tasks_on(p: &Paths) {
    let _ = service::set_on(p, true);
    if gtasks::has_scope(p) {
        // Tasks access declined is no failure: the mirror just stays off.
        let _ = gtasks::set_on(p, true, &[]);
    }
}

/// A press's answer as a toast (the rows show the rest).
fn told(app: &Shared, r: glasslet_settings_sync::panel::Pressed) {
    use glasslet_settings_sync::panel::Pressed;
    match r {
        Pressed::Started if app.borrow().settings_sync.panel.signing_in() => app
            .borrow_mut()
            .toast(t("Finish signing in to Google in your browser."), 0, ""),
        Pressed::Busy => app.borrow_mut().toast(t("Already syncing"), 0, ""),
        Pressed::NotAvailable => app.borrow_mut().toast(
            t("First download the Google OAuth client file (glasslet-cli sync --help)."),
            1,
            "",
        ),
        Pressed::Failed(e) => {
            let msg = tf("Could not change it: {}", &[&e]);
            app.borrow_mut().toast(&msg, 1, "");
        }
        _ => {}
    }
}

/// A row of the shared Google block (`sync-account`, `sync-settings`).
pub fn press(app: &Shared, id: &str) {
    if app.borrow().sync.signing_in {
        cancel_sign_in(app);
        return refresh(app);
    }
    let cx = ctx(app);
    let r = app.borrow_mut().settings_sync.press(id, now_ms(), &cx);
    told(app, r);
    refresh(app);
}

/// Tasks in Drive sync on (signs in first when needed) or off (the sign-in stays).
pub fn toggle_tasks(app: &Shared) {
    if cancel_sign_in(app) {
        return refresh(app);
    }
    let on = !app.borrow().sync.parts.tasks;
    if !app.borrow().settings_sync.panel.signed_in() && on {
        let cx = ctx(app);
        let r = app
            .borrow_mut()
            .settings_sync
            .panel
            .start_sign_in(&cx, tasks_on);
        told(app, r);
        return refresh(app);
    }
    let Some(p) = app.borrow().sync.paths.clone() else {
        return;
    };
    if let Err(e) = service::set_on(&p, on) {
        let msg = tf("Could not change it: {}", &[&e]);
        app.borrow_mut().toast(&msg, 1, "");
    }
    // The panel reads sync.json again at its next look; take it now.
    let c = Config::load(&p);
    take_config(&mut app.borrow_mut().sync, &c);
    if on {
        app.borrow_mut().sync.next = 0;
    }
    refresh(app);
}

/// sync.json as the panel read it, then the header and rows.
fn refresh(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        take_panel(&mut a);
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
        assert!(
            should_sync_on_focus(t, 0, false, true, false),
            "never synced yet"
        );
        assert!(
            !should_sync_on_focus(t, t - 29_999, false, true, false),
            "synced just now"
        );
        assert!(
            !should_sync_on_focus(t, 0, true, true, false),
            "one is running"
        );
        assert!(
            !should_sync_on_focus(t, 0, false, false, false),
            "off or sign in again"
        );
        assert!(
            !should_sync_on_focus(t, 0, false, true, true),
            "backing off after an error"
        );
    }

    #[test]
    fn retries_wait_3_6_12_24_30_minutes() {
        let mins: Vec<i64> = (1..=6)
            .map(|f| glasslet_shell::time::retry_wait(EVERY, f, MAX_WAIT) / 60_000)
            .collect();
        assert_eq!(mins, [3, 6, 12, 24, 30, 30]);
    }

    #[test]
    fn sync_json_changed_elsewhere_is_taken() {
        let mut s = Sync {
            parts: Parts {
                google: true,
                tasks: true,
                gtasks: false,
            },
            email: "alice@example.com".into(),
            auth: true,
            ..Sync::default()
        };
        let c = Config {
            google: true,
            todo_sync: glasslet_todo_sync::glasslet_drive::TodoSync {
                todo: true,
                ..Default::default()
            },
            email: "bob@example.com".into(),
            ..Config::default()
        };
        take_config(&mut s, &c);
        assert!(s.email == "bob@example.com" && !s.auth && s.parts.tasks);
        take_config(&mut s, &Config::default());
        assert!(!s.parts.google && !s.parts.tasks);
    }
}
