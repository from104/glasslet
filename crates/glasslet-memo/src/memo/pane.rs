//! A phone's memo: one frame in the list's window, over the list on a
//! narrow screen and beside it on a wide one (docs/ADAPTIVE-DESIGN.md §4).

use crate::app::{App, Shared};
use crate::board::place::{frame_card, frame_ready, push_frame};
use crate::lock::bio::bio_offer;
use crate::lock::sealed_heading;
use crate::memo::ops::{close_win, put_away};
use crate::memo::window::ready_to_type;
use crate::memo_ui::{Frame, Frames, Host};
use crate::pages::tips::show_tips;
use crate::remind::refresh_reminds;
use slint::{ComponentHandle, Model};

#[derive(Default)]
pub struct Pane {
    pub frames: Frames,
    /// The app opened it by itself to fill the wide screen: a fold puts it
    /// away again, unless it was used.
    pub auto: bool,
    /// The memo opened last.
    last: String,
}

/// The memo in the pane now: its window number and path.
pub fn shown(a: &App) -> Option<(i32, String)> {
    let id = a.pane.frames.model.row_data(0)?.id;
    Some((id, a.wins[a.win(id)?].path.clone()))
}

/// The pane's memo is saved and goes. False: it asks something first (the
/// file changed outside), and stays.
pub fn clear(app: &Shared) -> bool {
    let now = shown(&app.borrow());
    let Some((id, path)) = now else { return true };
    // Its name may have changed since it opened.
    app.borrow_mut().pane.last = path;
    let deleted = {
        let a = app.borrow();
        a.win(id).is_some_and(|i| a.wins[i].deleted.is_some())
    };
    if deleted {
        close_win(app, id);
        return true;
    }
    put_away(app, id)
}

/// Show a memo in the pane, in place of the one there.
pub fn open(app: &Shared, path: &str, focus: bool, auto: bool) {
    let there = shown(&app.borrow()).is_some_and(|(_, p)| p == path);
    if !there && !clear(app) {
        return;
    }
    let open = app.borrow().win_of(path);
    let idx = match open {
        // Kept while its save still failed, or its lock asked something.
        Some(i) => {
            let (frames, id) = {
                let a = app.borrow();
                (a.pane.frames.clone(), a.wins[i].id)
            };
            frames.show(id);
            i
        }
        None => match make(app, path) {
            Some(i) => i,
            None => return,
        },
    };
    // The show can call back into the app: no borrow is held over it.
    let list = app.borrow().list.clone_strong();
    if !there {
        list.set_list_folded(false);
    }
    let _ = list.show();
    let (ui, id) = {
        let mut a = app.borrow_mut();
        a.pane.auto = auto;
        a.pane.last = path.to_string();
        a.list.set_popup_open(false);
        a.list.set_menu_open(false);
        a.list.set_glass_open(false);
        a.list.set_open_path(path.into());
        (a.wins[idx].ui.clone_strong(), a.wins[idx].id)
    };
    if focus {
        // A locked memo opens by the phone's own lock at once.
        bio_offer(app, id);
        ready_to_type(&ui);
    }
    refresh_reminds(app, idx);
}

fn make(app: &Shared, path: &str) -> Option<usize> {
    let ui = {
        let mut a = app.borrow_mut();
        a.next_id += 1;
        let id = a.next_id;
        let mut row = frame_card(&mut a, path, id)?;
        row.lock_bio = a.bio.on;
        if row.lock_stage != 0 {
            row.lock_heading = sealed_heading(&a, path);
        }
        let frame = Frame {
            host: Host::List(a.list.clone_strong()),
            frames: a.pane.frames.clone(),
            id,
        };
        push_frame(&mut a, path, row, frame)
    };
    frame_ready(app, &ui, path)
}

/// The screen went wide or narrow (a fold, a turn, a split screen). Wide
/// with no memo open: the one opened last, else the newest; never a locked
/// one unasked.
pub fn panes_changed(app: &Shared) {
    let (two, open, auto) = {
        let a = app.borrow();
        (a.list.get_two(), shown(&a).is_some(), a.pane.auto)
    };
    if two && !open {
        let path = {
            let a = app.borrow();
            std::iter::once(&a.pane.last)
                .chain(&a.list_paths)
                .find(|p| a.store.get(p).is_some_and(|m| !m.locked))
                .cloned()
        };
        if let Some(p) = path {
            self::open(app, &p, false, true);
        }
    } else if !two && open && auto && clear(app) {
        let list = app.borrow().list.clone_strong();
        list.invoke_focus_keys();
    }
    // The tips name buttons, which are elsewhere now.
    let tips = app.borrow().tips.open;
    if tips {
        show_tips(app);
    }
}

/// ← or Back in the memo beside the list: the keys go to the list, which
/// comes back when it was folded away. False: it is not beside one.
pub fn to_list(app: &Shared) -> bool {
    let list = app.borrow().list.clone_strong();
    if !list.get_two() {
        return false;
    }
    list.set_list_folded(false);
    list.invoke_focus_keys();
    true
}
