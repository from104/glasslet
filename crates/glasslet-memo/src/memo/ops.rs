//! What a memo's menu does: hide, delete and undo, share, move.

use crate::app::{App, Shared, UNDO_FOR};
use crate::board::basket::move_to_basket;
use crate::board::board_paths;
use crate::board::place::place_board_memos;
use crate::list::{show_list, toggle_list};
use crate::lock::{hide_locked_asked, lock_start};
use crate::memo::edit::live_relines;
use crate::memo::save::{remember_geometry, save_all, save_and_name, save_win, save_win_as};
use crate::memo::window::{apply_on_top, open_memo};
use crate::remind::remind_chose;
use crate::{platform, remind};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::{t, tf};
use glasslet_memo_core::store::Trashed;
use slint::ComponentHandle;
use std::time::Instant;

/// × on a memo: hide it (not delete). An empty memo goes to the trash.
pub fn hide_memo(app: &Shared, id: i32) {
    if put_away(app, id) {
        quit_if_nothing_shown(app);
    }
}

/// A memo saved and off the screen. False: it stays (it shows Undo, or asks
/// which text to keep).
pub fn put_away(app: &Shared, id: i32) -> bool {
    let i = app.borrow().win(id);
    let Some(i) = i else { return false };
    if app.borrow().wins[i].deleted.is_some() {
        return false;
    }
    save_and_name(app, i);
    // Changed outside while typed in: it stays until the user chooses.
    if app.borrow().wins[i].held {
        let ui = app.borrow().wins[i].ui.clone_strong();
        ui.bring_to_front();
        return false;
    }
    remember_geometry(app);
    let mut a = app.borrow_mut();
    let path = a.wins[i].path.clone();
    let ui = a.wins[i].ui.clone_strong();
    // A locked memo whose key is shut shows no text (lock stage 1 and up):
    // that is not an empty memo, and closing it never trashes it.
    // Nor is one that only filled a wide screen and was never used.
    let empty = ui.get_source().trim().is_empty()
        && ui.get_lock_stage() == 0
        && !(platform::MOBILE && a.pane.auto);
    // A hidden window kept its renderer and surfaces (about 5 MB each: 40
    // memos opened and closed once held 196 MB). Saved and asking nothing,
    // it goes; opening the memo makes a new one. So does a phone's frame.
    let w = &a.wins[i];
    let drop_win = empty
        || ((platform::MOBILE || ui.memo_window().is_some())
            && !w.dirty
            && !w.failed
            && ui.get_lock_stage() <= 1);
    if empty {
        let _ = a.store.trash(&path);
        a.prefs.memos.remove(&path);
    } else {
        // Hidden, on the desktop as on a board (the list shows it again).
        a.prefs.memos.entry(path).or_default().state = WinState::Hidden;
    }
    if drop_win {
        a.wins.remove(i);
        if a.lock.ask.is_some_and(|(w, _)| w == id) {
            a.lock.ask = None;
            a.lock.new_after = false;
        }
    }
    a.save_prefs();
    a.stale.list = true;
    a.stale.board = true;
    drop(a);
    let _ = ui.hide();
    if drop_win {
        ui.forget();
    }
    true
}

/// The last window closed: the app stays in the tray (Quit is there). Only
/// without a tray does it end, so it never runs unseen.
pub fn quit_if_nothing_shown(app: &Shared) {
    // A phone has one screen: what closed gives it back to the list.
    if platform::MOBILE {
        save_all(app);
        show_list(app, false);
        return;
    }
    if app.borrow().has_tray {
        save_all(app);
        return;
    }
    if !app.borrow().any_visible() {
        save_all(app);
        let _ = slint::quit_event_loop();
    }
}

