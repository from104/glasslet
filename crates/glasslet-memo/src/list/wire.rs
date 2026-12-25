//! The list window's callbacks, keys and answers.

use crate::app::{App, DOUBLE_PRESS, Shared};
use crate::board::calls::wire_frames;
use crate::board::delete::{board_confirm, undo_board};
use crate::board::{enter_board, leave_board, open_board, rename_board_folder};
use crate::list::menu::{item_menu, list_menu, list_popup};
use crate::list::pick::{delete_many, list_pick, show_picks};
use crate::list::{hide_list, list_tint_into, refresh_list, show_list};
use crate::lock::hide_locked_asked;
use crate::lock::password::on_pw_answer;
use crate::look::look_next;
use crate::memo::create::new_memo;
use crate::memo::edit::sync_key;
use crate::memo::ops::{delete_path, undo_delete};
use crate::memo::pane;
use crate::memo::window::{open_memo, toast_follows, wire_os_modifiers};
use crate::pages::settings::setting;
use crate::pages::show_page;
use crate::pages::tips::tips_act;
use crate::pages::trash::{refresh_trash, trash_action};
use crate::platform::drag;
use crate::{FrameCalls, ListWindow, platform, sync};
use glasslet_num::{to_index, to_int};
use slint::ComponentHandle;
use std::rc::Rc;

fn confirm(app: &Shared, yes: bool) {
    let id = app.borrow().list.get_confirm_id().to_string();
    app.borrow().list.set_confirm_id("".into());
    // Answered already (a click on the fading dialog or its shade).
    if id.is_empty() {
        return;
    }
    if id.starts_with("board-delete") {
        return board_confirm(app, -1, &id, yes);
    }
    if !yes {
        return;
    }
    let arg = app.borrow().confirm_arg.clone();
    match id.as_str() {
        "sync-deletes" => return sync::start(app, true, true),
        "move-folder" => return sync::move_folder(app, &arg),
        _ => {}
    }
    let mut a = app.borrow_mut();
    // Gone for good: so is the memo's place on this screen (a memo now at
    // that path keeps its own).
    let forget = |a: &mut App, p: &str| {
        if a.store.purge(p).is_ok() && a.store.get(p).is_none() {
            a.prefs.memos.remove(p);
        }
    };
    match id.as_str() {
        "purge" => forget(&mut a, &arg),
        "empty" => {
            for it in a.store.trash_list() {
                forget(&mut a, &it.path);
            }
        }
        _ => {}
    }
    a.save_prefs();
    a.undo.clear();
    drop(a);
    refresh_trash(app);
}

pub fn list_key(app: &Shared, key: &str) -> bool {
    let (cur, paths) = {
        let a = app.borrow();
        (a.list.get_current(), a.list_paths.clone())
    };
    let step = |from: i32, by: i32| -> i32 {
        let mut i = from;
        for _ in 0..paths.len() {
            i += by;
            if i < 0 || i >= to_int::<i32>(paths.len()) {
                return from;
            }
            if !paths[to_index(i)].is_empty() {
                return i;
            }
        }
        from
    };
    match key {
        "hide-locked" => hide_locked_asked(app),
        "down" => app.borrow().list.set_current(step(cur, 1)),
        "up" => app.borrow().list.set_current(step(cur, -1)),
        "first" => app.borrow().list.set_current(step(-1, 1)),
        "last" => app
            .borrow()
            .list
            .set_current(step(to_int::<i32>(paths.len()), -1)),
        "page-down" | "page-up" => {
            let by = if key == "page-down" { 1 } else { -1 };
            let at = (0..8).fold(cur, |i, _| step(i, by));
            app.borrow().list.set_current(at);
        }
        "open" => {
            let many: Vec<String> = {
                let a = app.borrow();
                a.list_paths
                    .iter()
                    .filter(|p| a.selected.contains(*p))
                    .cloned()
                    .collect()
            };
            if many.len() > 1 {
                for p in many {
                    open_memo(app, &p, false);
                }
                return true;
            }
            let i = if cur < 0 { step(-1, 1) } else { cur };
            if let Some(p) = paths
                .get(to_int::<usize>(i.max(0)))
                .filter(|p| !p.is_empty())
            {
                open_memo(app, p, true);
            }
        }
        "delete" => {
            let many: Vec<String> = {
                let a = app.borrow();
                a.list_paths
                    .iter()
                    .filter(|p| a.selected.contains(*p))
                    .cloned()
                    .collect()
            };
            if many.len() > 1 {
                delete_many(app, &many);
                return true;
            }
            if let Some(p) = paths
                .get(to_int::<usize>(cur.max(0)))
                .filter(|p| !p.is_empty() && cur >= 0)
            {
                delete_path(app, p);
            }
        }
        "select-all" => {
            let mut a = app.borrow_mut();
            a.selected = paths.iter().filter(|p| !p.is_empty()).cloned().collect();
            show_picks(&a);
        }
        "unselect" => {
            let mut a = app.borrow_mut();
            if a.selected.is_empty() {
                return false;
            }
            a.selected.clear();
            show_picks(&a);
        }
        "new" => new_memo(app, None, None),
        "undo" => return undo_delete(app),
        "help" => show_page(app, "help"),
        "settings" => show_page(app, "settings"),
        "sync" => sync_key(app),
        "look" => look_next(app),
        _ => return false,
    }
    true
}

