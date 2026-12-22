//! Deleting a board and undoing it.

use crate::app::Shared;
use crate::board::{hide_board, leave_board};
use crate::list::{refresh_list, show_list};
use crate::memo::ops::close_win;
use crate::memo::save::save_win_as;
use crate::{BoardWindow, ListWindow};
use crate::{platform, remind};
use glasslet_memo_core::i18n::{t, tf};
use glasslet_memo_core::{MemoPrefs, Prefs};
use slint::ComponentHandle;
use std::rc::Rc;
use std::time::Duration;

/// Ask before deleting a board (기현님: a big delete asks twice). A board
/// with memos asks again, saying how many; an empty one asks once. The
/// question shows in the window that asked (`from`: a board window's id,
/// -1 the list). One question at a time: a new one closes the last.
pub fn ask_delete_board(app: &Shared, folder: &str, from: i32) {
    if folder.is_empty() {
        return;
    }
    close_board_question(app);
    let (memos, subs) = app.borrow().store.board_size(folder);
    let name = folder.replace('/', " › ");
    app.borrow_mut().board_ask = Some((folder.to_string(), from));
    let title = tf("Delete the board \u{201c}{}\u{201d}?", &[&name]);
    let text = if memos == 0 && subs == 0 {
        t("The board is empty.").to_string()
    } else if subs == 0 {
        tf(
            "It holds {} memos. They go to the trash with it.",
            &[&memos.to_string()],
        )
    } else {
        tf(
            "It holds {} memos and {} boards. They go to the trash with it.",
            &[&memos.to_string(), &subs.to_string()],
        )
    };
    let id = if memos == 0 {
        "board-delete"
    } else {
        "board-delete-1"
    };
    board_question(app, id, &title, &text);
}

/// Where the board-delete question shows: the board window that asked, the
/// list (-1); None when that board window has closed.
enum AskWin {
    Board(BoardWindow),
    List(ListWindow),
}

fn ask_win(app: &Shared) -> Option<AskWin> {
    let a = app.borrow();
    let (_, from) = a.board_ask.clone()?;
    if from < 0 {
        return Some(AskWin::List(a.list.clone_strong()));
    }
    a.bw(from)
        .map(|i| AskWin::Board(a.boards[i].ui.clone_strong()))
}

/// Show a board-delete question in the window that asked (no borrow held:
/// the dialog takes the keys at once, and that may call back).
fn board_question(app: &Shared, id: &str, title: &str, text: &str) {
    match ask_win(app) {
        Some(AskWin::Board(b)) => {
            b.set_confirm_title(title.into());
            b.set_confirm_text(text.into());
            b.set_confirm_yes(false);
            b.set_confirm_id(id.into());
        }
        Some(AskWin::List(l)) => {
            l.set_confirm_title(title.into());
            l.set_confirm_text(text.into());
            l.set_confirm_yes(false);
            l.set_confirm_id(id.into());
        }
        // The board window that asked has closed: no question.
        None => app.borrow_mut().board_ask = None,
    }
}

/// Take down an open board-delete question (a new one replaces it).
fn close_board_question(app: &Shared) {
    match ask_win(app) {
        Some(AskWin::Board(b)) if b.get_confirm_id().starts_with("board-delete") => {
            b.set_confirm_id("".into());
        }
        Some(AskWin::List(l)) if l.get_confirm_id().starts_with("board-delete") => {
            l.set_confirm_id("".into());
        }
        _ => {}
    }
    app.borrow_mut().board_ask = None;
}

/// An answer to a board-delete question from window `from`: the first yes
/// asks again (after the first dialog has gone, so the second is seen as
/// new); a yes to the last deletes. Only the window that asked counts.
pub fn board_confirm(app: &Shared, from: i32, id: &str, yes: bool) {
    let ask = app.borrow().board_ask.clone();
    let Some((folder, asked)) = ask else { return };
    if asked != from || !matches!(id, "board-delete-1" | "board-delete") {
        return;
    }
    if !yes {
        app.borrow_mut().board_ask = None;
        return;
    }
    if id == "board-delete-1" {
        let weak = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(300), move || {
            let Some(app) = weak.upgrade() else { return };
            if app
                .borrow()
                .board_ask
                .as_ref()
                .is_none_or(|(f, w)| *f != folder || *w != from)
            {
                return;
            }
            // Gone or emptied meanwhile (another program, a sync): ask anew.
            let (memos, _) = app.borrow().store.board_size(&folder);
            if memos == 0 {
                if app.borrow().store.boards.contains(&folder) {
                    ask_delete_board(&app, &folder, from);
                } else {
                    app.borrow_mut().board_ask = None;
                }
                return;
            }
            let name = folder.replace('/', " › ");
            let title = tf("Really delete {} memos?", &[&memos.to_string()]);
            let text = tf(
                "The board \u{201c}{}\u{201d} and its {} memos go to the trash. Undo brings them back.",
                &[&name, &memos.to_string()],
            );
            board_question(&app, "board-delete", &title, &text);
        });
        return;
    }
    app.borrow_mut().board_ask = None;
    delete_board(app, &folder);
}

/// What a board delete takes from the settings, for its Undo: each memo's
/// (shown or hidden, places), the board windows', the list's folds.
pub struct BoardPrefsSaved {
    pub memos: Vec<(String, MemoPrefs)>,
    pub boards: Vec<(String, glasslet_memo_core::BoardPrefs)>,
    pub folded: Vec<String>,
}

