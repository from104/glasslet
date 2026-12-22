//! Cloud sync in the window (DAY-DESIGN §31.8). The network work runs on a
//! thread with its own `Store`; the files it writes reach this window as
//! outside changes. Syncs on start, 3 s after a change here, and every
//! 5 minutes; after errors 1, 2, 4 … at most 30 minutes (§31.3). Offline
//! it waits quietly: no error shown, only the next try.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use glasslet_day_core::store::Store;
use glasslet_day_sync::engine::ErrorKind;
use glasslet_day_sync::{Accounts, Report, State, service};
use slint::SharedString;

use crate::app::{Shared, now_ms};
use crate::i18n::{t, tf};

const EVERY: i64 = 5 * 60_000;
const AFTER_WRITE: i64 = 3_000;
/// The first retry after an error; it doubles up to `MAX_WAIT`.
const RETRY: i64 = 60_000;
const MAX_WAIT: i64 = 30 * 60_000;
/// How often accounts.json is looked at for a change made outside this
/// window (`glasslet-cli day account add`, another window).
const LOOK: i64 = 5_000;

/// When to try again after `fails` failures in a row: 1, 2, 4 … 30 minutes.
fn retry_at(now: i64, fails: u32) -> i64 {
    now + glasslet_shell::time::retry_wait(RETRY, fails, MAX_WAIT)
}

enum Msg {
    Synced {
        manual: bool,
        out: Vec<(String, Report)>,
    },
    Added(Result<(String, Report), String>),
}

#[derive(Default)]
pub struct Sync {
    rx: Option<Receiver<Msg>>,
    /// Accounts that are on (0: nothing to do, no indicator).
    accounts: usize,
    /// How each of them signs in, to see a change made elsewhere.
    signs: Vec<String>,
    next: i64,
    fails: u32,
    writes: u64,
    dirty_at: Option<i64>,
    /// The last error, "" when the last sync went well.
    error: String,
    last_ok: i64,
    /// accounts.json's time when last read, and when it was last looked at.
    seen: Option<std::time::SystemTime>,
    looked: i64,
}

fn accounts_time(config: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(Accounts::file(config))
        .and_then(|m| m.modified())
        .ok()
}

fn config_state(app: &Shared) -> (PathBuf, PathBuf, glasslet_day_core::store::Roots) {
    let a = app.borrow();
    (a.config.clone(), a.roots.state.clone(), a.roots.clone())
}

/// Reads the accounts again (after adding or removing one).
pub fn load(app: &Shared) {
    let (config, state, _) = config_state(app);
    let accs = Accounts::load(&config);
    let on: Vec<_> = accs.list.iter().filter(|a| a.on).collect();
    let last_ok = on
        .iter()
        .map(|a| State::load(&state, &a.id).last_ok)
        .max()
        .unwrap_or(0);
    let mut a = app.borrow_mut();
    // An account that was not there before, or signs in another way now,
    // syncs at once. Not the calendars: every sync writes those.
    let sign: Vec<_> = on
        .iter()
        .map(|a| {
            [&a.id, &a.suite, &a.email, &a.url, &a.user]
                .map(String::as_str)
                .join("\n")
        })
        .collect();
    if sign.iter().any(|s| !a.sync.signs.contains(s)) {
        a.sync.next = 0;
        a.sync.fails = 0;
    }
    a.sync.signs = sign;
    a.sync.accounts = on.len();
    a.sync.last_ok = a.sync.last_ok.max(last_ok);
    a.sync.seen = accounts_time(&config);
    drop(a);
    show(app);
}