pub fn wire_list(app: &Shared) {
    let ui = app.borrow().list.clone_strong();
    wire_os_modifiers(
        &ui,
        {
            let weak = ui.as_weak();
            let app_weak = Rc::downgrade(app);
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_popup_open(false);
                    ui.set_menu_open(false);
                    ui.set_glass_open(false);
                }
                // A phone's memo too.
                if let Some(app) = app_weak.upgrade()
                    && let Ok(a) = app.try_borrow()
                    && let Some(i) = pane::shown(&a).and_then(|(id, _)| a.win(id))
                {
                    a.wins[i].ui.close_popups();
                }
            }
        },
        {
            let weak = Rc::downgrade(app);
            move || toast_follows(&weak, None)
        },
    );
    wire_look(app, &ui);
    wire_rows(app, &ui);
    wire_header(app, &ui);
    wire_answers(app, &ui);
    wire_moves(app, &ui);
    if platform::MOBILE {
        wire_pane(app, &ui);
    }
}

/// A phone's memo in this window.
fn wire_pane(app: &Shared, ui: &ListWindow) {
    let frames = app.borrow().pane.frames.clone();
    wire_frames(app, &ui.global::<FrameCalls>(), &frames);
    // After the change that told it, outside any borrow of the app.
    ui.on_panes_changed({
        let weak = Rc::downgrade(app);
        move || {
            let weak = weak.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(app) = weak.upgrade() {
                    pane::panes_changed(&app);
                }
            });
        }
    });
    ui.on_pane_back({
        let weak = Rc::downgrade(app);
        move || {
            if let Some(app) = weak.upgrade() {
                show_list(&app, false);
            }
        }
    });
}

/// The glass bar and the search.
fn wire_look(app: &Shared, ui: &ListWindow) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    // The list's own colour and opacity (settings.json `list`), as a memo's.
    ui.on_colour_chosen({
        let up = up.clone();
        move |i| {
            let Some(app) = up() else { return };
            let Some(name) = usize::try_from(i)
                .ok()
                .and_then(|k| glasslet_memo_core::TINTS.get(k))
            else {
                return;
            };
            let mut a = app.borrow_mut();
            a.prefs.list_tint = (*name).into();
            a.save_prefs();
            list_tint_into(&a);
        }
    });
    ui.on_alpha_chosen({
        let up = up.clone();
        move |alpha| {
            if let Some(app) = up() {
                let mut a = app.borrow_mut();
                a.prefs.list_alpha = Some(f64::from(alpha));
                a.save_prefs();
            }
        }
    });
    ui.on_search({
        let up = up.clone();
        move |_| {
            if let Some(app) = up() {
                app.borrow().list.set_current(-1);
                refresh_list(&app);
            }
        }
    });
}

/// Fold or unfold a place's memos; kept for the next start. A double press
/// on a board's name: the first press's fold is taken back and the board
/// opens.
fn fold(app: &Shared, f: &str) {
    let double = {
        let mut a = app.borrow_mut();
        let now = std::time::Instant::now();
        let double = !f.is_empty()
            && a.last_fold
                .as_ref()
                .is_some_and(|(k, at)| k == f && now.duration_since(*at) < DOUBLE_PRESS);
        a.last_fold = if double {
            None
        } else {
            Some((f.to_string(), now))
        };
        double
    };
    {
        let mut a = app.borrow_mut();
        match a.prefs.list_folded.iter().position(|x| x == f) {
            Some(i) => {
                a.prefs.list_folded.remove(i);
            }
            None => a.prefs.list_folded.push(f.to_string()),
        }
        a.save_prefs();
    }
    refresh_list(app);
    if double {
        open_board(app, f, None);
    }
}

