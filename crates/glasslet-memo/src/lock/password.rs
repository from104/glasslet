//! The list's password dialog: setting and changing passwords.

use crate::app::Shared;
use crate::board::refresh_boards;
use crate::list::show_list;
use crate::lock::bio::bio_save;
use crate::lock::board::{board_lock, board_lock_with};
use crate::lock::{lock_if_idle, lock_strays, reveal_locked};
use crate::memo::create::new_memo;
use glasslet_memo_core::i18n::{t, tf};
use slint::{ComponentHandle, SharedString};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The list's password dialog: change a password (`change`), set a
/// board's own password (`lock:FOLDER`), or open a key for a board's
/// unlock or new memo, or the phone's lock (`unlock:`, `new:`, `bio:`).
pub fn ask_password(app: &Shared, what: &str) {
    // The dialog lives in the list: shown and in front (a board window
    // may cover it).
    show_list(app, false);
    let mut a = app.borrow_mut();
    a.pw_for = what.to_string();
    // Opened by the recovery key (the password forgotten) for one key: no
    // current password to ask, the new one is that key's. With more keys
    // open that way the current password picks the key.
    let by_rec = a
        .store
        .vault
        .keys()
        .iter()
        .filter(|k| a.store.vault.by_recovery(&k.id))
        .count();
    // A board's new password joins the recovery key, which only an open v2
    // key tells: one of the passwords in use first.
    let join = what.starts_with("lock:") && a.store.has_v2_key() && !a.store.vault.has_recovery();
    let (mode, ask_current, heading, note, go) = match what.split_once(':') {
        None => (1, by_rec != 1, "", "", ""),
        Some(("lock", _)) => (
            1,
            join,
            "Board password",
            if join {
                "Type one of your passwords first, then the board's own. Only it opens the board, and the recovery key."
            } else {
                "Only this password opens the board, and the recovery key. Memos you add to it lock with it."
            },
            "Lock",
        ),
        Some(("bio", _)) => (
            2,
            true,
            "",
            "Type the password once; then this phone's lock opens locked memos.",
            "",
        ),
        Some(("new", _)) => (
            2,
            true,
            "",
            "This board is locked: a new memo in it needs the lock open.",
            "",
        ),
        _ => (2, true, "", "Unlocking a board needs the lock open.", ""),
    };
    let tr = |s: &str| -> SharedString {
        if s.is_empty() {
            SharedString::default()
        } else {
            t(s).into()
        }
    };
    a.list.set_pw_mode(mode);
    a.list.set_pw_ask_current(ask_current);
    a.list.set_pw_heading(tr(heading));
    a.list.set_pw_note(tr(note));
    a.list.set_pw_go_label(tr(go));
    a.list.set_pw_error("".into());
    a.list.set_pw_busy(false);
    a.list.set_pw_open(true);
}

pub fn on_pw_answer(app: &Shared, what: &str, p0: &str, p1: &str, p2: &str) {
    let list = app.borrow().list.clone_strong();
    if what == "done" {
        // The new recovery key was seen: the lock may shut now.
        list.set_pw_recovery("".into());
        lock_if_idle(app);
        return;
    }
    if what == "cancel" {
        if !list.get_pw_busy() {
            list.set_pw_open(false);
            app.borrow_mut().pw_for.clear();
        }
        return;
    }
    let set = list.get_pw_mode() == 1;
    let err = if set && list.get_pw_ask_current() && p0.is_empty() {
        Some("Type the current password.")
    } else if set && p1.is_empty() || !set && p0.is_empty() {
        Some("Type a password.")
    } else if set && p1 != p2 {
        Some("The two passwords differ.")
    } else {
        None
    };
    if let Some(e) = err {
        list.set_pw_error(t(e).into());
        return;
    }
    list.set_pw_error("".into());
    list.set_pw_busy(true);
    let weak = Rc::downgrade(app);
    let (p0, p1) = (
        glasslet_memo_core::lock::Zeroizing::new(p0.to_string()),
        glasslet_memo_core::lock::Zeroizing::new(p1.to_string()),
    );
    // Argon2 takes a moment: the "Opening…" frame shows first.
    slint::Timer::single_shot(Duration::from_millis(40), move || {
        let Some(app) = weak.upgrade() else { return };
        pw_go(&app, &p0, &p1);
    });
}

