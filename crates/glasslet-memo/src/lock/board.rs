//! Locking and unlocking a whole board.

use crate::app::Shared;
use crate::board::{open_board, refresh_boards};
use crate::lock::password::ask_password;
use crate::lock::{hide_locked_now, lock_strays, reveal_locked};
use crate::memo::save::save_win;
use glasslet_memo_core::i18n::{t, tf};
use slint::ComponentHandle;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Lock a board with its own password (asked in the list), or unlock it
/// (MEMO-LOCK-KEYS §3): a password board needs its cover open first; an
/// old locked board asks for the password of its memos when shut.
pub fn board_lock(app: &Shared, folder: &str, on: bool) {
    if on {
        ask_password(app, &format!("lock:{folder}"));
        return;
    }
    let (covered, key) = {
        let mut a = app.borrow_mut();
        (a.store.board_shut(folder), a.store.board_key(folder))
    };
    if covered {
        open_board(app, folder, None);
        app.borrow_mut()
            .toast(t("Open the board with its password first."), 1, "");
        return;
    }
    let needs = {
        let a = app.borrow();
        key.is_none()
            && a.store
                .memos
                .iter()
                .any(|m| m.board() == folder && m.locked && !a.store.vault.opens(&m.text))
    };
    if needs {
        ask_password(app, &format!("unlock:{folder}"));
        return;
    }
    save_board_wins(app, folder);
    let r = {
        let mut a = app.borrow_mut();
        a.lock.used = Instant::now();
        a.stale.list = true;
        a.stale.board = true;
        a.store.lock_board(folder, false)
    };
    board_wins_locked(app, folder);
    let failed = r.is_err();
    app.borrow_mut().toast(
        t(if failed {
            "Could not unlock the board."
        } else {
            "Board unlocked: its memos are plain again."
        }),
        i32::from(failed),
        "",
    );
    refresh_boards(app);
}

/// Make `folder` a password board of the open key `key`, then hide.
pub fn board_lock_with(app: &Shared, folder: &str, key: [u8; 16]) {
    save_board_wins(app, folder);
    let r = {
        let mut a = app.borrow_mut();
        a.lock.used = Instant::now();
        a.stale.list = true;
        a.stale.board = true;
        a.store.lock_board_with(folder, key)
    };
    board_wins_locked(app, folder);
    let (msg, bad) = match r {
        Ok((_, 0)) => (t("Board locked with its own password.").to_string(), false),
        Ok((_, left)) => (
            tf(
                "Board locked with its own password; {} memos of other passwords stay as they are.",
                &[&left.to_string()],
            ),
            true,
        ),
        Err(_) => (t("Could not lock the board.").to_string(), true),
    };
    app.borrow_mut().toast(&msg, i32::from(bad), "");
    // Also after a partial failure: the memos it did lock hide.
    hide_locked_now(app);
    refresh_boards(app);
}

/// Unsaved text of a board's windows goes in first (as it is now).
fn save_board_wins(app: &Shared, folder: &str) {
    let dirty: Vec<usize> = app
        .borrow()
        .wins
        .iter()
        .enumerate()
        .filter(|(_, w)| w.dirty && glasslet_memo_core::store::parent_of(&w.path) == folder)
        .map(|(i, _)| i)
        .collect();
    for i in dirty {
        save_win(app, i);
    }
}

/// The board's open windows show their memos' state.
fn board_wins_locked(app: &Shared, folder: &str) {
    let a = app.borrow();
    for w in &a.wins {
        if glasslet_memo_core::store::parent_of(&w.path) == folder {
            w.ui.set_locked(a.store.get(&w.path).is_some_and(|m| m.locked));
        }
    }
}

/// A password board's cover answered: open its key (password or the
/// recovery key), then its memos show.
pub fn on_board_lock_answer(app: &Shared, bid: i32, what: &str, secret: &str) {
    let Some(bi) = app.borrow().bw(bid) else {
        return;
    };
    let ui = app.borrow().boards[bi].ui.clone_strong();
    ui.set_board_lock_error("".into());
    if what != "open" && what != "recovery" {
        return;
    }
    let back = ui.get_board_lock_stage();
    ui.set_board_lock_stage(4);
    let weak = Rc::downgrade(app);
    let what = what.to_string();
    let secret = glasslet_memo_core::lock::Zeroizing::new(secret.to_string());
    // Argon2 takes a moment: the "Opening…" frame shows first.
    slint::Timer::single_shot(Duration::from_millis(40), move || {
        let Some(app) = weak.upgrade() else { return };
        board_open(&app, bid, &what, &secret, back);
    });
}

fn board_open(app: &Shared, bid: i32, what: &str, secret: &str, back: i32) {
    use glasslet_memo_core::lock::LockError;
    let Some(bi) = app.borrow().bw(bid) else {
        return;
    };
    let (ui, folder) = {
        let a = app.borrow();
        (a.boards[bi].ui.clone_strong(), a.boards[bi].folder.clone())
    };
    let r = {
        let mut a = app.borrow_mut();
        let r = if what == "open" {
            a.store.open_board(&folder, secret)
        } else {
            a.store.open_board_by_recovery(&folder, secret)
        };
        if r.is_ok() {
            a.lock.used = Instant::now();
        }
        r
    };
    if let Err(e) = r {
        ui.set_board_lock_stage(back);
        ui.set_board_lock_error(
            t(match e {
                LockError::Wrong if what == "recovery" => "That recovery key does not open it.",
                LockError::Wrong => "Wrong password.",
                _ => "The locked board could not be read.",
            })
            .into(),
        );
        ui.set_board_lock_focus(ui.get_board_lock_focus() + 1);
        return;
    }
    ui.set_board_lock_stage(0);
    reveal_locked(app);
    lock_strays(app);
    refresh_boards(app);
    // The cover's field is gone: the board takes the keys (F12, F1…).
    ui.invoke_focus_keys();
}
