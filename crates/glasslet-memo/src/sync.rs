//! Google Drive sync in the app (MEMO-SYNC-DESIGN §7, §10). The network
//! work runs on a thread; the files it writes reach the windows as outside
//! changes (the folder scan). Syncs on start, 5 s after a change here, every
//! 3 minutes, and on demand; backs off after errors; never retries a
//! sign-in that stopped working.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use glasslet_memo_core::i18n::{t, tf};
use glasslet_memo_sync::Report;
use glasslet_memo_sync::service::{self, Paths};
use slint::{ComponentHandle, SharedString};

use crate::app::Shared;

const EVERY: i64 = 3 * 60_000;
const AFTER_WRITE: i64 = 5_000;
/// After a sync, how long a change in the folder counts as its own.
const OWN_WRITES: i64 = 3_000;
const MAX_WAIT: i64 = 30 * 60_000;
/// Ticks this far apart mean the app was away (a phone in the background).
const BACK_AFTER: i64 = 10_000;
/// A phone retries a network failure this soon: Android cuts the network of
/// an app in the background, and that is no reason to wait long.
const PHONE_NET_RETRY: i64 = 30_000;

enum Msg {
    Synced {
        manual: bool,
        out: Result<Report, String>,
    },
}

#[derive(Default)]
pub struct Sync {
    rx: Option<Receiver<Msg>>,
    paths: Option<Paths>,
    /// Drive sync is on (sync.json): signed in, memos or settings.
    pub on: bool,
    /// The memos part (sync.json `memos`; on phones too since 0.4.3, 기현님 2026-12-17).
    pub memos: bool,
    pub email: String,
    next: i64,
    fails: u32,
    seen: Option<Instant>,
    dirty_at: Option<i64>,
    /// Until then a change seen in the folder is the last sync's own download.
    own_until: i64,
    /// The last error, "" when the last sync went well.
    pub error: String,
    /// The sign-in stopped working: paused until signing in again.
    pub auth: bool,
    pub last_ok: i64,
    /// sync.json's time last acted on (a new sign-in anywhere moves it).
    seen_cfg: Option<std::time::SystemTime>,
    /// A folder picker is open.
    folder_rx: Option<Receiver<Result<Option<PathBuf>, glasslet_shell::pick::NoPicker>>>,
    /// Waits for a folder move's copy.
    move_timer: Option<slint::Timer>,
    /// The last tick: a long gap is a phone app come back from the
    /// background (its timers stop there), so it syncs at once.
    last_tick: i64,
}

fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