impl BoardPrefsSaved {
    /// The settings of the boards that are `inside` and of their memos.
    fn of(prefs: &Prefs, inside: impl Fn(&str) -> bool) -> Self {
        BoardPrefsSaved {
            memos: prefs
                .memos
                .iter()
                .filter(|(p, _)| inside(glasslet_memo_core::store::parent_of(p)))
                .map(|(p, m)| (p.clone(), m.clone()))
                .collect(),
            boards: prefs
                .boards
                .iter()
                .filter(|(b, _)| inside(b))
                .map(|(b, m)| (b.clone(), m.clone()))
                .collect(),
            folded: prefs
                .list_folded
                .iter()
                .filter(|b| inside(b))
                .cloned()
                .collect(),
        }
    }
}

/// Delete a board: what its open memos typed is saved, its windows close,
/// its memos and sub-boards go to the trash (`store.trash_board`), and a
/// toast offers Undo. The next Drive sync deletes it on other PCs too.
fn delete_board(app: &Shared, folder: &str) {
    let inside =
        |p: &str| p == folder || p.strip_prefix(folder).is_some_and(|r| r.starts_with('/'));
    let in_board = |p: &str| inside(glasslet_memo_core::store::parent_of(p));
    // Settings as they are now (before a window's closing changes them).
    let saved = BoardPrefsSaved::of(&app.borrow().prefs, inside);
    // What is typed goes into the files first; then the windows close.
    let open: Vec<i32> = {
        let a = app.borrow();
        a.wins
            .iter()
            .filter(|w| in_board(&w.path) && w.deleted.is_none())
            .map(|w| w.id)
            .collect()
    };
    for id in open {
        let i = app.borrow().win(id);
        if let Some(i) = i {
            let held = app.borrow().wins[i].held;
            save_win_as(app, i, held, false);
        }
        close_win(app, id);
    }
    // The list stays up, so the Undo toast is seen (a desktop).
    let boards: Vec<i32> = app
        .borrow()
        .boards
        .iter()
        .filter(|b| inside(&b.folder))
        .map(|b| b.id)
        .collect();
    if !boards.is_empty() && !platform::MOBILE {
        show_list(app, false);
    }
    for id in boards {
        hide_board(app, id);
    }
    let r = app.borrow_mut().store.trash_board(folder);
    let in_sub = app.borrow().list_board.as_deref().is_some_and(&inside);
    {
        let mut a = app.borrow_mut();
        a.stale.list = true;
        a.stale.board = true;
        a.selected.retain(|p| !in_board(p));
        a.sel_anchor = None;
    }
    let Ok(tb) = r else {
        // Nothing moved (trash_board puts back what it had moved).
        app.borrow_mut()
            .toast(t("Could not delete the board."), 1, "");
        refresh_list(app);
        return;
    };
    for m in &tb.memos {
        remind::trashed(&m.path);
    }
    {
        let mut a = app.borrow_mut();
        a.prefs.memos.retain(|p, _| !in_board(p));
        a.prefs.boards.retain(|b, _| !inside(b));
        a.prefs.list_folded.retain(|b| !inside(b));
        a.save_prefs();
        let name = folder.replace('/', " › ");
        let n = tb.memos.len();
        let text = if n == 0 {
            tf("Deleted the board \u{201c}{}\u{201d}", &[&name])
        } else {
            tf(
                "Moved the board \u{201c}{}\u{201d} and {} memos to the trash",
                &[&name, &n.to_string()],
            )
        };
        if tb.kept {
            a.toast(t("Files that are not memos stayed in its folder."), 1, "");
        }
        a.toast(&text, 2, "undo-board");
        a.board_undo.push((tb, saved));
    }
    if in_sub {
        leave_board(app);
    } else {
        refresh_list(app);
    }
}

/// A board delete's Undo: the board, its sub-boards, layouts, memos and
/// their settings back. Memos no longer in the trash (emptied meanwhile)
/// cannot come back: the toast says how many did.
pub fn undo_board(app: &Shared) {
    let tb = app.borrow_mut().board_undo.pop();
    let Some((tb, saved)) = tb else { return };
    let r = app.borrow_mut().store.untrash_board(&tb);
    let mut a = app.borrow_mut();
    let name = tb.folder.replace('/', " › ");
    match r {
        Ok(back) => {
            for (old, new) in &back {
                remind::untrashed(old, new);
                if let Some((_, m)) = saved.memos.iter().find(|(p, _)| p == old) {
                    a.prefs.memos.insert(new.clone(), m.clone());
                }
            }
            for (b, m) in &saved.boards {
                let mut m = m.clone();
                // Its window stays shut until opened again.
                m.open = false;
                a.prefs.boards.insert(b.clone(), m);
            }
            for b in &saved.folded {
                if !a.prefs.list_folded.contains(b) {
                    a.prefs.list_folded.push(b.clone());
                }
            }
            a.save_prefs();
            if back.len() == tb.memos.len() {
                a.toast(
                    &tf("Restored the board \u{201c}{}\u{201d}", &[&name]),
                    0,
                    "",
                );
            } else {
                let text = tf(
                    "Restored the board \u{201c}{}\u{201d} with {} of {} memos (the others left the trash)",
                    &[&name, &back.len().to_string(), &tb.memos.len().to_string()],
                );
                a.toast(&text, 1, "");
            }
        }
        Err(_) => a.toast(t("Could not restore the board."), 1, ""),
    }
    a.stale.list = true;
    a.stale.board = true;
    drop(a);
    refresh_list(app);
}