/// The header's sync button: hidden without accounts.
fn show(app: &Shared) {
    let a = app.borrow();
    let s = &a.sync;
    let settings = settings_note(&a.settings_sync.shown()).filter(|(bad, _)| *bad);
    let (state, note) = if s.accounts == 0 {
        (0, String::new())
    } else if s.rx.is_some() {
        (1, t("Syncing…").to_string())
    } else if !s.error.is_empty() {
        (3, tf("Sync failed: {}", &[&s.error]))
    } else if let Some((_, n)) = settings {
        // The calendars are fine; the settings sync is not (quietly here).
        (3, n)
    } else if s.last_ok > 0 {
        (2, tf("Synced {}", &[&ago(now_ms() - s.last_ok)]))
    } else {
        (2, t("Sync now").to_string())
    };
    a.ui.set_sync_state(state);
    a.ui.set_sync_note(SharedString::from(note));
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

/// Quitting: waits a little for a sync in flight, so what it sent is
/// remembered (else the next sync sends it again).
pub fn finish_before_quit(app: &Shared) {
    let rx = app.borrow_mut().sync.rx.take();
    if let Some(rx) = rx {
        let _ = rx.recv_timeout(std::time::Duration::from_secs(8));
    }
    app.borrow_mut().settings_sync.finish_before_quit();
}

/// Every second: picks up a finished sync and starts the next one when due.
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
                a.sync.error = t("the sync stopped").to_string();
                a.sync.fails += 1;
                a.sync.next = retry_at(now_ms(), a.sync.fails);
                None
            }
            _ => None,
        }
    };
    if let Some(m) = msg {
        finished(app, m);
    }
    let now = now_ms();
    // An account added or removed outside this window: read them again.
    if now - app.borrow().sync.looked >= LOOK {
        let config = app.borrow().config.clone();
        let t = accounts_time(&config);
        let mut a = app.borrow_mut();
        a.sync.looked = now;
        let changed = t != a.sync.seen;
        drop(a);
        if changed {
            load(app);
        }
    }
    // Day's calendars use their own lock: no need to wait for them.
    let shown_changed = app.borrow_mut().settings_sync.tick(now, false);
    // A sign-in's or sign-out's end, for when Settings is closed.
    let news = app
        .borrow_mut()
        .settings_sync
        .panel
        .take_news(crate::i18n::lang());
    if let Some((bad, words)) = news {
        app.borrow_mut().toast(&words, i32::from(bad), "");
    }
    if shown_changed {
        show(app);
        if app.borrow().ui.get_page() == "settings" {
            crate::settings_page::settings_rows(app);
        }
    }
    let due = {
        let mut a = app.borrow_mut();
        let writes = a.store.writes;
        let s = &mut a.sync;
        if writes != s.writes {
            s.writes = writes;
            s.dirty_at = Some(now);
        }
        s.accounts > 0
            && s.rx.is_none()
            && (now >= s.next || s.dirty_at.is_some_and(|d| now - d >= AFTER_WRITE))
            // `glasslet-cli sync pause`: read only when a sync is due.
            && !glasslet_shell::sync_pause::paused_now()
    };
    if due {
        start(app, false);
    } else if now % 30_000 < 1_000 {
        show(app); // "n min ago" moves on
    }
}

/// Syncs every account now (the header button, ≡ Sync now, settings).
pub fn start(app: &Shared, manual: bool) {
    if app.borrow().sync.rx.is_some() {
        if manual {
            app.borrow_mut().toast(t("Already syncing"), 0, "");
        }
        return;
    }
    if app.borrow().sync.accounts == 0 {
        if manual {
            app.borrow_mut()
                .toast(t("No cloud calendars yet: add one in Settings"), 0, "");
        }
        return;
    }
    let (config, state, roots) = config_state(app);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut store = Store::load(roots);
        let out = service::sync_all(&mut store, &config, &state, None, now_ms());
        let _ = tx.send(Msg::Synced { manual, out });
    });
    {
        let mut a = app.borrow_mut();
        a.sync.rx = Some(rx);
        a.sync.dirty_at = None;
    }
    show(app);
}