impl Sync {
    pub fn load() -> Sync {
        let paths = Paths::default_places();
        let mut s = Sync {
            paths: paths.clone(),
            ..Sync::default()
        };
        // Files only: the keychain is read by the sync thread (a missing
        // sign-in shows as "sign in again", never a silent off).
        if let Some(p) = &paths {
            let c = service::Config::load(&p.suite());
            let st = glasslet_memo_sync::State::load(&p.state);
            take_config(&mut s, &c);
            s.last_ok = st.last_ok;
            s.error = st.last_error;
        }
        s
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
    if let Some((bad, words)) = a
        .settings_sync
        .panel
        .take_news(glasslet_memo_core::i18n::lang())
    {
        a.toast(&words, i32::from(bad), "");
    }
}

/// What sync.json says now (this app, another app or the CLI changed it).
/// The header is on when either part is; the settings run on their own
/// schedule (`glasslet_settings_sync::auto`), the memos here.
fn take_config(s: &mut Sync, c: &service::Config) {
    if s.email != c.email || (c.google && !s.on) {
        s.auth = false;
    }
    let memos = c.google && c.memos;
    if memos && !s.memos {
        s.next = 0; // the first sync now
    }
    s.memos = memos;
    s.on = c.google && (memos || c.settings);
    s.email.clone_from(&c.email);
}

/// The header button and the settings rows show this.
pub fn show(app: &Shared) {
    let a = app.borrow();
    let s = &a.sync;
    // 0 off, 1 syncing, 2 fine, 3 failed, 4 sign in again.
    let (state, note) = if a.settings_sync.panel.signing_in() {
        (1, t("Signing in to Google…").to_string())
    } else if !s.on {
        (0, String::new())
    } else if s.rx.is_some() {
        (1, t("Syncing…").to_string())
    } else if s.auth {
        (4, t("Sign in to Google again").to_string())
    } else if !s.error.is_empty() {
        (3, tf("Sync failed: {}", &[&s.error]))
    } else if let Some((state, n)) = settings_problem(&a.settings_sync.shown()) {
        // The memos are fine; the settings sync is not (quietly here).
        (state, n)
    } else if s.last_ok > 0 {
        (2, tf("Synced {}", &[&ago(now_ms() - s.last_ok)]))
    } else {
        (2, t("Sync now").to_string())
    };
    a.list.set_sync_state(state);
    a.list.set_sync_note(SharedString::from(note));
}

/// The memos part's words (its settings row).
pub fn summary(s: &Sync) -> String {
    if !s.memos {
        return t("Off").to_string();
    }
    if s.rx.is_some() {
        t("Syncing…").to_string()
    } else if s.auth {
        t("Sign in to Google again").to_string()
    } else if !s.error.is_empty() {
        tf("Sync failed: {}", &[&short(&s.error)])
    } else if s.last_ok > 0 {
        tf("Synced {}", &[&ago(now_ms() - s.last_ok)])
    } else {
        t("Not synced yet").to_string()
    }
}

/// An error in a few words by kind; the whole text goes to the error log
/// when the sync ends with it.
fn short(e: &str) -> String {
    use glasslet_settings_sync::panel::{short_error, word};
    word(glasslet_memo_core::i18n::lang(), short_error(e))
}

/// When to try again after a failed sync.
fn retry_at(fails: u32, error: &str) -> i64 {
    let net = glasslet_settings_sync::panel::short_error(error) == "could not reach the network";
    if crate::platform::MOBILE && net {
        now_ms() + PHONE_NET_RETRY
    } else {
        now_ms() + glasslet_shell::time::retry_wait(EVERY, fails, MAX_WAIT)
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

/// Every second: a finished sync, and the next one when due.
pub fn tick(app: &Shared) {
    folder_tick(app);
    {
        let mut a = app.borrow_mut();
        let now = now_ms();
        if a.sync.last_tick != 0 && now - a.sync.last_tick > BACK_AFTER && a.sync.memos {
            a.sync.next = 0;
        }
        a.sync.last_tick = now;
    }
    let msg = {
        let mut a = app.borrow_mut();
        match a.sync.rx.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
            Some(Ok(m)) => {
                a.sync.rx = None;
                Some(m)
            }
            Some(Err(TryRecvError::Disconnected)) => {
                a.sync.rx = None;
                a.sync.error = t("the sync stopped").to_string();
                a.sync.fails += 1;
                a.sync.next =
                    now_ms() + glasslet_shell::time::retry_wait(EVERY, a.sync.fails, MAX_WAIT);
                None
            }
            _ => None,
        }
    };
    if let Some(m) = msg {
        finished(app, m);
    }
    let now = now_ms();
    let due = {
        let mut a = app.borrow_mut();
        let touched = a.store.touched();
        let s = &mut a.sync;
        if s.seen != Some(touched) {
            if s.seen.is_some() {
                s.dirty_at = Some(now);
            }
            s.seen = Some(touched);
        }
        s.memos
            && !s.auth
            && s.rx.is_none()
            && (now >= s.next || s.dirty_at.is_some_and(|d| now - d >= AFTER_WRITE))
            // `glasslet-cli sync pause`: read only when a sync is due.
            && !glasslet_shell::sync_pause::paused_now()
    };
    // The settings run holds the same Suite lock: one at a time.
    if due && !app.borrow().settings_sync.running() {
        start(app, false, false);
    } else if now % 30_000 < 1_000 {
        show(app); // "n min ago" moves on
    }
    let changed = {
        let mut a = app.borrow_mut();
        let hold = a.sync.rx.is_some();
        let changed = a.settings_sync.tick(now, hold);
        if changed {
            take_panel(&mut a);
        }
        changed
    };
    if changed {
        show(app);
        crate::pages::settings::refresh_settings(app);
    }
}

/// Memos changed outside the app (the CLI, an editor): sync them like the
/// app's own writes. Not during a sync or just after: its downloads look the same.
pub fn outside_change(app: &Shared) {
    let mut a = app.borrow_mut();
    let now = now_ms();
    let s = &mut a.sync;
    if s.rx.is_none() && now >= s.own_until {
        s.dirty_at = Some(now);
    }
}

/// Sync now (the header button, settings, the safety question's yes).
pub fn start(app: &Shared, manual: bool, allow_deletes: bool) {
    let (paths, root) = {
        let mut a = app.borrow_mut();
        if a.sync.rx.is_some() {
            if manual {
                a.toast(t("Already syncing"), 0, "");
            }
            return;
        }
        let Some(p) = a.sync.paths.clone() else {
            return;
        };
        a.sync.dirty_at = None;
        a.sync.next = now_ms() + EVERY;
        if manual {
            a.sync.auth = false;
            // "Sync now" takes the settings along, as before.
            a.settings_sync.soon();
        }
        (p, a.store.root.clone())
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let sp = paths.suite();
        // sync.json again (the CLI or another app may have changed it).
        let c = glasslet_memo_sync::glasslet_drive::Config::load(&sp);
        // The settings and histories have their own schedule (auto.rs).
        let out = if c.memos {
            service::sync_now(&paths, &root, allow_deletes)
        } else {
            Ok(glasslet_memo_sync::Report::default())
        };
        let _ = tx.send(Msg::Synced { manual, out });
    });
    app.borrow_mut().sync.rx = Some(rx);
    show(app);
    crate::pages::settings::refresh_settings(app);
}

fn finished(app: &Shared, m: Msg) {
    match m {
        Msg::Synced { manual, out } => {
            let mut a = app.borrow_mut();
            a.sync.own_until = now_ms() + OWN_WRITES;
            match out {
                Ok(r) => {
                    a.sync.auth = r.auth;
                    if let (Some(b), false) = (&r.blocked, r.can_allow) {
                        // An empty or unreadable folder: nothing to confirm.
                        a.sync.error.clone_from(b);
                        if manual {
                            let msg = tf("Sync failed: {}", &[&short(b)]);
                            a.toast(&msg, 1, "");
                        }
                    } else if let Some(b) = &r.blocked {
                        a.sync.error.clone_from(b);
                        a.confirm_arg = String::new();
                        a.list
                            .set_confirm_title(t("Delete these memos everywhere?").into());
                        a.list
                            .set_confirm_text(tf("The sync stopped to ask first: {}", &[b]).into());
                        a.list.set_confirm_yes(false);
                        a.list.set_confirm_id("sync-deletes".into());
                    } else if r.auth {
                        a.sync.error = t("Google sign-in stopped working").to_string();
                        a.toast(
                            t("Sign in to Google again to keep syncing."),
                            1,
                            "sync-signin",
                        );
                    } else if let Some(e) = r.errors.first() {
                        log::error!("memo sync failed: {}", r.errors.join("; "));
                        a.sync.error.clone_from(e);
                    } else {
                        a.sync.error.clear();
                        a.sync.last_ok = now_ms();
                    }
                    if !r.conflicts.is_empty() {
                        a.toast(
                            &tf(
                                "Edited on two PCs: kept both ({} conflict copies)",
                                &[&r.conflicts.len().to_string()],
                            ),
                            1,
                            "",
                        );
                    }
                    if !r.frozen.is_empty() && manual {
                        a.toast(
                            &tf(
                                "{} memos left alone (see the CLI status)",
                                &[&r.frozen.len().to_string()],
                            ),
                            1,
                            "",
                        );
                    }
                    if r.ok() {
                        a.sync.fails = 0;
                        a.list.invoke_sync_done();
                    } else if !r.auth {
                        a.sync.fails += 1;
                        a.sync.next = retry_at(a.sync.fails, &a.sync.error);
                    }
                    if r.changed() {
                        a.stale.list = true;
                        a.stale.board = true;
                    }
                }
                Err(e) => {
                    log::error!("memo sync failed: {e}");
                    a.sync.error = e;
                    a.sync.fails += 1;
                    a.sync.next = retry_at(a.sync.fails, &a.sync.error);
                    if manual {
                        let msg = tf("Sync failed: {}", &[&short(&a.sync.error)]);
                        a.toast(&msg, 1, "");
                    }
                }
            }
        }
    }
    // A safety stop asks in the list: bring it up if it is hidden (a
    // background sync must not wait unseen).
    let ask = app.borrow().list.get_confirm_id() == "sync-deletes";
    if ask && !app.borrow().list.window().is_visible() {
        crate::list::show_list(app, false);
    }
    show(app);
    crate::pages::settings::refresh_settings(app);
}

/// What a shared row needs from Memo: signing in from Memo turns the memos on.
pub fn ctx(app: &Shared) -> glasslet_settings_sync::panel::Ctx {
    glasslet_settings_sync::panel::Ctx {
        open: crate::platform::open_url,
        after: memos_on,
        auth_lost: app.borrow().sync.auth,
        extra: &[],
    }
}

fn memos_on(p: &glasslet_memo_sync::glasslet_drive::Paths) {
    let _ = glasslet_settings_sync::panel::set_flag(p, |c| c.memos = true);
}

/// A press's answer as a toast (the rows show the rest).
fn told(app: &Shared, r: glasslet_settings_sync::panel::Pressed) {
    use glasslet_settings_sync::panel::Pressed;
    match r {
        Pressed::Started if app.borrow().settings_sync.panel.signing_in() => app
            .borrow_mut()
            .toast(t("Finish signing in to Google in your browser."), 0, ""),
        Pressed::Busy => app.borrow_mut().toast(t("Already syncing"), 0, ""),
        Pressed::NotAvailable => {
            app.borrow_mut().toast(
                t("First download the Google OAuth client file (see Help)."),
                1,
                "",
            );
            crate::pages::show_page(app, "help");
        }
        Pressed::Failed(e) => {
            let msg = tf("Could not change it: {}", &[&e]);
            app.borrow_mut().toast(&msg, 1, "");
        }
        _ => {}
    }
}

/// A row of the shared Google block (`sync-account`, `sync-settings`).
pub fn press(app: &Shared, id: &str) {
    let cx = ctx(app);
    let r = app.borrow_mut().settings_sync.press(id, now_ms(), &cx);
    told(app, r);
    refresh(app);
}

/// The memos part on (signs in first when needed) or off (the sign-in and
/// the settings part stay).
pub fn toggle(app: &Shared) {
    if app.borrow_mut().settings_sync.panel.cancel() {
        return refresh(app);
    }
    let (on, google) = {
        let a = app.borrow();
        (!a.sync.memos, a.settings_sync.panel.signed_in())
    };
    let cx = ctx(app);
    let r = if on && !google {
        app.borrow_mut()
            .settings_sync
            .panel
            .start_sign_in(&cx, memos_on)
    } else {
        app.borrow_mut().settings_sync.panel.set(|c| c.memos = on)
    };
    told(app, r);
    refresh(app);
}

/// The toast's "Sign in" button: signs in again (every choice stays).
pub fn sign_in_again(app: &Shared) {
    let cx = glasslet_settings_sync::panel::Ctx {
        auth_lost: true,
        ..ctx(app)
    };
    let r = app
        .borrow_mut()
        .settings_sync
        .press("sync-account", now_ms(), &cx);
    told(app, r);
    refresh(app);
}

/// sync.json as the panel read it, then the header and rows.
fn refresh(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        take_panel(&mut a);
    }
    show(app);
    crate::pages::settings::refresh_settings(app);
}

