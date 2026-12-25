//! Moving a memo to a board or back to the desktop.

use crate::MenuEntry;
use crate::app::{App, Shared};
use crate::board::place::{frame_on_screen, place_board_memos, raise_board_memos};
use crate::list::show_list;
use crate::memo::ops::close_win;
use crate::memo::save::{remember_geometry, save_and_name};
use crate::memo::window::{apply_on_top, open_memo};
use crate::{platform, remind};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::{t, tf};
use slint::{ComponentHandle, ModelRc, VecModel};

/// Where a memo can go (a board is a folder, a basket of its own): the
/// desktop (the data folder's top) unless it is there, and every board
/// but its own.
pub fn baskets(a: &App, path: &str) -> Vec<MenuEntry> {
    let here = glasslet_memo_core::store::parent_of(path);
    let mut out = Vec::new();
    if !here.is_empty() {
        out.push(MenuEntry {
            id: "board:".into(),
            label: t(if platform::MOBILE { "Memos" } else { "Desktop" }).into(),
            ..Default::default()
        });
    }
    for b in a
        .store
        .boards
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != here)
    {
        out.push(MenuEntry {
            id: format!("board:{b}").into(),
            label: b.replace('/', " › ").into(),
            ..Default::default()
        });
    }
    out
}

/// What a memo window offers for moving, kept in step with the folders.
pub fn set_baskets(a: &App, i: usize) {
    let w = &a.wins[i];
    w.ui.set_baskets(ModelRc::new(VecModel::from(baskets(a, &w.path))));
    w.ui.set_in_board(!glasslet_memo_core::store::parent_of(&w.path).is_empty());
}

/// Move a memo window's memo to another place (docs/MEMO-BOARD.md): the
/// file moves to that folder, at a free place there with its size kept. On
/// the open board it shows at once; to another board it goes with that board
/// (boards open from the memo list only); to the desktop, the window stays
/// where it is on screen.
pub fn move_to_basket(app: &Shared, id: i32, folder: &str) {
    move_to_basket_at(app, id, folder, None);
}

/// [`move_to_basket`], to a board at `at` (board-relative logical pixels)
/// instead of a free place: where it was dropped.
pub fn move_to_basket_at(app: &Shared, id: i32, folder: &str, at: Option<(f64, f64)>) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    // A frame leaving its board: where it stands on screen now (physical),
    // read before saving puts frames back at their cards.
    let from_board = frame_on_screen(&app.borrow(), id);
    let size = app.borrow().wins[i].ui.size();
    save_and_name(app, i);
    remember_geometry(app);
    let (path, ui) = {
        let a = app.borrow();
        (a.wins[i].path.clone(), a.wins[i].ui.clone_strong())
    };
    let spot = (!folder.is_empty())
        .then(|| at.unwrap_or_else(|| app.borrow_mut().store.board_mut(folder).free_spot(4)));
    let r = app.borrow_mut().store.move_to(&path, folder);
    let Ok(new) = r else {
        app.borrow_mut().toast(t("Could not move the memo."), 1, "");
        return;
    };
    if let Some((x, y)) = spot {
        let _ = app.borrow_mut().store.update_card(&new, |c| {
            c.x = x;
            c.y = y;
            c.w = f64::from(size.0).round();
            c.h = f64::from(size.1).round();
        });
    }
    {
        let mut a = app.borrow_mut();
        a.prefs.rename(&path, &new);
        remind::moved(&path, &new);
        a.prefs.memos.entry(new.clone()).or_default().state = WinState::Float;
        a.save_prefs();
        a.wins[i].path.clone_from(&new);
        // Into a locked board: locked now (the lock shuts its window too).
        let locked = a.store.get(&new).is_some_and(|m| m.locked);
        a.wins[i].ui.set_locked(locked);
        set_baskets(&a, i);
        a.stale.list = true;
        a.stale.board = true;
    }
    if folder.is_empty() {
        // Out of its board: a desktop memo where it stood, its pin over
        // every app again. A frame becomes a window there.
        if let Some((x, y, w, h)) = from_board {
            let mut a = app.borrow_mut();
            let e = a.prefs.memos.entry(new.clone()).or_default();
            e.pos = Some((x, y));
            e.size = Some((w, h));
            // An older monitor place would win over this one.
            e.monitor = None;
            a.save_prefs();
        }
        place_board_memos(app);
        open_memo(app, &new, true);
        remember_geometry(app);
    } else {
        // Into a board: it shows there when that board is open (boards
        // open from the memo list only, 기현님); else it goes with it.
        let open = app.borrow().shown_board(folder).is_some();
        if open {
            if let Some(m) = ui.memo_window() {
                apply_on_top(m.window(), false);
            }
            place_board_memos(app);
            raise_board_memos(app, Some(&new));
        } else {
            // Beside a phone's list it stays open.
            let stays = platform::MOBILE && app.borrow().list.get_two();
            if ui.memo_window().is_none() && !stays {
                close_win(app, id);
            }
            if !stays {
                let _ = ui.hide();
            }
            let label = folder.replace('/', " › ");
            app.borrow_mut().toast(&tf("Moved to {}", &[&label]), 0, "");
            // A phone: the memo leaves the screen, the list comes back.
            if platform::MOBILE && !stays {
                show_list(app, false);
            }
        }
    }
}
