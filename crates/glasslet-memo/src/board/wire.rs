//! A board window's callbacks.

use crate::app::{App, Shared};
use crate::board::delete::{ask_delete_board, board_confirm};
use crate::board::frames::{
    frame_at, frame_move_by, frame_move_end, frame_resize_by, save_frame_z,
};
use crate::board::menu::{close_menu, hidden_menu, hidden_of, menu_was, open_menu};
use crate::board::place::place_board_memos;
use crate::board::{hide_board, refresh_board, rename_board};
use crate::list::toggle_list;
use crate::list::wire::toast_action;
use crate::lock::board::{board_lock, on_board_lock_answer};
use crate::lock::{hide_locked_asked, on_memo_lock_answer};
use crate::look::{look_next, with_keys};
use crate::memo::create::new_memo;
use crate::memo::edit::keys_moved;
use crate::memo::edit::sync_key;
use crate::memo::window::{apply_on_top, open_context_menu, open_memo, toast_follows};
use crate::memo::wire::{
    on_memo_alpha_chosen, on_memo_command, on_memo_edit_here, on_memo_edited,
    on_memo_focus_changed, on_memo_gutter, on_memo_hide_memo, on_memo_line_edited,
    on_memo_line_key, on_memo_line_start, on_memo_menu_chose, on_memo_new_memo,
    on_memo_outside_choice, on_memo_render_now, on_memo_row_geom, on_memo_save_as,
    on_memo_source_offset, on_memo_toggle_task, on_memo_undo_delete, on_memo_view_chosen,
};
use crate::memo_ui;
use crate::memo_ui::MemoUi;
use crate::pages::show_page;
use crate::platform::drag;
use crate::{BoardWindow, MenuEntry};
use glasslet_memo_core::i18n::t;
use slint::{ComponentHandle, Model};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The board's memo frames speak as memo windows do, each call with its
/// memo's id.
fn wire_frames(app: &Shared, ui: &BoardWindow, frames: &memo_ui::Frames) {
    let weak = Rc::downgrade(app);
    ui.on_frame_outs({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
        }
    });
    ui.on_frame_born({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
            f.born(id);
        }
    });
    ui.on_frame_cmd_done({
        let f = frames.clone();
        move |id| {
            f.command_done(id);
        }
    });
    wire_frame_edits(ui, &weak);
    ui.on_frame_focus_changed({
        let weak = weak.clone();
        move |id, focused| {
            on_memo_focus_changed(&weak, id, focused);
            if focused && let Some(app) = weak.upgrade() {
                let ui = app
                    .try_borrow()
                    .ok()
                    .and_then(|a| a.win(id).map(|i| a.wins[i].ui.clone_strong()));
                if let Some(MemoUi::Frame(f)) = ui {
                    f.frames.raise(id);
                    save_frame_z(&app, id);
                }
            }
        }
    });
    ui.on_frame_long_press({
        let weak = weak.clone();
        move |id, x, y| {
            let Some(app) = weak.upgrade() else { return };
            let ui = app
                .try_borrow()
                .ok()
                .and_then(|a| a.win(id).map(|i| a.wins[i].ui.clone_strong()));
            if let Some(ui) = ui {
                open_context_menu(&ui, (f64::from(x), f64::from(y)));
            }
        }
    });
    ui.on_frame_move_by({
        let weak = weak.clone();
        move |id, dx, dy, _first| {
            if let Some(app) = weak.upgrade() {
                frame_move_by(&app, id, dx, dy);
            }
        }
    });
    ui.on_frame_move_end({
        let weak = weak.clone();
        move |id| {
            if let Some(app) = weak.upgrade() {
                frame_move_end(&app, id);
            }
        }
    });
    ui.on_frame_edge_drag({
        let weak = weak.clone();
        move |id, ex, ey, dx, dy, first| {
            if let Some(app) = weak.upgrade() {
                frame_resize_by(&app, id, ex, ey, dx, dy, first);
            }
        }
    });
    ui.on_frame_open_link(|_, url| {
        let u = url.to_lowercase();
        if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") {
            crate::platform::open_url(&url);
        }
    });
}

