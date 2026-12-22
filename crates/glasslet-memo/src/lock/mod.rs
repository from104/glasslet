//! Locked memos (MEMO-LOCK-DESIGN): locking, opening and shutting.

pub mod bio;
pub mod board;
pub mod password;

use crate::LockKey;
use crate::app::{App, Shared};
use crate::board::refresh_boards;
use crate::lock::bio::bio_offer;
use crate::memo::edit::live_relines;
use crate::memo::save::save_win;
use crate::memo::window::ready_to_type;
use crate::platform;
use glasslet_memo_core::i18n::{t, tf};
use slint::{ModelRc, SharedString};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Lock (or unlock for good) a memo from its window. Unlocking needs the
/// memo shown (its key open). Locking asks which password (MEMO-LOCK-KEYS
/// §5): an open one, a new one, or another one already in use; the very
/// first one comes with the recovery key. A password board's memo takes
/// the board's key.
pub fn lock_start(app: &Shared, id: i32, lock: bool) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    save_win(app, i);
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    let folder = glasslet_memo_core::store::parent_of(&path).to_string();
    let board_key = app.borrow_mut().store.board_key(&folder).is_some();
    if !lock || board_key {
        lock_do(app, id, lock);
        return;
    }
    let first = {
        let mut a = app.borrow_mut();
        a.lock_ask = Some((id, lock));
        a.lock_new_after = false;
        a.store.vault.keys().is_empty() && a.store.key_uses().is_empty()
    };
    ui.set_lock_error("".into());
    ui.set_lock_can_cancel(true);
    if first {
        // A recovery key kept on this device (all locked memos since
        // unlocked) is used again: no new one is shown.
        let has_rec = app.borrow().store.vault.has_recovery();
        ui.set_lock_first(!has_rec);
        ui.set_lock_stage(2);
    } else {
        ui.set_lock_keys(lock_choices(app));
        ui.set_lock_stage(5);
    }
}

/// A key as the lock's chooser shows it: its name (the old app password,
/// or "Password 1a2b3c4d" without one), and how many memos it locks.
fn lock_key_row(info: &glasslet_memo_core::lock::KeyInfo, memos: usize) -> LockKey {
    let label = if !info.name.is_empty() {
        info.name.clone()
    } else if !info.v2 {
        t("The app password").to_string()
    } else {
        tf("Password {}", &[&info.short()])
    };
    LockKey {
        id: glasslet_memo_core::lock::id_hex(&info.id).into(),
        label: label.into(),
        sub: tf("Memos: {}", &[&memos.to_string()]).into(),
    }
}

/// The chooser's rows: the open keys (the one in use first), a new
/// password, and another one of this folder not open yet.
fn lock_choices(app: &Shared) -> Vec<LockKey> {
    let mut a = app.borrow_mut();
    let uses = a.store.key_uses();
    let count = |id: &[u8; 16]| {
        uses.iter()
            .find(|u| &u.info.id == id)
            .map_or(0, |u| u.memos)
    };
    let cur = a.store.vault.current();
    let mut keys = a.store.vault.keys();
    keys.sort_by_key(|k| Some(k.id) != cur);
    let mut out: Vec<LockKey> = keys.iter().map(|k| lock_key_row(k, count(&k.id))).collect();
    out.push(LockKey {
        id: "new".into(),
        label: t("New password").into(),
        sub: t("Only it opens this memo").into(),
    });
    if uses.iter().any(|u| !a.store.vault.is_key_open(&u.info.id)) {
        out.push(LockKey {
            id: "other".into(),
            label: t("Another password").into(),
            sub: t("One your other memos use").into(),
        });
    }
    out
}

/// Stage 1 over a sealed memo: its key's name heads it ("" none).
pub fn sealed_heading(a: &App, path: &str) -> SharedString {
    a.store
        .get(path)
        .and_then(|m| glasslet_memo_core::lock::key_info(&m.text))
        .map(|k| k.name)
        .unwrap_or_default()
        .into()
}

