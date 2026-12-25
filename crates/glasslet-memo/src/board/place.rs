//! Memo frames on a board: making and placing them.

use crate::FrameCard;
use crate::app::{App, Left, Shared, Win};
use crate::board::basket::set_baskets;
use crate::board::board_paths;
use crate::board::frames::flush_frame_save;
use crate::memo::edit::sync_src_lines;
use crate::memo::ops::close_win;
use crate::memo::save::save_and_name;
use crate::memo_ui::MemoUi;
use crate::platform::drag::{self, Mover};
use crate::{memo_ui, platform, view};
use glasslet_memo_core::i18n::t;
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, SharedString};
use std::rc::Rc;
use std::time::Instant;

/// A frame is on the open board of its memo's folder (a memo moved from one
/// open board to another is still drawn on the first until it goes).
fn frame_at_home(a: &App, w: &Win) -> bool {
    let MemoUi::Frame(f) = &w.ui else { return true };
    let folder = glasslet_memo_core::store::parent_of(&w.path);
    a.boards.iter().any(|b| {
        b.folder == folder
            && b.ui.window().is_visible()
            && Rc::ptr_eq(&b.frames.model, &f.frames.model)
    })
}

/// Draw each open board's memos as frames inside it, each at its place on
/// the board (its card: board-relative logical pixels). A memo's frame goes
/// when it leaves its board (or the board closes), and a desktop memo's
/// window goes when it comes onto an open board. Called when a board shows,
/// moves or changes size, and after a memo moves between places.
pub fn place_board_memos(app: &Shared) {
    // A phone has no board windows; its one frame is the memo it shows.
    if platform::MOBILE {
        return;
    }
    // (Its cards are where frames are put back.)
    flush_frame_save(app);
    let here = board_paths(&app.borrow());
    // Frames whose memo is no longer on an open board, and windows of memos
    // that are now on one: saved, then gone (a frame becomes a window in
    // open_memo, a window becomes a frame below).
    let gone: Vec<(usize, i32)> = {
        let a = app.borrow();
        a.wins
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                w.deleted.is_none()
                    && (w.ui.memo_window().is_none() != here.contains(&w.path)
                        || (w.ui.memo_window().is_none() && !w.ui.is_visible())
                        || !frame_at_home(&a, w))
            })
            .map(|(i, w)| (i, w.id))
            .collect()
    };
    for (i, id) in gone.into_iter().rev() {
        save_and_name(app, i);
        close_win(app, id);
    }
    for p in &here {
        let idx = app.borrow().win_of(p);
        let idx = match idx {
            Some(i) => i,
            None => match make_frame(app, p) {
                Some(i) => i,
                None => continue,
            },
        };
        place_frame(&mut app.borrow_mut(), idx);
    }
}

/// A frame at its card's place, kept inside its board's area.
fn place_frame(a: &mut App, idx: usize) {
    let path = a.wins[idx].path.clone();
    let Some(card) = a.store.card(&path) else {
        return;
    };
    let MemoUi::Frame(f) = &a.wins[idx].ui else {
        return;
    };
    let Some(board) = f.host.board() else { return };
    let (aw, ah) = (board.get_area_w(), board.get_area_h());
    let (mut fw, mut fh) = (
        to_f32(card.w).max(FRAME_MIN.0),
        to_f32(card.h).max(FRAME_MIN.1),
    );
    let (mut x, mut y) = (to_f32(card.x), to_f32(card.y));
    // (Before the board is laid out its area has no size yet.)
    if aw > 0.0 && ah > 0.0 {
        fw = fw.min(aw);
        fh = fh.min(ah);
        x = x.clamp(0.0, aw - fw);
        y = y.clamp(0.0, ah - fh);
    }
    let now = f.card();
    if (now.x, now.y, now.w, now.h) != (x, y, fw, fh) {
        f.update(|r| {
            r.x = x;
            r.y = y;
            r.w = fw;
            r.h = fh;
        });
    }
}

/// A frame's least size: the … menu opens inside it (as `MemoWindow`'s).
pub const FRAME_MIN: (f32, f32) = (260.0, 144.0);