/// A frame's memo callbacks that a memo window has too (`memo::wire`).
fn wire_frame_edits(ui: &BoardWindow, weak: &Weak<RefCell<App>>) {
    macro_rules! fwd {
        ($on:ident, || $h:ident ()) => {
            ui.$on({
                let weak = weak.clone();
                move |id| $h(&weak, id)
            });
        };
        ($on:ident, |$($a:ident),+| $h:ident ($($e:expr),*)) => {
            ui.$on({
                let weak = weak.clone();
                move |id $(, $a)*| $h(&weak, id $(, $e)*)
            });
        };
    }
    fwd!(on_frame_alpha_chosen, |alpha| on_memo_alpha_chosen(alpha));
    fwd!(on_frame_save_as, |name| on_memo_save_as(&name));
    fwd!(on_frame_line_start, |line, cursor| on_memo_line_start(
        line, cursor
    ));
    fwd!(on_frame_edit_here, |line, off| on_memo_edit_here(line, off));
    fwd!(on_frame_source_offset, |line, off| on_memo_source_offset(
        line, off
    ));
    fwd!(on_frame_row_geom, |k, y, h| on_memo_row_geom(k, y, h));
    fwd!(on_frame_gutter, |kind, y| on_memo_gutter(&kind, y));
    fwd!(on_frame_line_edited, |text| on_memo_line_edited(&text));
    fwd!(on_frame_line_key, |key, anchor, cursor| on_memo_line_key(
        &key, anchor, cursor
    ));
    fwd!(on_frame_undo_delete, || on_memo_undo_delete());
    fwd!(on_frame_edited, |_text| on_memo_edited());
    fwd!(on_frame_new_memo, || on_memo_new_memo());
    fwd!(on_frame_hide_memo, || on_memo_hide_memo());
    fwd!(on_frame_menu_chose, |what| on_memo_menu_chose(&what));
    fwd!(on_frame_toggle_task, |line| on_memo_toggle_task(line));
    fwd!(on_frame_command, |cmd, anchor, cursor| on_memo_command(
        &cmd, anchor, cursor
    ));
    fwd!(on_frame_render_now, || on_memo_render_now());
    fwd!(on_frame_view_chosen, |rendered| on_memo_view_chosen(
        rendered
    ));
    fwd!(on_frame_outside_choice, |theirs| on_memo_outside_choice(
        theirs
    ));
    fwd!(on_frame_lock_answer, |what, p1, p2| on_memo_lock_answer(
        &what, &p1, &p2
    ));
}

/// The window's own events: focus, right presses on a frame, moves.
fn wire_events(app: &Shared, ui: &BoardWindow, id: i32) {
    use crate::platform::native::Event;
    let weak_ui = ui.as_weak();
    let weak_app = Rc::downgrade(app);
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        match *ev {
            Event::Focused(true) => {
                toast_follows(&weak_app, Some(id));
                keys_moved(&weak_app, true, move |a| frames_of(a, id));
            }
            // A press on the desktop or another window closes the
            // pop-ups, the frames' too.
            Event::Focused(false) => {
                keys_moved(&weak_app, false, move |a| frames_of(a, id));
                if let Some(ui) = weak_ui.upgrade() {
                    ui.invoke_close_popups();
                }
                if let Some(app) = weak_app.upgrade()
                    && let Ok(a) = app.try_borrow()
                    && let Some(bi) = a.bw(id)
                {
                    for c in a.boards[bi].frames.model.iter() {
                        if c.menu_open || c.ctx_open {
                            MemoUi::Frame(memo_ui::Frame {
                                board: a.boards[bi].ui.clone_strong(),
                                frames: a.boards[bi].frames.clone(),
                                id: c.id,
                            })
                            .close_popups();
                        }
                    }
                }
            }
            // A right press on a frame's body: its glass menu (caught
            // before the editor sees it, as a memo window's).
            Event::RightPress(x, y) => {
                let Some(app) = weak_app.upgrade() else {
                    return false;
                };
                let Ok(a) = app.try_borrow() else {
                    return false;
                };
                let Some((ui, at)) = frame_at(&a, id, (x, y)) else {
                    return false;
                };
                drop(a);
                return open_context_menu(&ui, (f64::from(at.0), f64::from(at.1)));
            }
            Event::RightRelease => {
                // Only when its press opened a frame's menu.
                let Some(app) = weak_app.upgrade() else {
                    return false;
                };
                let Ok(a) = app.try_borrow() else {
                    return false;
                };
                return a
                    .bw(id)
                    .is_some_and(|bi| a.boards[bi].frames.model.iter().any(|c| c.ctx_open));
            }
            // Its menu does not stay behind; resized, its memos stay
            // inside (after this event, outside any borrow of the app).
            Event::Moved | Event::Resized => {
                let resized = matches!(*ev, Event::Resized);
                let weak_app = weak_app.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(app) = weak_app.upgrade() {
                        if app.borrow().menu_for.is_some_and(|(b, _)| b == id) {
                            close_menu(&app);
                        }
                        if resized {
                            place_board_memos(&app);
                        }
                    }
                });
            }
            _ => {}
        }
        false
    });
}

