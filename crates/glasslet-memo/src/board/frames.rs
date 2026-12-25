//! Moving and sizing a memo's frame on its board.

use crate::BoardWindow;
use crate::app::{App, Shared};
use crate::board::basket::move_to_basket;
use crate::board::dragging::show_drop;
use crate::board::place::FRAME_MIN;
use crate::memo_ui;
use crate::memo_ui::MemoUi;
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, Model};
use std::rc::Rc;
use std::time::Duration;

/// The other frames of a board and its area (logical, board coordinates):
/// what a frame being moved or resized pulls to.
fn frame_pulls(f: &memo_ui::Frame, board: &BoardWindow) -> glasslet_shell::snap::Targets {
    let (aw, ah) = (board.get_area_w(), board.get_area_h());
    let r = |x: f32, y: f32, w: f32, h: f32| {
        (
            to_int::<i32>(x.round()),
            to_int::<i32>(y.round()),
            to_int::<u32>(w.round().max(1.0)),
            to_int::<u32>(h.round().max(1.0)),
        )
    };
    let others = f
        .frames
        .model
        .iter()
        .filter(|c| c.id != f.id)
        .map(|c| r(c.x, c.y, c.w, c.h))
        .collect();
    glasslet_shell::snap::Targets {
        areas: vec![r(0.0, 0.0, aw, ah)],
        others,
    }
}

/// A frame dragged by its band: it moves inside its board, pulled to the
/// board's edges and its other memos. Pushed up out of the area over the
/// board's anchor, it lights the anchor: let go there, it goes out.
pub fn frame_move_by(app: &Shared, id: i32, dx: f32, dy: f32) {
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    let Some(at) = a.win(id) else { return };
    let MemoUi::Frame(f) = &a.wins[at].ui else {
        return;
    };
    let Some(board) = f.host.board() else { return };
    let card = f.card();
    let (aw, ah) = (board.get_area_w(), board.get_area_h());
    let want = (card.x + dx, card.y + dy);
    let pull = glasslet_shell::snap::Pull::at_scale(1.0);
    let (sx, sy) = glasslet_shell::snap::snap_move(
        (
            to_int::<i32>(want.0.round()),
            to_int::<i32>(want.1.round()),
            to_int::<u32>(card.w.round()),
            to_int::<u32>(card.h.round()),
        ),
        &frame_pulls(f, board),
        pull,
    );
    let x = to_f32(sx).clamp(0.0, (aw - card.w).max(0.0));
    let y = to_f32(sy).clamp(0.0, (ah - card.h).max(0.0));
    f.update(|r| {
        r.x = x;
        r.y = y;
    });
    // Out: its band pushed against the board's header, under the anchor.
    let mid = board.get_area_x() + x + card.w / 2.0;
    let (ax, aw2) = (board.get_anchor_x(), board.get_anchor_w());
    let hot = want.1 < -4.0 && mid > ax - 28.0 && mid < ax + aw2 + 28.0;
    let bid = a
        .boards
        .iter()
        .find(|b| b.frames.row_of(id).is_some())
        .map(|b| b.id);
    if let Some(bid) = bid {
        a.board_drop = Some((id, 2, bid, hot));
        show_drop(&a, Some((bid, 2, hot)));
    }
}

/// A frame's drag ended: over the anchor it goes out to the desktop; else
/// its place is kept on its card.
pub fn frame_move_end(app: &Shared, id: i32) {
    let drop = {
        let mut a = app.borrow_mut();
        show_drop(&a, None);
        a.board_drop.take()
    };
    if let Some((did, 2, _, true)) = drop
        && did == id
    {
        move_to_basket(app, id, "");
        return;
    }
    save_frame_place(app, id);
}