/// Delete (Ctrl+D, the menu): to the trash at once, no question. The
/// window shows Undo for a few seconds; Ctrl+Z in the list undoes it too.
pub fn delete_memo(app: &Shared, id: i32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    // What the window shows is what goes to the trash (also when the file
    // changed outside meanwhile).
    let held = app.borrow().wins[i].held;
    save_win_as(app, i, held, false);
    let mut a = app.borrow_mut();
    let path = a.wins[i].path.clone();
    let label = memo_label(&a, &path);
    match a.store.trash(&path) {
        Ok(tr) => {
            // Its reminder goes with it (and comes back with Undo).
            remind::trashed(&path);
            a.undo.push(tr.clone());
            a.undo_groups.push(1);
            a.wins[i].deleted = Some((Instant::now() + UNDO_FOR, tr));
            a.stale.list = true;
            a.stale.board = true;
            let ui = a.wins[i].ui.clone_strong();
            ui.set_menu_open(false);
            ui.set_deleted(true);
            // A phone's memo over the list says it itself, over the toast's place.
            let covered = platform::MOBILE && !a.list.get_two();
            if !covered
                && (a.list.window().is_visible()
                    || a.boards.iter().any(|b| b.ui.window().is_visible()))
            {
                a.toast(
                    &tf("Moved \u{201c}{}\u{201d} to the trash", &[&label]),
                    2,
                    "undo",
                );
            }
        }
        Err(_) => a.toast(t("Could not delete the memo."), 1, ""),
    }
}

/// What a toast calls a memo: its title (the file name is an id).
pub fn memo_label(a: &App, path: &str) -> String {
    let title = a
        .store
        .get(path)
        .map(glasslet_memo_core::Memo::title)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| t("Untitled").to_string());
    if title.chars().count() > 24 {
        title.chars().take(23).collect::<String>() + "…"
    } else {
        title
    }
}

/// Undo the last delete (Ctrl+Z, a toast's Undo): every memo it took.
pub fn undo_delete(app: &Shared) -> bool {
    let n = app.borrow_mut().undo_groups.pop().unwrap_or(1);
    let mut any = false;
    for _ in 0..n {
        let tr = app.borrow().undo.last().cloned();
        match tr {
            Some(tr) => any |= undo_trash(app, &tr),
            None => break,
        }
    }
    any
}

/// Bring one deleted memo back where it was; a window still showing Undo
/// for it simply stays.
pub fn undo_trash(app: &Shared, tr: &Trashed) -> bool {
    let res = app.borrow_mut().store.untrash(tr);
    let mut a = app.borrow_mut();
    a.undo.retain(|u| u.trash_path != tr.trash_path);
    a.toasts
        .iter_mut()
        .for_each(|t| t.toast.leaving |= t.toast.action == "undo");
    a.show_toasts();
    let Ok(path) = res else {
        a.toast(t("Could not restore the memo."), 1, "");
        return false;
    };
    a.prefs.rename(&tr.path, &path);
    remind::untrashed(&tr.path, &path);
    a.stale.list = true;
    a.stale.board = true;
    let win = a.wins.iter().position(|w| {
        w.deleted
            .as_ref()
            .is_some_and(|d| d.1.trash_path == tr.trash_path)
    });
    if let Some(i) = win {
        a.wins[i].deleted = None;
        a.wins[i].path = path;
        a.wins[i].ui.set_deleted(false);
        return true;
    }
    let floating = a
        .prefs
        .memos
        .get(&path)
        .is_some_and(|m| m.state == WinState::Float);
    drop(a);
    if floating {
        open_memo(app, &path, true);
    }
    true
}

pub fn close_win(app: &Shared, id: i32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let w = app.borrow_mut().wins.remove(i);
    let _ = w.ui.hide();
    w.ui.forget();
}

pub fn memo_menu(app: &Shared, id: i32, what: &str) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    if let Some(n) = what.strip_prefix("tint:") {
        let Some(name) = n
            .parse::<usize>()
            .ok()
            .and_then(|k| glasslet_memo_core::TINTS.get(k))
        else {
            return;
        };
        let mut a = app.borrow_mut();
        let _ = a.store.update_card(&path, |c| c.tint = (*name).to_string());
        let tint = a.tint_of(name);
        ui.set_tint(tint);
        live_relines(&ui);
        ui.set_tint_pick(n.parse().unwrap_or(0));
        a.stale.list = true;
        a.stale.board = true;
        return;
    }
    ui.set_menu_open(false);
    match what {
        "on-top" => {
            let mut a = app.borrow_mut();
            let e = a.prefs.memos.entry(path.clone()).or_default();
            e.on_top = !e.on_top;
            let on = e.on_top;
            a.save_prefs();
            ui.set_on_top(on);
            // On a board the pin keeps it above that board's memos only.
            let on_board = board_paths(&a).contains(&path);
            drop(a);
            // (On a board the pin lifts its frame: board.slint.)
            if let (false, Some(m)) = (on_board, ui.memo_window()) {
                apply_on_top(m.window(), on);
            }
        }
        "list" => show_list(app, false),
        "list-toggle" => toggle_list(app),
        "board-new" => {
            let r = app
                .borrow_mut()
                .store
                .new_board("", t("New board"), t("Board"));
            match r {
                Ok(f) => move_to_basket(app, id, &f),
                Err(_) => app.borrow_mut().toast(t("Could not make a board."), 1, ""),
            }
        }
        other if other.starts_with("board:") => move_to_basket(app, id, &other["board:".len()..]),
        other if other.starts_with("remind:") => remind_chose(app, i, &other["remind:".len()..]),
        "delete" => delete_memo(app, id),
        "lock" => lock_start(app, id, true),
        "unlock" => lock_start(app, id, false),
        "hide-locked" => hide_locked_asked(app),
        // The phone's share sheet: its title and md text (MEMO-SHARE-PLAN).
        "share" => {
            save_win(app, i);
            share_path(app, &path, false);
        }
        "share-file" => {
            save_win(app, i);
            share_path(app, &path, true);
        }
        _ => {}
    }
}