/// The rows: open, fold, pick, their menu, and a phone's sub-list.
fn wire_rows(app: &Shared, ui: &ListWindow) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_open({
        let up = up.clone();
        move |p| {
            if let Some(app) = up() {
                if let Some(f) = p.strip_prefix("fold:") {
                    fold(&app, f);
                    return;
                }
                // Anything else between two presses: no double press.
                app.borrow_mut().last_fold = None;
                match p.strip_prefix("board:") {
                    Some(f) if platform::MOBILE => enter_board(&app, f),
                    Some(f) => open_board(&app, f, None),
                    None => open_memo(&app, &p, true),
                }
            }
        }
    });
    ui.on_pick({
        let up = up.clone();
        move |i, ctrl, shift| {
            if let Some(app) = up() {
                list_pick(&app, to_int::<usize>(i.max(0)), ctrl, shift);
            }
        }
    });
    // A phone's sub-list (a board's memos): back to the top, and its name.
    ui.on_leave_sub({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                leave_board(&app);
            }
        }
    });
    ui.on_rename_sub({
        let up = up.clone();
        move |name| {
            if let Some(app) = up() {
                let folder = app.borrow().list_board.clone();
                if let Some(f) = folder {
                    rename_board_folder(&app, &f, &name);
                }
            }
        }
    });
    ui.on_item_menu({
        let up = up.clone();
        move |p, x, y| {
            if let Some(app) = up() {
                item_menu(&app, &p, x, y);
            }
        }
    });
}

/// The title bar's buttons and the window's close.
fn wire_header(app: &Shared, ui: &ListWindow) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_header({
        let up = up.clone();
        move |what, x, y| {
            let Some(app) = up() else { return };
            let was_open = app.borrow().list.get_popup_open();
            app.borrow().list.set_popup_open(false);
            app.borrow().list.set_menu_open(false);
            match what.as_str() {
                "menu" if was_open => {}
                "menu" => list_menu(&app, x, y),
                "new" => {
                    let board = app.borrow().list_board.clone();
                    new_memo(&app, None, board.as_deref());
                }
                "board" => {
                    let f = app
                        .borrow()
                        .store
                        .boards
                        .iter()
                        .find(|b| !b.is_empty())
                        .cloned();
                    if let Some(f) = f {
                        open_board(&app, &f, None);
                    }
                }
                "minimize" => {
                    app.borrow().list.window().set_minimized(true);
                }
                "close" => hide_list(&app),
                "sync" => sync_key(&app),
                _ => {}
            }
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                hide_list(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

/// The menus, the pages, the toasts and the dialogs.
fn wire_answers(app: &Shared, ui: &ListWindow) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_popup_chose({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                list_popup(&app, &id);
            }
        }
    });
    ui.on_tips_act({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                tips_act(&app, &id);
            }
        }
    });
    ui.on_menu_pick({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                app.borrow_mut().popup_target = "menu".into();
                list_popup(&app, &id);
            }
        }
    });
    ui.on_setting({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                setting(&app, &id);
            }
        }
    });
    ui.on_trash_action({
        let up = up.clone();
        move |a, p| {
            if let Some(app) = up() {
                trash_action(&app, &a, &p);
            }
        }
    });
    ui.on_toast_action({
        let up = up.clone();
        move |id, action| {
            if let Some(app) = up() {
                toast_action(&app, id, &action);
            }
        }
    });
    ui.on_confirm_chose({
        let up = up.clone();
        move |y| {
            if let Some(app) = up() {
                confirm(&app, y);
            }
        }
    });
    ui.on_pw_answer({
        let up = up.clone();
        move |w, a, b, c| {
            if let Some(app) = up() {
                on_pw_answer(&app, &w, &a, &b, &c);
            }
        }
    });
}

/// Moving and sizing the window, and its keys.
fn wire_moves(app: &Shared, ui: &ListWindow) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_move_by({
        let up = up.clone();
        move |dx, dy, first| {
            if let Some(app) = up() {
                let a = app.borrow();
                a.list_mover.move_by(a.list.window(), dx, dy, first);
            }
        }
    });
    ui.on_resize_by({
        let up = up.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(app) = up() {
                let a = app.borrow();
                a.list_mover.resize_within(
                    a.list.window(),
                    drag::Resize {
                        edge: (ex, ey),
                        dx,
                        dy,
                        first,
                        bounds: None,
                        min: (mw, mh),
                        max: (xw, xh),
                    },
                );
            }
        }
    });
    ui.on_key({
        let up = up.clone();
        move |k| up().is_some_and(|app| list_key(&app, &k))
    });
}

/// A toast's button: its action (Undo), or × (no action): it goes.
pub fn toast_action(app: &Shared, id: i32, action: &str) {
    {
        let mut a = app.borrow_mut();
        a.toasts
            .iter_mut()
            .filter(|t| t.toast.id == id)
            .for_each(|t| t.toast.leaving = true);
        a.show_toasts();
    }
    if action == "undo" {
        undo_delete(app);
    }
    if action == "undo-board" {
        undo_board(app);
    }
    if action == "sync-signin" {
        sync::sign_in_again(app);
    }
}