/// Quitting: waits a little for a sync in flight, so what it did is
/// remembered (else the next sync settles it again, safely).
pub fn finish_before_quit(app: &Shared) {
    let rx = app.borrow_mut().sync.rx.take();
    if let Some(rx) = rx {
        let _ = rx.recv_timeout(std::time::Duration::from_secs(8));
    }
    app.borrow_mut().settings_sync.finish_before_quit();
}

/// "Change the data folder…": ask for the folder with the system's dialog
/// on a thread (it is another program), then confirm.
pub fn pick_folder_start(app: &Shared) {
    if app.borrow().sync.folder_rx.is_some() {
        return;
    }
    if std::env::var_os("GLASSLET_MEMO_DIR").is_some() {
        app.borrow_mut()
            .toast(t("GLASSLET_MEMO_DIR decides the data folder here."), 1, "");
        return;
    }
    let (tx, rx) = channel();
    let title = t("Folder for the memos (in Dropbox, OneDrive, Syncthing…)").to_string();
    std::thread::spawn(move || {
        let _ = tx.send(glasslet_shell::pick::folder(&title));
    });
    app.borrow_mut().sync.folder_rx = Some(rx);
}

/// A picked folder: ask before moving.
pub fn folder_tick(app: &Shared) {
    let got = {
        let mut a = app.borrow_mut();
        match a
            .sync
            .folder_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv)
        {
            Some(Ok(p)) => {
                a.sync.folder_rx = None;
                Some(p)
            }
            Some(Err(TryRecvError::Disconnected)) => {
                a.sync.folder_rx = None;
                Some(Ok(None))
            }
            _ => None,
        }
    };
    let Some(picked) = got else { return };
    let mut a = app.borrow_mut();
    let to = match picked {
        Ok(Some(to)) => to,
        Ok(None) => return, // cancelled
        Err(glasslet_shell::pick::NoPicker) => {
            a.toast(
                t("No folder picker here: use glasslet-cli memo sync folder PATH."),
                1,
                "",
            );
            return;
        }
    };
    if to == a.store.root {
        return;
    }
    drop(a);
    ask_move(app, &to);
}