/// A memo of an open board as a frame in that board's window.
fn make_frame(app: &Shared, path: &str) -> Option<usize> {
    let folder = glasslet_memo_core::store::parent_of(path).to_string();
    let ui = {
        let mut a = app.borrow_mut();
        let b = a
            .boards
            .iter()
            .find(|b| b.folder == folder && b.ui.window().is_visible())?;
        let (host, frames) = (memo_ui::Host::Board(b.ui.clone_strong()), b.frames.clone());
        a.next_id += 1;
        let id = a.next_id;
        let row = frame_card(&mut a, path, id)?;
        push_frame(&mut a, path, row, memo_ui::Frame { host, frames, id })
    };
    frame_ready(app, &ui, path)
}

/// What a memo's frame shows at first.
pub fn frame_card(a: &mut App, path: &str, id: i32) -> Option<FrameCard> {
    let memo = a.store.get(path)?.clone();
    let (text, sealed) = a.shown_text(path)?;
    let card = a.store.card(path);
    let tint_name = card
        .as_ref()
        .map_or(glasslet_memo_core::DEFAULT_TINT, |c| c.tint.as_str())
        .to_string();
    let tint = a.tint_of(&tint_name);
    let p = a.prefs.memos.get(path).cloned().unwrap_or_default();
    Some(FrameCard {
        id,
        w: FRAME_MIN.0,
        h: FRAME_MIN.1,
        z: card.as_ref().map_or(0.0, |c| to_f32(c.z)),
        tint_pick: glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == tint_name)
            .map_or(-1, to_int::<i32>),
        lines: view::md_lines(&text, tint.accent, 400),
        tint,
        on_top: p.on_top,
        read_only: memo.lossy || sealed,
        locked: memo.locked,
        lock_stage: i32::from(sealed),
        source: text.into(),
        memo_title: memo.title().into(),
        notice: if memo.lossy {
            t("Read only: this file is not plain UTF-8 text, and saving it here could damage it.")
                .into()
        } else {
            SharedString::new()
        },
        conflict: memo.conflict,
        view_mode: a.prefs.view.clone().into(),
        rendered: card.as_ref().is_some_and(|c| c.view == "render")
            || a.prefs.view == "render"
            || a.prefs.view == "live",
        glass_alpha: p.alpha.map_or(0.9, to_f32),
        edit_line: -1,
        in_board: !memo.board().is_empty(),
        ..Default::default()
    })
}

/// The frame drawn in its window, and its memo open from now on.
pub fn push_frame(a: &mut App, path: &str, row: FrameCard, frame: memo_ui::Frame) -> MemoUi {
    let id = frame.id;
    frame.frames.model.push(row);
    let ui = MemoUi::Frame(frame);
    a.wins.push(Win {
        id,
        path: path.into(),
        ui: ui.clone_strong(),
        mover: Mover::default(),
        dirty: false,
        edited_at: Instant::now(),
        held: false,
        failed: false,
        rows: Vec::new(),
        gutter_from: 0,
        left: Left::default(),
        deleted: None,
    });
    ui
}

/// The rest of a new frame: its margin's lines and where it can go.
pub fn frame_ready(app: &Shared, ui: &MemoUi, path: &str) -> Option<usize> {
    sync_src_lines(ui);
    let i = app.borrow().win_of(path)?;
    set_baskets(&app.borrow(), i);
    Some(i)
}

/// Where a frame is on screen now (x, y physical; w, h logical): it leaves
/// its board as a window there.
pub fn frame_on_screen(a: &App, id: i32) -> Option<(i32, i32, u32, u32)> {
    let i = a.win(id)?;
    let MemoUi::Frame(f) = &a.wins[i].ui else {
        return None;
    };
    let board = f.host.board()?;
    let card = f.card();
    let (bx, by, _, _) = drag::outer_rect(board.window())?;
    let k = crate::platform::native::scale_factor(board.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        bx + px(board.get_area_x() + card.x),
        by + px(board.get_area_y() + card.y),
        to_int::<u32>(card.w.round()),
        to_int::<u32>(card.h.round()),
    ))
}

/// Bring the memo a board was opened for to the front, so it has the
/// keys.
pub fn raise_board_memos(app: &Shared, focus: Option<&str>) {
    let Some(focus) = focus else { return };
    let ui = app
        .borrow()
        .win_of(focus)
        .map(|i| app.borrow().wins[i].ui.clone_strong());
    if let Some(ui) = ui {
        ui.bring_to_front();
    }
}