/// The words for a lock error in the list's dialog.
fn pw_error_text(e: &glasslet_memo_core::lock::LockError) -> &'static str {
    use glasslet_memo_core::lock::LockError;
    match e {
        LockError::Wrong => "Wrong password.",
        LockError::NoRecovery => {
            "Open one of your locked memos first: a new password joins its recovery key."
        }
        LockError::NoKey => "No locked memo uses a password yet.",
        _ => "The locked memo could not be read.",
    }
}

fn pw_go(app: &Shared, current: &str, new: &str) {
    use glasslet_memo_core::lock::LockError;
    let list = app.borrow().list.clone_strong();
    // Taken now: a follow-up below may ask again (its own pw_for).
    let what = std::mem::take(&mut app.borrow_mut().pw_for);
    let board_new = what.strip_prefix("lock:").map(str::to_string);
    // The key the password is for: the one it opens, or (a change after
    // the recovery key) the key that key opened.
    let key: Result<Option<[u8; 16]>, LockError> = {
        let mut a = app.borrow_mut();
        let r = if board_new.is_some() {
            if list.get_pw_ask_current() {
                a.store.open_by_password(current).map(|_| None)
            } else {
                Ok(None)
            }
        } else if what == "change" && !list.get_pw_ask_current() {
            a.store
                .vault
                .keys()
                .into_iter()
                .find(|k| a.store.vault.by_recovery(&k.id))
                .map(|k| Some(k.id))
                .ok_or(LockError::Closed)
        } else {
            a.store.open_by_password(current).map(|k| Some(k.id))
        };
        if r.is_ok() {
            a.lock_used = Instant::now();
        }
        r
    };
    let key = match key {
        Ok(k) => k,
        Err(e) => {
            list.set_pw_busy(false);
            list.set_pw_error(t(pw_error_text(&e)).into());
            return;
        }
    };
    reveal_locked(app);
    refresh_boards(app);
    let new_rec = {
        let mut a = app.borrow_mut();
        !a.store.has_v2_key() && !a.store.vault.has_recovery()
    };
    if let Some(folder) = board_new {
        let name = folder.rsplit('/').next().unwrap_or(&folder).to_string();
        let r = app.borrow_mut().store.vault.new_key(new, &name, new_rec);
        list.set_pw_busy(false);
        match r {
            Ok(k) => {
                list.set_pw_open(false);
                if let Some(rec) = &k.recovery {
                    list.set_pw_recovery(rec.as_str().into());
                }
                board_lock_with(app, &folder, k.id);
            }
            Err(e) => list.set_pw_error(t(pw_error_text(&e)).into()),
        }
        return;
    }
    if what == "change" {
        let Some(id) = key else { return };
        let r = app.borrow_mut().store.change_password(&id, new, new_rec);
        list.set_pw_busy(false);
        let (k, n, failed) = match r {
            Ok(x) => x,
            Err(e) => {
                list.set_pw_error(
                    t(if matches!(e, LockError::NoRecovery) {
                        pw_error_text(&e)
                    } else {
                        "Could not change the password."
                    })
                    .into(),
                );
                return;
            }
        };
        list.set_pw_open(false);
        if let Some(rec) = &k.recovery {
            list.set_pw_recovery(rec.as_str().into());
        }
        let msg = if failed == 0 {
            tf("Password changed ({} locked memos).", &[&n.to_string()])
        } else {
            tf(
                "Password changed; {} memos still open with the old one. Change it again to retry.",
                &[&failed.to_string()],
            )
        };
        app.borrow_mut().toast(&msg, i32::from(failed != 0), "");
        return;
    }
    list.set_pw_busy(false);
    list.set_pw_open(false);
    lock_strays(app);
    match what.split_once(':') {
        Some(("unlock", f)) => board_lock(app, f, false),
        Some(("new", f)) => new_memo(app, None, Some(f)),
        Some(("bio", _)) => bio_save(app),
        _ => {}
    }
}