/// The chooser's answer: a key open here locks the memo now; "new" asks
/// a new password; "other" asks one in use.
fn lock_key_chosen(app: &Shared, id: i32, key: &str) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    match key {
        "new" => {
            let (has_v2, has_rec) = {
                let mut a = app.borrow_mut();
                (a.store.has_v2_key(), a.store.vault.has_recovery())
            };
            if has_v2 && !has_rec {
                // The new key is sealed to the recovery key, which only an
                // open v2 key tells: one of the passwords first.
                app.borrow_mut().lock_new_after = true;
                ui.set_lock_ask(
                    t("Your password").into(),
                    t("A new password joins your recovery key: type one of your passwords first.")
                        .into(),
                );
                ui.set_lock_stage(1);
            } else {
                ui.set_lock_first(!has_v2 && !has_rec);
                ui.set_lock_stage(2);
            }
        }
        "other" => {
            ui.set_lock_ask(
                t("Another password").into(),
                t("Type the password to lock this memo with.").into(),
            );
            ui.set_lock_stage(1);
        }
        hex => {
            let found = {
                let mut a = app.borrow_mut();
                let k = a
                    .store
                    .vault
                    .keys()
                    .into_iter()
                    .find(|k| glasslet_memo_core::lock::id_hex(&k.id) == hex);
                if let Some(k) = &k {
                    a.store.vault.set_current(&k.id);
                }
                k.is_some()
            };
            if !found {
                // Shut meanwhile (F12, the idle minutes): choose again.
                ui.set_lock_keys(lock_choices(app));
                return;
            }
            let ask = app.borrow_mut().lock_ask.take();
            if let Some((wid, lock)) = ask {
                lock_do(app, wid, lock);
            }
        }
    }
}

/// The lock is open: lock or unlock the memo of window `id`.
pub fn lock_do(app: &Shared, id: i32, lock: bool) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    // Its own question (if it asked) is answered.
    if matches!(ui.get_lock_stage(), 1 | 2 | 5) && !(ui.get_locked() && ui.get_read_only()) {
        ui.set_lock_stage(0);
        ui.set_lock_can_cancel(false);
    }
    let done = {
        let mut a = app.borrow_mut();
        a.lock_used = Instant::now();
        let r = if lock {
            a.store.lock(&path)
        } else {
            a.store.unlock(&path)
        };
        a.list_stale = true;
        a.board_stale = true;
        r.is_ok()
    };
    if done {
        ui.set_locked(lock);
        app.borrow_mut().toast(
            t(if lock {
                "Memo locked."
            } else {
                "Memo unlocked for good."
            }),
            0,
            "",
        );
        // A memo just locked hides at once, not after the idle minutes.
        if lock {
            hide_locked_now(app);
        }
    } else {
        app.borrow_mut().toast(
            t(if lock {
                "Could not lock the memo."
            } else {
                "Could not unlock the memo."
            }),
            1,
            "",
        );
    }
}

pub fn on_memo_lock_answer(
    weak: &Weak<RefCell<App>>,
    id: i32,
    what: SharedString,
    p1: SharedString,
    p2: SharedString,
) {
    let Some(app) = weak.upgrade() else { return };
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    ui.set_lock_error("".into());
    let set = what.strip_prefix("set:").map(str::to_string);
    match what.as_str() {
        "cancel" => {
            let path = {
                let mut a = app.borrow_mut();
                a.lock_ask = None;
                a.lock_new_after = false;
                a.wins[i].path.clone()
            };
            // A locked memo stays hidden while its key is shut.
            let sealed = ui.get_read_only() && ui.get_locked();
            if sealed {
                ui.set_lock_ask(sealed_heading(&app.borrow(), &path), "".into());
            }
            ui.set_lock_stage(i32::from(sealed));
            ui.set_lock_can_cancel(false);
        }
        "done" => {
            ui.set_recovery("".into());
            ui.set_lock_stage(0);
            // A lock asked for while the key was shown shuts now.
            lock_if_idle(&app);
            // The lock shut while the key was shown: hide the text now.
            if app.borrow().store.vault.is_open() {
                ready_to_type(&ui);
            } else {
                shut_lock(&app);
            }
        }
        "bio" => bio_offer(&app, id),
        w if w.starts_with("key:") => lock_key_chosen(&app, id, &w[4..]),
        _ if set.is_some() && p1.is_empty() => ui.set_lock_error(t("Type a password.").into()),
        _ if set.is_some() && p1 != p2 => ui.set_lock_error(t("The two passwords differ.").into()),
        _ if set.is_some() || what == "open" || what == "recovery" => {
            let back = ui.get_lock_stage();
            ui.set_lock_stage(4);
            // Argon2 takes a moment: the "Opening…" frame shows first.
            let weak = weak.clone();
            let what = if set.is_some() {
                "set".to_string()
            } else {
                what.to_string()
            };
            let name = set.unwrap_or_default();
            let p1 = glasslet_memo_core::lock::Zeroizing::new(p1.to_string());
            slint::Timer::single_shot(Duration::from_millis(40), move || {
                let Some(app) = weak.upgrade() else { return };
                lock_open(&app, id, &what, &p1, &name, back);
            });
        }
        _ => {}
    }
}