fn finished(app: &Shared, m: Msg) {
    let now = now_ms();
    match m {
        Msg::Synced { manual, out } => {
            let errors: Vec<String> = out
                .iter()
                .flat_map(|(n, r)| r.errors.iter().map(move |e| format!("{n}: {e}")))
                .collect();
            let changed: usize = out
                .iter()
                .map(|(_, r)| r.pulled + r.removed_here + r.new_calendars)
                .sum();
            let conflicts: usize = out.iter().map(|(_, r)| r.conflicts).sum();
            // Offline only: no error shown, the next try waits (§31.3).
            let offline = quiet_offline(&out);
            {
                let mut a = app.borrow_mut();
                if errors.is_empty() {
                    a.sync.error.clear();
                    a.sync.fails = 0;
                    a.sync.last_ok = now;
                    a.sync.next = now + EVERY;
                } else {
                    if !offline || manual {
                        a.sync.error.clone_from(&errors[0]);
                    }
                    a.sync.fails += 1;
                    a.sync.next = retry_at(now, a.sync.fails);
                }
            }
            // The files it wrote reach the window as outside changes (beat),
            // which also tells an open sheet that its event changed.
            let _ = changed;
            if conflicts > 0 {
                app.borrow_mut().toast(
                    &tf(
                        "{} events changed both here and there: both kept (marked !)",
                        &[&conflicts.to_string()],
                    ),
                    1,
                    "",
                );
            } else if !manual && out.iter().any(|(_, r)| r.kind == Some(ErrorKind::PutBack)) {
                // The next sync clears the error: say why it is back.
                app.borrow_mut()
                    .toast(error_text(ErrorKind::PutBack), 1, "");
            } else if manual {
                let note = if !errors.is_empty() {
                    tf("Sync failed: {}", &[&errors[0]])
                } else if changed > 0 {
                    tf("Synced: {} changes from the cloud", &[&changed.to_string()])
                } else {
                    t("Synced: up to date").to_string()
                };
                app.borrow_mut()
                    .toast(&note, i32::from(!errors.is_empty()), "");
            }
        }
        Msg::Added(r) => {
            match r {
                Ok((name, rep)) => {
                    let n = rep.pulled;
                    app.borrow_mut().toast(
                        &tf("Added {}: {} events", &[&name, &n.to_string()]),
                        0,
                        "",
                    );
                    app.borrow_mut().sync.last_ok = now;
                    app.borrow_mut().sync.next = now + EVERY;
                }
                Err(e) => {
                    app.borrow_mut()
                        .toast(&tf("Could not add the account: {}", &[&e]), 1, "");
                }
            }
            load(app);
            if app.borrow().ui.get_page() == "settings" {
                crate::settings_page::settings_rows(app);
            }
        }
    }
    show(app);
}

/// Every error of the run is "the network could not be reached".
fn quiet_offline(out: &[(String, Report)]) -> bool {
    let errors: usize = out.iter().map(|(_, r)| r.errors.len()).sum();
    errors > 0 && out.iter().all(|(_, r)| r.offline == r.errors.len())
}

/// Where the Google OAuth client comes from.
enum GoogleClient {
    /// The Suite's file or the built-in one: nothing to hand in.
    Ready,
    /// A client file's text.
    Text(String),
}

/// The Google OAuth client: the saved one, else the newest
/// `client_secret_*.json` in Downloads (DAY-DESIGN §31.6).
fn google_client(config: &std::path::Path) -> Option<GoogleClient> {
    if glasslet_day_sync::glasslet_google::oauth::has_client(config.parent().unwrap_or(config)) {
        return Some(GoogleClient::Ready);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dl = PathBuf::from(home).join("Downloads");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dl)
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("client_secret_")
                && e.file_name().to_string_lossy().ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    std::fs::read_to_string(&found.last()?.1)
        .ok()
        .map(GoogleClient::Text)
}

pub fn add_google(app: &Shared) {
    if app.borrow().sync.rx.is_some() {
        app.borrow_mut().toast(t("Already syncing"), 0, "");
        return;
    }
    let (config, state, roots) = config_state(app);
    let Some(client) = google_client(&config) else {
        app.borrow_mut()
            .toast(t("Google sign-in is not available in this build"), 1, "");
        return;
    };
    let client = match client {
        GoogleClient::Ready => None,
        GoogleClient::Text(text) => Some(text),
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut store = Store::load(roots);
        let open = |url: &str| crate::platform::open_url(url);
        let r = service::add_google(
            &mut store,
            &config,
            &state,
            client.as_deref(),
            &open,
            now_ms,
        )
        .map(|(a, rep)| (a.name, rep));
        let _ = tx.send(Msg::Added(r));
    });
    app.borrow_mut().sync.rx = Some(rx);
    app.borrow_mut()
        .toast(t("Sign in to Google in your browser…"), 0, "");
    show(app);
}

pub fn add_caldav(app: &Shared, url: String, user: String, password: String) {
    if crate::platform::MOBILE {
        return;
    }
    if app.borrow().sync.rx.is_some() {
        app.borrow_mut().toast(t("Already syncing"), 0, "");
        return;
    }
    let (config, state, roots) = config_state(app);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut store = Store::load(roots);
        let r = service::add_caldav(
            &mut store,
            &config,
            &state,
            &url,
            &user,
            &password,
            now_ms(),
        )
        .map(|(a, rep)| (a.name, rep));
        let _ = tx.send(Msg::Added(r));
    });
    app.borrow_mut().sync.rx = Some(rx);
    app.borrow_mut().toast(t("Signing in…"), 0, "");
    show(app);
}

