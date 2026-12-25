//! The callbacks of memos drawn as frames in another window.

use crate::FrameCalls;
use crate::app::{App, Shared};
use crate::board::frames::{frame_move_by, frame_move_end, frame_resize_by, save_frame_z};
use crate::lock::on_memo_lock_answer;
use crate::memo::window::open_context_menu;
use crate::memo::wire::{
    on_memo_alpha_chosen, on_memo_command, on_memo_edit_here, on_memo_edited,
    on_memo_focus_changed, on_memo_gutter, on_memo_hide_memo, on_memo_line_edited,
    on_memo_line_key, on_memo_line_start, on_memo_menu_chose, on_memo_new_memo,
    on_memo_outside_choice, on_memo_render_now, on_memo_row_geom, on_memo_save_as,
    on_memo_source_offset, on_memo_toggle_task, on_memo_undo_delete, on_memo_view_chosen,
};
use crate::memo_ui;
use crate::memo_ui::MemoUi;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// The memo frames of a window (a board's, a phone's list) speak as memo
/// windows do, each call with its memo's id.
pub fn wire_frames(app: &Shared, ui: &FrameCalls<'_>, frames: &memo_ui::Frames) {
    let weak = Rc::downgrade(app);
    ui.on_outs({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
        }
    });
    ui.on_born({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
            f.born(id);
        }
    });
    ui.on_cmd_done({
        let f = frames.clone();
        move |id| {
            f.command_done(id);
        }
    });
    wire_frame_edits(ui, &weak);
    ui.on_focus_changed({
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
    ui.on_long_press({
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
    ui.on_move_by({
        let weak = weak.clone();
        move |id, dx, dy, _first| {
            if let Some(app) = weak.upgrade() {
                frame_move_by(&app, id, dx, dy);
            }
        }
    });
    ui.on_move_end({
        let weak = weak.clone();
        move |id| {
            if let Some(app) = weak.upgrade() {
                frame_move_end(&app, id);
            }
        }
    });
    ui.on_edge_drag({
        let weak = weak.clone();
        move |id, ex, ey, dx, dy, first| {
            if let Some(app) = weak.upgrade() {
                frame_resize_by(&app, id, ex, ey, dx, dy, first);
            }
        }
    });
    ui.on_open_link(|_, url| {
        let u = url.to_lowercase();
        if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") {
            crate::platform::open_url(&url);
        }
    });
}

/// A frame's memo callbacks that a memo window has too (`memo::wire`).
fn wire_frame_edits(ui: &FrameCalls<'_>, weak: &Weak<RefCell<App>>) {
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
    fwd!(on_alpha_chosen, |alpha| on_memo_alpha_chosen(alpha));
    fwd!(on_save_as, |name| on_memo_save_as(&name));
    fwd!(on_line_start, |line, cursor| on_memo_line_start(
        line, cursor
    ));
    fwd!(on_edit_here, |line, off| on_memo_edit_here(line, off));
    fwd!(on_source_offset, |line, off| on_memo_source_offset(
        line, off
    ));
    fwd!(on_row_geom, |k, y, h| on_memo_row_geom(k, y, h));
    fwd!(on_gutter, |kind, y| on_memo_gutter(&kind, y));
    fwd!(on_line_edited, |text| on_memo_line_edited(&text));
    fwd!(on_line_key, |key, anchor, cursor| on_memo_line_key(
        &key, anchor, cursor
    ));
    fwd!(on_undo_delete, || on_memo_undo_delete());
    fwd!(on_edited, |_text| on_memo_edited());
    fwd!(on_new_memo, || on_memo_new_memo());
    fwd!(on_hide_memo, || on_memo_hide_memo());
    fwd!(on_menu_chose, |what| on_memo_menu_chose(&what));
    fwd!(on_toggle_task, |line| on_memo_toggle_task(line));
    fwd!(on_command, |cmd, anchor, cursor| on_memo_command(
        &cmd, anchor, cursor
    ));
    fwd!(on_render_now, || on_memo_render_now());
    fwd!(on_view_chosen, |rendered| on_memo_view_chosen(rendered));
    fwd!(on_outside_choice, |theirs| on_memo_outside_choice(theirs));
    fwd!(on_lock_answer, |what, p1, p2| on_memo_lock_answer(
        &what, &p1, &p2
    ));
}