/// Open a key with a password (this window's memo's key, or for a lock
/// the key it opens) or every key with the recovery key, or make a new
/// key; then do what was asked and show the hidden memos it opens.
fn lock_open(app: &Shared, id: i32, what: &str, secret: &str, name: &str, back: i32) {
    use glasslet_memo_core::lock::LockError;
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let mut recovery = None;
    let opened: Result<Option<[u8; 16]>, LockError> = {
        let mut a = app.borrow_mut();
        let path = a.wins[i].path.clone();
        // This window's memo, sealed: only its own key is tried.
        let own = a
            .store
            .get(&path)
            .filter(|m| m.locked)
            .map(|m| m.text.clone())
            .filter(|t| !a.store.vault.opens(t));
        let r = match (what, own) {
            ("set", _) => {
                let new_rec = !a.store.has_v2_key() && !a.store.vault.has_recovery();
                a.store.vault.new_key(secret, name, new_rec).map(|k| {
                    recovery = k.recovery;
                    Some(k.id)
                })
            }
            ("open", Some(t)) => a
                .store
                .vault
                .open_with_password(secret, &t)
                .map(|k| Some(k.id)),
            ("open", None) => a.store.open_by_password(secret).map(|k| Some(k.id)),
            (_, Some(t)) => a
                .store
                .vault
                .open_with_recovery(secret, &t)
                .map(|k| Some(k.id)),
            (_, None) => a.store.open_by_recovery(secret).map(|_| None),
        };
        if r.is_ok() {
            a.lock_used = Instant::now();
        }
        r
    };
    let key = match opened {
        Ok(k) => k,
        Err(e) => {
            ui.set_lock_stage(back);
            ui.set_lock_error(
                t(match e {
                    LockError::Wrong if what == "recovery" => "That recovery key does not open it.",
                    LockError::Wrong => "Wrong password.",
                    LockError::NoRecovery => {
                        "Open one of your locked memos first: a new password joins its recovery key."
                    }
                    LockError::NoKey => "No locked memo uses a password yet.",
                    _ => "The locked memo could not be read.",
                })
                .into(),
            );
            return;
        }
    };
    let new_after = std::mem::take(&mut app.borrow_mut().lock_new_after);
    // A lock asked for here: the password typed (or the new one) locks it.
    let asking = app.borrow().lock_ask.is_some_and(|(w, l)| w == id && l);
    if let Some(k) = key
        && (what == "set" || (asking && !new_after))
    {
        app.borrow_mut().store.vault.set_current(&k);
    }
    // Every hidden memo of the keys open now shows, this one too.
    reveal_locked(app);
    lock_strays(app);
    refresh_boards(app);
    if new_after {
        ui.set_lock_first(false);
        ui.set_lock_stage(2);
        return;
    }
    ui.set_lock_can_cancel(false);
    ui.set_lock_stage(0);
    // The recovery key shows before the lock is done: a memo locked now
    // hides only once the key is written down ("done").
    let shown = recovery.is_some();
    if let Some(r) = recovery {
        ui.set_recovery(r.as_str().into());
        ui.set_lock_stage(3);
    }
    let ask = app.borrow_mut().lock_ask.take();
    if let Some((wid, lock)) = ask {
        lock_do(app, wid, lock);
    }
    if !shown && app.borrow().store.vault.is_open() {
        ready_to_type(&ui);
    }
}

/// The lock opened: every window hiding a locked memo shows it.
pub fn reveal_locked(app: &Shared) {
    // Said where it is seen: on the memos it opens (a phone shows only the
    // memo; the list may be closed), and as a toast after the caller's own
    // ("Memo locked." would take its place at once).
    let warn = app.borrow_mut().store.vault.take_recovery_mismatch();
    if warn {
        let weak = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(600), move || {
            if let Some(app) = weak.upgrade() {
                app.borrow_mut().toast(t("A locked memo names another recovery key than this device keeps. If no second recovery key was made, someone who knows its password changed it. New keys still use the recovery key kept here."), 1, "");
            }
        });
    }
    let n = app.borrow().wins.len();
    for i in 0..n {
        let (ui, path) = {
            let a = app.borrow();
            (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
        };
        // Hidden: asking (1) or opening (4).
        if !(ui.get_locked() && matches!(ui.get_lock_stage(), 1 | 4)) {
            continue;
        }
        let shown = app.borrow_mut().shown_text(&path);
        let Some((text, false)) = shown else { continue };
        let lossy = app.borrow().store.get(&path).is_some_and(|m| m.lossy);
        ui.set_source(text.into());
        ui.set_edit_line(-1);
        live_relines(&ui);
        ui.set_read_only(lossy);
        ui.set_lock_can_cancel(false);
        ui.set_lock_stage(0);
        if warn {
            ui.set_notice(t("A locked memo names another recovery key than this device keeps. If no second recovery key was made, someone who knows its password changed it. New keys still use the recovery key kept here.").into());
        }
    }
}