/// This board's window and folder now (renames keep the id).
fn here(app: &Shared, id: i32) -> Option<(BoardWindow, String)> {
    let a = app.borrow();
    let i = a.bw(id)?;
    Some((a.boards[i].ui.clone_strong(), a.boards[i].folder.clone()))
}

pub fn wire_board(app: &Shared, ui: &BoardWindow, id: i32) {
    wire_events(app, ui, id);
    let frames = app
        .borrow()
        .bw(id)
        .map(|i| app.borrow().boards[i].frames.clone())
        .unwrap_or_default();
    wire_frames(app, ui, &frames);
    wire_answers(app, ui, id);
    wire_look(app, ui, id);
    wire_header(app, ui, id);
    wire_moves(app, ui, id);
}

/// The board's lock, its area's menu, renaming and the dialogs.
fn wire_answers(app: &Shared, ui: &BoardWindow, id: i32) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_board_lock_answer({
        let up = up.clone();
        move |what, p1, _| {
            if let Some(app) = up() {
                on_board_lock_answer(&app, id, &what, &p1);
            }
        }
    });
    ui.on_area_menu({
        let up = up.clone();
        move |x, y| {
            let Some(app) = up() else { return };
            let e = |id: &str, label: &str| MenuEntry {
                id: id.into(),
                label: t(label).into(),
                ..Default::default()
            };
            let sep = || MenuEntry {
                separator: true,
                ..Default::default()
            };
            let danger = MenuEntry {
                id: "delete-board".into(),
                label: t("Delete board").into(),
                danger: true,
                ..Default::default()
            };
            let locked =
                here(&app, id).is_some_and(|(_, f)| app.borrow_mut().store.board_locked(&f));
            let items = vec![
                e("new-here", "New memo"),
                sep(),
                e("rename-board", "Rename board"),
                e("colour", "Color and opacity"),
                if locked {
                    e("unlock-board", "Unlock board")
                } else {
                    e("lock-board", "Lock board")
                },
                sep(),
                danger,
            ];
            // The menu's left edge at the pointer.
            open_menu(
                &app,
                id,
                "area",
                with_keys(items),
                (x - 16.0, y + 6.0 - 8.0),
                false,
            );
        }
    });
    ui.on_rename({
        let up = up.clone();
        move |name| {
            if let Some(app) = up() {
                rename_board(&app, id, &name);
            }
        }
    });
    ui.on_confirm_chose({
        let up = up.clone();
        move |y| {
            let Some(app) = up() else { return };
            let Some((b, _)) = here(&app, id) else { return };
            // A click on the fading dialog or its shade after it was
            // answered says nothing.
            let cid = b.get_confirm_id().to_string();
            if cid.is_empty() {
                return;
            }
            b.set_confirm_id("".into());
            board_confirm(&app, id, &cid, y);
        }
    });
}

/// Its colour and opacity, the search and the toasts.
fn wire_look(app: &Shared, ui: &BoardWindow, id: i32) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    // The board's colour (board.json `bg`, so it travels with the folder).
    ui.on_colour_chosen({
        let up = up.clone();
        move |i| {
            let Some(app) = up() else { return };
            let Some((_, folder)) = here(&app, id) else {
                return;
            };
            let Some(bg) = usize::try_from(i)
                .ok()
                .and_then(|k| glasslet_memo_core::TINTS.get(k))
            else {
                return;
            };
            {
                let mut a = app.borrow_mut();
                a.store.board_mut(&folder).bg = (*bg).into();
                let _ = a.store.save_board(&folder);
            }
            refresh_board(&app, id);
        }
    });
    // The glass's opacity, this machine's (as a memo window's).
    ui.on_alpha_chosen({
        let up = up.clone();
        move |alpha| {
            let Some(app) = up() else { return };
            let Some((_, folder)) = here(&app, id) else {
                return;
            };
            let mut a = app.borrow_mut();
            a.prefs.boards.entry(folder).or_default().alpha = Some(f64::from(alpha));
            a.save_prefs();
        }
    });
    ui.on_search({
        let up = up.clone();
        move |_| {
            if let Some(app) = up() {
                // Looked up first: the shared borrow must end before the
                // mutable one (it crashed the app, 기현님).
                let i = app.borrow().bw(id);
                if let Some(i) = i {
                    app.borrow_mut().boards[i].hit = 0;
                }
                refresh_board(&app, id);
            }
        }
    });
    ui.on_toast_action({
        let up = up.clone();
        move |tid, action| {
            if let Some(app) = up() {
                toast_action(&app, tid, &action);
            }
        }
    });
    ui.on_next_hit({
        let up = up.clone();
        move |_| {
            let Some(app) = up() else { return };
            let next = {
                let mut a = app.borrow_mut();
                let Some(i) = a.bw(id) else { return };
                let b = &mut a.boards[i];
                if b.hits.is_empty() {
                    return;
                }
                b.hit = (b.hit + 1) % b.hits.len();
                b.hits[b.hit].clone()
            };
            refresh_board(&app, id);
            // The next match comes to the front.
            let w = app
                .borrow()
                .win_of(&next)
                .map(|i| app.borrow().wins[i].ui.clone_strong());
            if let Some(w) = w {
                w.bring_to_front();
            }
        }
    });
}