/// "Back to the default folder": the same copy and check, to where Memo
/// keeps memos when no folder is chosen.
pub fn reset_folder(app: &Shared) {
    let to = glasslet_memo_core::default_root();
    if to == app.borrow().store.root {
        return;
    }
    let left = std::fs::read_dir(&to).is_ok_and(|mut r| r.next().is_some());
    if !left {
        ask_move(app, &to);
        return;
    }
    // Memos from before the first move are still there: they go aside
    // (service::set_aside), so deleted ones do not come back.
    let mut a = app.borrow_mut();
    a.confirm_arg = format!("aside:{}", to.to_string_lossy());
    a.list
        .set_confirm_title(t("Back to the default folder?").into());
    a.list.set_confirm_text(tf("Memos are copied to {} and checked. What is still there from before is first renamed to a folder ending in .old next to it. The current folder stays as it is; Memo then starts again from there.", &[&to.display().to_string()]).into());
    a.list.set_confirm_yes(true);
    a.list.set_confirm_id("move-folder".into());
}

fn ask_move(app: &Shared, to: &std::path::Path) {
    let mut a = app.borrow_mut();
    a.confirm_arg = to.to_string_lossy().into_owned();
    a.list.set_confirm_title(t("Move the memos?").into());
    a.list.set_confirm_text(tf("Memos are copied to {} and checked; the old folder stays as it is. Memo then starts again from there.", &[&to.display().to_string()]).into());
    a.list.set_confirm_yes(true);
    a.list.set_confirm_id("move-folder".into());
}