/// A frame's edge dragged: it grows or shrinks inside its board, its other
/// edges kept, its moving edge pulled as a move is.
pub fn frame_resize_by(app: &Shared, id: i32, ex: i32, ey: i32, dx: f32, dy: f32, first: bool) {
    let Ok(a) = app.try_borrow() else { return };
    let Some(at) = a.win(id) else { return };
    let MemoUi::Frame(f) = &a.wins[at].ui else {
        return;
    };
    let Some(board) = f.host.board() else { return };
    let card = f.card();
    let r = |x: f32, y: f32, w: f32, h: f32| {
        (
            to_int::<i32>(x.round()),
            to_int::<i32>(y.round()),
            to_int::<u32>(w.round().max(1.0)),
            to_int::<u32>(h.round().max(1.0)),
        )
    };
    let now = r(card.x, card.y, card.w, card.h);
    let Some(bi) = a.boards.iter().position(|b| b.frames.row_of(id).is_some()) else {
        return;
    };
    let start = {
        let s = &a.boards[bi].frame_start;
        if first || s.get().is_none_or(|(sid, _)| sid != id) {
            s.set(Some((id, now)));
        }
        s.get().map_or(now, |(_, r)| r)
    };
    let area = r(0.0, 0.0, board.get_area_w(), board.get_area_h());
    let size = (
        (to_int::<u32>(FRAME_MIN.0), to_int::<u32>(FRAME_MIN.1)),
        (area.2, area.3),
    );
    let to = glasslet_shell::snap::resize_rect(
        now,
        start,
        (ex, ey),
        (to_int::<i32>(dx.round()), to_int::<i32>(dy.round())),
        Some(area),
        size,
    );
    let to = glasslet_shell::snap::snap_resize(
        to,
        (ex, ey),
        &frame_pulls(f, board),
        glasslet_shell::snap::Pull::at_scale(1.0),
        size,
    );
    if to != now {
        f.update(|c| {
            c.x = to_f32(to.0);
            c.y = to_f32(to.1);
            c.w = to_f32(to.2);
            c.h = to_f32(to.3);
        });
    }
    drop(a);
    save_frame_place_later(app, id);
}

/// A frame's place and size onto its card (board.json).
fn save_frame_place(app: &Shared, id: i32) {
    let (path, card) = {
        let a = app.borrow();
        let Some(i) = a.win(id) else { return };
        let MemoUi::Frame(f) = &a.wins[i].ui else {
            return;
        };
        if f.host.board().is_none() {
            return;
        }
        (a.wins[i].path.clone(), f.card())
    };
    let (x, y, w, h) = (
        f64::from(card.x).round(),
        f64::from(card.y).round(),
        f64::from(card.w).round(),
        f64::from(card.h).round(),
    );
    let same = app
        .borrow_mut()
        .store
        .card(&path)
        .is_some_and(|k| (k.x, k.y, k.w, k.h) == (x, y, w, h));
    if !same {
        let _ = app.borrow_mut().store.update_card(&path, |k| {
            k.x = x;
            k.y = y;
            k.w = w;
            k.h = h;
        });
    }
}

/// A frame's stacking onto its card, so the board opens again in the order
/// it was left and a new memo goes above them all.
pub fn save_frame_z(app: &Shared, id: i32) {
    let (path, z) = {
        let Ok(a) = app.try_borrow() else { return };
        let Some(i) = a.win(id) else { return };
        let MemoUi::Frame(f) = &a.wins[i].ui else {
            return;
        };
        (a.wins[i].path.clone(), to_int::<i64>(f.card().z.round()))
    };
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    if a.store.card(&path).is_some_and(|k| k.z != z) {
        let _ = a.store.update_card(&path, |k| k.z = z);
    }
}

/// As [`save_frame_place`], once the edge has rested a moment.
fn save_frame_place_later(app: &Shared, id: i32) {
    // Another frame's pending place is kept first.
    if app
        .borrow()
        .frame_save
        .as_ref()
        .is_some_and(|(k, _)| *k != id)
    {
        flush_frame_save(app);
    }
    let weak = Rc::downgrade(app);
    let t = slint::Timer::default();
    t.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(400),
        move || {
            if let Some(app) = weak.upgrade() {
                save_frame_place(&app, id);
            }
        },
    );
    app.borrow_mut().frame_save = Some((id, t));
}

/// A frame's place still waiting to be kept is kept now.
pub fn flush_frame_save(app: &Shared) {
    let pending = app.borrow_mut().frame_save.take();
    if let Some((id, _)) = pending {
        save_frame_place(app, id);
    }
}

/// The topmost frame of a board under a point of its window (logical).
pub fn frame_at(a: &App, board: i32, at: (f32, f32)) -> Option<(MemoUi, (f32, f32))> {
    let b = &a.boards[a.bw(board)?];
    let (ox, oy) = (b.ui.get_area_x(), b.ui.get_area_y());
    let c = b
        .frames
        .model
        .iter()
        .filter(|c| {
            at.0 >= ox + c.x && at.0 < ox + c.x + c.w && at.1 >= oy + c.y && at.1 < oy + c.y + c.h
        })
        .max_by(|p, q| {
            (p.z + if p.on_top { 100_000.0 } else { 0.0 })
                .total_cmp(&(q.z + if q.on_top { 100_000.0 } else { 0.0 }))
        })?;
    let ui = MemoUi::Frame(memo_ui::Frame {
        host: memo_ui::Host::Board(b.ui.clone_strong()),
        frames: b.frames.clone(),
        id: c.id,
    });
    Some((ui, (at.0 - ox - c.x, at.1 - oy - c.y)))
}