/// The title bar's buttons, the window's close and the menus' answers.
fn wire_header(app: &Shared, ui: &BoardWindow, id: i32) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_header({
        let up = up.clone();
        move |what, x, y| {
            let Some(app) = up() else { return };
            let Some((b, folder)) = here(&app, id) else {
                return;
            };
            // Any header button closes an open menu; its own button again
            // only closes it.
            let was_hidden = menu_was(&app, id, "hidden");
            close_menu(&app);
            match what.as_str() {
                "hidden" if was_hidden => {}
                "hidden" => hidden_menu(&app, id, &folder, x, y),
                "help" => show_page(&app, "help"),
                "settings" => show_page(&app, "settings"),
                "sync" => sync_key(&app),
                "hide-locked" => hide_locked_asked(&app),
                "look" => look_next(&app),
                "on-top" => {
                    let mut a = app.borrow_mut();
                    let e = a.prefs.boards.entry(folder).or_default();
                    e.on_top = !e.on_top;
                    let on = e.on_top;
                    a.save_prefs();
                    b.set_on_top(on);
                    apply_on_top(b.window(), on);
                }
                "new" => new_memo(&app, None, Some(&folder)),
                "list-toggle" => toggle_list(&app),
                "maximize" => {
                    let a = app.borrow();
                    if let Some(bw) = a.boards.iter().find(|x| x.id == id) {
                        let w = bw.ui.window();
                        bw.big.choose(crate::platform::native::Big::Max);
                        bw.big.set(w, !w.is_maximized());
                    }
                }
                "minimize" => {
                    b.window().set_minimized(true);
                }
                "close" => hide_board(&app, id),
                _ => {}
            }
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                hide_board(&app, id);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    ui.on_popup_chose({
        let up = up.clone();
        move |choice| {
            let Some(app) = up() else { return };
            let Some((b, folder)) = here(&app, id) else {
                return;
            };
            match choice.as_str() {
                "new-here" => b.invoke_header("new".into(), 0.0, 0.0),
                "show-hidden" => {
                    let paths = hidden_of(&app.borrow(), &folder);
                    for p in paths {
                        open_memo(&app, &p, false);
                    }
                    app.borrow_mut().stale.board = true;
                    refresh_board(&app, id);
                }
                c if c.starts_with("show:") => {
                    open_memo(&app, &c[5..], true);
                    refresh_board(&app, id);
                }
                "rename-board" => b.invoke_start_rename(),
                "colour" => b.set_glass_open(true),
                "delete-board" => ask_delete_board(&app, &folder, id),
                "lock-board" => board_lock(&app, &folder, true),
                "unlock-board" => board_lock(&app, &folder, false),
                _ => {}
            }
        }
    });
}

/// Moving and sizing the window, and its keys.
fn wire_moves(app: &Shared, ui: &BoardWindow, id: i32) {
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    ui.on_move_by({
        let up = up.clone();
        move |dx, dy, first| {
            if let Some(app) = up() {
                let a = app.borrow();
                if let Some(i) = a.bw(id) {
                    a.boards[i]
                        .mover
                        .move_by(a.boards[i].ui.window(), dx, dy, first);
                }
            }
        }
    });
    ui.on_resize_by({
        let up = up.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(app) = up() {
                let a = app.borrow();
                if let Some(i) = a.bw(id) {
                    a.boards[i].mover.resize_within(
                        a.boards[i].ui.window(),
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
        }
    });
}

/// The open memos drawn in the board window `id`.
fn frames_of(a: &App, id: i32) -> Vec<usize> {
    let Some(bi) = a.bw(id) else {
        return Vec::new();
    };
    let frames = &a.boards[bi].frames.model;
    frames.iter().filter_map(|c| a.win(c.id)).collect()
}