pub fn remove(app: &Shared, id: &str) {
    if app.borrow().sync.rx.is_some() {
        app.borrow_mut().toast(
            t("Wait for the sync to finish, then remove the account"),
            1,
            "",
        );
        return;
    }
    let (config, state, _) = config_state(app);
    match service::remove(&config, &state, id) {
        Ok(a) => app.borrow_mut().toast(
            &tf(
                "Removed {} (its calendars stay here, no longer synced)",
                &[&a.name],
            ),
            0,
            "",
        ),
        Err(e) => app.borrow_mut().toast(&e, 1, ""),
    }
    load(app);
}

/// A sync error in a few words, by kind.
fn error_text(k: ErrorKind) -> &'static str {
    t(match k {
        ErrorKind::Offline => "Could not reach the network",
        ErrorKind::SignIn => "Sign in again",
        ErrorKind::Server => "The server answered with an error",
        ErrorKind::Changed => "Changed on the server; synced again next time",
        ErrorKind::PutBack => "An event cannot move to that calendar; put back",
        ErrorKind::Local => "Could not write the event files here",
        ErrorKind::Other => "Could not sync",
    })
}

/// Settings rows: each account with its state, then the ways to add one.
pub fn rows(app: &Shared) -> Vec<crate::SettingRow> {
    let (config, state, _) = config_state(app);
    let accs = Accounts::load(&config);
    let mut rows = vec![crate::settings_page::srow("", "", 0, false, "")];
    for acc in &accs.list {
        let st = State::load(&state, &acc.id);
        // Short and translated; the whole text is in the error log.
        let note = if !st.last_error.is_empty() {
            // Each says it failed; no "Failed:" in front, so it fits.
            error_text(st.last_error_kind).to_string()
        } else if st.last_ok > 0 {
            tf("Synced {}", &[&ago(now_ms() - st.last_ok)])
        } else {
            t("Not synced yet").to_string()
        };
        let mut r = crate::settings_page::srow(&format!("acct:{}", acc.id), "", 2, false, &note);
        r.label = format!(
            "{} · {}",
            acc.name,
            tf("{} calendars", &[&acc.calendars.len().to_string()])
        )
        .into();
        rows.push(r);
    }
    let mut add = crate::settings_page::srow("acct-add", "Add a cloud calendar", 4, false, "");
    // Phone (v1): Google only. A CalDAV password would sit in a plain file
    // there (docs/MOBILE-DAY.md).
    add.options = if crate::platform::MOBILE {
        crate::view::model(vec![SharedString::from("Google")])
    } else {
        crate::view::model(vec![
            SharedString::from("Google"),
            SharedString::from("iCloud"),
            t("Naver").into(),
            SharedString::from("CalDAV"),
        ])
    };
    rows.push(add);
    rows
}

/// A press on an account row or on an "add" button.
pub fn setting(app: &Shared, key: &str, idx: Option<i32>) -> bool {
    if let Some(id) = key.strip_prefix("acct:") {
        crate::menu::popup(
            app,
            "account",
            id,
            &[
                ("sync", t("Sync now")),
                ("", ""),
                ("remove", t("Remove this account…")),
            ],
            None,
        );
        return true;
    }
    if key != "acct-add" {
        return false;
    }
    match idx {
        Some(0) => add_google(app),
        Some(1) => crate::quick_line::ask_caldav(app, "https://caldav.icloud.com"),
        Some(2) => crate::quick_line::ask_caldav(app, "https://caldav.calendar.naver.com"),
        Some(3) => crate::quick_line::ask_caldav(app, ""),
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_wait_1_2_4_8_16_30_minutes() {
        let mins: Vec<i64> = (1..=7).map(|f| retry_at(0, f) / 60_000).collect();
        assert_eq!(mins, [1, 2, 4, 8, 16, 30, 30]);
    }

    #[test]
    fn only_a_wholly_offline_run_is_quiet() {
        let off = Report {
            errors: vec!["network: dns".into()],
            offline: 1,
            ..Report::default()
        };
        let other = Report {
            errors: vec!["server answered 500: x".into()],
            ..Report::default()
        };
        assert!(quiet_offline(&[("a".into(), off.clone())]));
        assert!(!quiet_offline(&[("a".into(), off), ("b".into(), other)]));
        assert!(
            !quiet_offline(&[("a".into(), Report::default())]),
            "no error: nothing to hide"
        );
    }
}