/// The confirmed move: copy and check, point the settings there, restart.
pub fn move_folder(app: &Shared, to: &str) {
    let (paths, from) = {
        let a = app.borrow();
        (a.sync.paths.clone(), a.store.root.clone())
    };
    let Some(paths) = paths else { return };
    let (aside, to) = match to.strip_prefix("aside:") {
        Some(t) => (true, t),
        None => (false, to),
    };
    crate::memo::save::save_all(app);
    // Copying a big folder takes a while: on a thread, then back here.
    let (tx, rx) = channel();
    let to_owned = to.to_string();
    std::thread::spawn(move || {
        let to = std::path::Path::new(&to_owned);
        let r = if aside {
            service::set_aside(to, &from).and_then(|_| service::move_folder(&paths, &from, to))
        } else {
            service::move_folder(&paths, &from, to)
        };
        let _ = tx.send(r);
    });
    app.borrow_mut().toast(t("Copying the memos…"), 0, "");
    let weak = std::rc::Rc::downgrade(app);
    let to = to.to_string();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(200),
        move || {
            let Some(app) = weak.upgrade() else { return };
            match rx.try_recv() {
                Ok(r) => moved(&app, &to, r),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    moved(&app, &to, Err(t("the copy stopped").to_string()));
                }
            }
            app.borrow_mut().sync.move_timer = None;
        },
    );
    app.borrow_mut().sync.move_timer = Some(timer);
}

fn moved(app: &Shared, to: &str, r: Result<service::Moved, String>) {
    match r {
        Ok(m) => {
            {
                let mut a = app.borrow_mut();
                // The default folder is no choice (as service::set_data_dir).
                a.prefs.data_dir = if std::path::Path::new(to) == glasslet_memo_core::default_root()
                {
                    String::new()
                } else {
                    to.to_string()
                };
                a.save_prefs();
            }
            if !m.renamed.is_empty() {
                app.borrow_mut().toast(
                    &tf(
                        "{} memos had a name taken there and came in under a new name.",
                        &[&m.renamed.len().to_string()],
                    ),
                    1,
                    "",
                );
            }
            crate::memo::save::restart(app);
        }
        Err(e) => {
            let msg = tf("Could not move the memos: {}", &[&e]);
            app.borrow_mut().toast(&msg, 1, "");
        }
    }
}