/// The phone's share sheet with a memo: its title and md text, or (`file`)
/// a .md file named after its title (MEMO-SHARE-PLAN).
pub fn share_path(app: &Shared, path: &str, file: bool) {
    let opened = app.borrow_mut().shown_text(path);
    let text = match opened {
        Some((t, false)) => t,
        Some((_, true)) => {
            if !app.borrow().list.window().is_visible() {
                show_list(app, false);
            }
            app.borrow_mut()
                .toast(t("Open the lock first: this memo is locked."), 1, "");
            return;
        }
        None => String::new(),
    };
    let name = glasslet_memo_core::names::title_of(&text);
    let name = if name.is_empty() {
        t("Untitled").to_string()
    } else {
        name
    };
    let shared = if file {
        let stem = glasslet_memo_core::names::stem_from_title(&name, t("Untitled"));
        crate::platform::share_file(&name, &format!("{stem}.md"), &text)
    } else {
        crate::platform::share(&name, &text)
    };
    if !shared {
        // Toasts show in the list.
        if !app.borrow().list.window().is_visible() {
            show_list(app, false);
        }
        app.borrow_mut()
            .toast(t("Could not share this memo."), 1, "");
    }
}

pub fn move_memo(app: &Shared, path: &str, folder: &str) {
    let open = app.borrow().win_of(path);
    if let Some(i) = open {
        save_win(app, i);
    }
    let r = app.borrow_mut().store.move_to(path, folder);
    match r {
        Ok(new) => {
            let mut a = app.borrow_mut();
            a.prefs.rename(path, &new);
            remind::moved(path, &new);
            let shown = a
                .prefs
                .memos
                .get(&new)
                .is_none_or(|m| m.state == WinState::Float);
            let locked = a.store.get(&new).is_some_and(|m| m.locked);
            if let Some(i) = a.win_of(path) {
                a.wins[i].path.clone_from(&new);
                a.wins[i].ui.set_locked(locked);
                // (A phone's memo stays in its pane.)
                if !platform::MOBILE {
                    let _ = a.wins[i].ui.hide();
                }
            }
            a.save_prefs();
            a.stale.list = true;
            a.stale.board = true;
            drop(a);
            // A shown memo shows in its new place (a board only while it is open).
            if shown && folder.is_empty() {
                open_memo(app, &new, true);
            } else {
                place_board_memos(app);
            }
        }
        Err(_) => app.borrow_mut().toast(t("Could not move the memo."), 1, ""),
    }
}

/// Delete from the list or board (whether or not its window is open).
pub fn delete_path(app: &Shared, path: &str) {
    let open = app.borrow().win_of(path).map(|i| app.borrow().wins[i].id);
    if let Some(id) = open {
        delete_memo(app, id);
        return;
    }
    let label = memo_label(&app.borrow(), path);
    let r = app.borrow_mut().store.trash(path);
    let mut a = app.borrow_mut();
    match r {
        Ok(tr) => {
            remind::trashed(path);
            a.prefs.memos.remove(path);
            a.save_prefs();
            a.undo.push(tr);
            a.undo_groups.push(1);
            a.toast(
                &tf("Moved \u{201c}{}\u{201d} to the trash", &[&label]),
                2,
                "undo",
            );
            a.stale.list = true;
            a.stale.board = true;
        }
        Err(_) => a.toast(t("Could not delete the memo."), 1, ""),
    }
}