/// Shut the lock after the chosen minutes without use: locked memos'
/// windows are saved and hide their text again.
pub fn lock_if_idle(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        if !a.store.vault.is_open() {
            a.lock_due = false;
            return;
        }
        if a.prefs.lock_after == 0 && !a.lock_due {
            return;
        }
        // A recovery key on screen is in use.
        if a.wins.iter().any(|w| w.ui.get_lock_stage() == 3) || !a.list.get_pw_recovery().is_empty()
        {
            a.lock_used = Instant::now();
            return;
        }
        // Typing in a locked memo counts as use.
        let typing = a
            .wins
            .iter()
            .filter(|w| w.ui.get_locked())
            .map(|w| w.edited_at)
            .max();
        if let Some(t) = typing
            && t > a.lock_used
        {
            a.lock_used = t;
        }
        if !a.lock_due
            && a.lock_used.elapsed() < Duration::from_secs(u64::from(a.prefs.lock_after) * 60)
        {
            return;
        }
        // Unsaved or held text stays until it is on disk.
        if a.wins
            .iter()
            .any(|w| w.ui.get_locked() && (w.dirty || w.held))
        {
            return;
        }
    }
    shut_lock(app);
}

/// Forget the lock's keys; locked memos' windows hide their text.
fn shut_lock(app: &Shared) {
    let mut a = app.borrow_mut();
    a.store.vault.shut();
    a.lock_due = false;
    a.lock_ask = None;
    a.lock_new_after = false;
    for w in &a.wins {
        if !w.ui.get_locked() || w.ui.get_lock_stage() == 3 {
            continue;
        }
        w.ui.set_lock_ask(sealed_heading(&a, &w.path), "".into());
        w.ui.set_source("".into());
        w.ui.set_edit_line(-1);
        w.ui.set_lines(ModelRc::default());
        w.ui.set_src_lines(ModelRc::default());
        w.ui.set_read_only(true);
        w.ui.set_lock_can_cancel(false);
        w.ui.set_lock_stage(1);
    }
    a.list_stale = true;
    // Password boards cover again.
    a.board_stale = true;
}

/// A memo window's title: a locked memo's own only while titles are not
/// hidden (the window bar and the screen reader show it).
pub fn win_title(locked: bool, hide: bool, text: &str) -> String {
    if locked && hide {
        t("Locked memo").to_string()
    } else {
        glasslet_memo_core::names::title_of(text)
    }
}

/// The screen locked (the phone's screen went off): locked memos close
/// now, after their windows' text is saved (MEMO-LOCK-DESIGN §9.4).
pub fn screen_lock_check(app: &Shared) {
    let n = platform::screen_locks();
    let due = {
        let mut a = app.borrow_mut();
        if n == a.screen_locks {
            return;
        }
        a.screen_locks = n;
        a.prefs.lock_on_screen_lock && a.store.vault.is_open()
    };
    if due {
        hide_locked_now(app);
    }
}

/// Shut the lock now (a memo just locked, the … menu's "Hide locked memos",
/// F12, `glasslet-cli memo hide`, the screen lock): locked memos' windows
/// save their text, then hide it (MEMO-LOCK-DESIGN §9.6). Text held by an
/// outside change, or a recovery key on screen, keeps the lock open until
/// it is done; returns false then.
pub fn hide_locked_now(app: &Shared) -> bool {
    if !app.borrow().store.vault.is_open() {
        return true;
    }
    let dirty: Vec<usize> = app
        .borrow()
        .wins
        .iter()
        .enumerate()
        .filter(|(_, w)| w.ui.get_locked() && w.dirty)
        .map(|(i, _)| i)
        .collect();
    for i in dirty {
        save_win(app, i);
    }
    app.borrow_mut().lock_due = true;
    lock_if_idle(app);
    !app.borrow().store.vault.is_open()
}

/// "Hide locked memos" asked for: a note when the lock cannot shut yet.
pub fn hide_locked_asked(app: &Shared) {
    if hide_locked_now(app) {
        return;
    }
    let key = app.borrow().wins.iter().any(|w| w.ui.get_lock_stage() == 3);
    if !key {
        app.borrow_mut()
            .toast(t("Locked memos hide once their text is saved."), 1, "");
    }
}

/// Plain memos that came into a locked board (a sync, an older app):
/// locked now, while the lock is open.
pub fn lock_strays(app: &Shared) {
    let done = app.borrow_mut().store.lock_strays();
    if done.is_empty() {
        return;
    }
    let mut a = app.borrow_mut();
    for p in &done {
        if let Some(i) = a.win_of(p) {
            a.wins[i].ui.set_locked(true);
        }
    }
    a.list_stale = true;
    a.board_stale = true;
}
