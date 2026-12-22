//! Dropping a memo window on a board or pulling it out.

use crate::app::{App, Shared};
use crate::board::basket::move_to_basket_at;
use crate::board::board_area;
use crate::platform::drag;
use crate::{BoardWindow, MemoWindow};
use glasslet_num::to_int;
use slint::ComponentHandle;
use std::rc::Rc;
use std::time::Duration;

/// A board's drop anchor on screen (physical pixels).
fn anchor_rect(b: &BoardWindow) -> Option<(i32, i32, u32, u32)> {
    if !b.window().is_visible() {
        return None;
    }
    let (x, y, _, _) = drag::outer_rect(b.window())?;
    let k = crate::platform::native::scale_factor(b.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        x + px(b.get_anchor_x()),
        y + px(b.get_anchor_y()),
        to_int::<u32>(px(b.get_anchor_w()).max(1)),
        to_int::<u32>(px(b.get_anchor_h()).max(1)),
    ))
}

/// While a desktop memo window is dragged: near an open board, that
/// board's anchor shows, lit while the memo's grip (top middle) is over it
/// (기현님): dropped there, it goes in.
pub fn drop_hint(a: &mut App, i: usize) {
    let id = a.wins[i].id;
    let Some(mw) = a.wins[i].ui.memo_window() else {
        return;
    };
    if !glasslet_memo_core::store::parent_of(&a.wins[i].path).is_empty() {
        return;
    }
    // Where the drag asked it to be (the window manager may lag behind).
    let me = drag::outer_rect(mw.window()).map(|r| {
        a.wins[i]
            .mover
            .target()
            .map_or(r, |(x, y)| (x, y, r.2, r.3))
    });
    let mut found: Option<(i32, bool)> = None;
    for b in a.boards.iter().filter(|b| b.ui.window().is_visible()) {
        let k = crate::platform::native::scale_factor(b.ui.window());
        let (Some((mx, my, mw, mh)), Some((bx, by, bw, bh)), Some((ax, ay, aw, ah))) =
            (me, drag::outer_rect(b.ui.window()), anchor_rect(&b.ui))
        else {
            continue;
        };
        // Near the board: the memo overlaps it, or nearly.
        let pad = to_int::<i32>(60.0 * k);
        let near = mx < bx + to_int::<i32>(bw) + pad
            && mx + to_int::<i32>(mw) > bx - pad
            && my < by + to_int::<i32>(bh) + pad
            && my + to_int::<i32>(mh) > by - pad;
        if !near {
            continue;
        }
        let area_top = by + to_int::<i32>((f64::from(b.ui.get_area_y()) * k).round());
        let hot = over_anchor((mx, my, mw), (ax, ay, aw, ah), (by, area_top), k);
        // The lit one wins; else the first near.
        if found.is_none_or(|f| hot && !f.1) {
            found = Some((b.id, hot));
        }
    }
    a.board_drop = found.map(|(b, hot)| (id, 1, b, hot));
    show_drop(a, found.map(|(b, hot)| (b, 1, hot)));
}

/// The boards' anchors: the one (board id, mode 1 in / 2 out, lit) shows.
pub fn show_drop(a: &App, on: Option<(i32, i32, bool)>) {
    for b in &a.boards {
        let (mode, hot) = match on {
            Some((bid, mode, hot)) if bid == b.id => (mode, hot),
            _ => (0, false),
        };
        if b.ui.get_drop_mode() != mode {
            b.ui.set_drop_mode(mode);
        }
        if b.ui.get_drop_hot() != hot {
            b.ui.set_drop_hot(hot);
        }
    }
}

/// Whether a dragged memo (x, y, width; physical) is over a board's anchor
/// (x, y, w, h): its title band (the top 46 logical px) lies on the board's
/// header row, from the board's top to the top of its area, and its middle
/// is at the anchor. Only the title's height counts, not more below
/// (기현님).
fn over_anchor(
    memo: (i32, i32, u32),
    anchor: (i32, i32, u32, u32),
    header: (i32, i32),
    k: f64,
) -> bool {
    let (mx, my, mw) = memo;
    let (ax, _, aw, _) = anchor;
    let (top, area_top) = header;
    let band = to_int::<i32>(46.0 * k);
    let slack = to_int::<i32>(4.0 * k);
    let pad = to_int::<i32>(28.0 * k);
    let mid = mx + to_int::<i32>(mw) / 2;
    mid > ax - pad && mid < ax + to_int::<i32>(aw) + pad && my < area_top + slack && my + band > top
}

/// A desktop memo's drag ended: over an anchor it glides in.
pub fn drop_end(app: &Shared, id: i32) {
    let drop = {
        let mut a = app.borrow_mut();
        show_drop(&a, None);
        a.board_drop.take()
    };
    let Some((did, _, bid, hot)) = drop else {
        return;
    };
    if did != id || !hot {
        return;
    }
    let (ui, anchor, area, k, folder) = {
        let a = app.borrow();
        let Some(i) = a.win(id) else { return };
        let Some(bi) = a.bw(bid) else { return };
        let b = &a.boards[bi];
        let Some(m) = a.wins[i].ui.memo_window() else {
            return;
        };
        (
            m.clone_strong(),
            anchor_rect(&b.ui),
            board_area(&a, &b.folder),
            crate::platform::native::scale_factor(b.ui.window()),
            b.folder.clone(),
        )
    };
    let (Some(anchor), Some(area), Some(me)) = (anchor, area, drag::outer_rect(ui.window())) else {
        return;
    };
    let gap = to_int::<i32>(8.0 * k);
    // In: under the anchor, at the top of the board.
    let to = drag::clamp_into(
        (
            anchor.0 + to_int::<i32>(anchor.2) / 2 - to_int::<i32>(me.2) / 2,
            area.1 + gap,
            me.2,
            me.3,
        ),
        Some(area),
    );
    let at = (f64::from(to.0 - area.0) / k, f64::from(to.1 - area.1) / k);
    glide(app, &ui, to, move |app| {
        move_to_basket_at(app, id, &folder, Some(at));
    });
}

/// A glide's steps, one a frame.
const STEPS: u32 = 12;

/// Slide a memo window to `to` (physical) in a fifth of a second, eased,
/// then `done`; at once when animation is off.
fn glide(app: &Shared, ui: &MemoWindow, to: (i32, i32), done: impl FnOnce(&Shared) + 'static) {
    let from = drag::outer_rect(ui.window()).map_or(to, |r| (r.0, r.1));
    // A window gliding is a move: none with the desktop's reduced motion.
    if !app.borrow().prefs.motion || crate::platform::look::reduce_motion() || from == to {
        drag::place(ui.window(), to.0, to.1);
        done(app);
        return;
    }
    let step = std::cell::Cell::new(0u32);
    let done = std::cell::RefCell::new(Some(done));
    let weak_ui = ui.as_weak();
    let weak = Rc::downgrade(app);
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let n = step.get() + 1;
            if n > STEPS {
                return;
            }
            step.set(n);
            let part = f64::from(n) / f64::from(STEPS);
            let eased = 1.0 - (1.0 - part).powi(3);
            if let Some(ui) = weak_ui.upgrade() {
                let x = from.0 + to_int::<i32>((f64::from(to.0 - from.0) * eased).round());
                let y = from.1 + to_int::<i32>((f64::from(to.1 - from.1) * eased).round());
                drag::place(ui.window(), x, y);
            }
            // Out of this timer's own call before it is dropped.
            if n >= STEPS
                && let (Some(app), Some(f)) = (weak.upgrade(), done.borrow_mut().take())
            {
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(t) = app.borrow_mut().glide.take() {
                        t.stop();
                    }
                    f(&app);
                });
            }
        },
    );
    app.borrow_mut().glide = Some(timer);
}

// The drop zone (over_anchor).
#[cfg(test)]
mod drop_tests {
    use super::over_anchor;

    #[test]
    fn anchor_zone_is_the_title_row() {
        // Board at y 100; header row 100..148 (area top); anchor 400..700.
        let anchor = (400, 110, 300, 28);
        let header = (100, 148);
        // A board memo pushed against the area's top, under the anchor: hot.
        assert!(over_anchor((450, 148, 260), anchor, header, 1.0));
        // A title height lower (the old zone reached 72 px below): not.
        assert!(!over_anchor((450, 160, 260), anchor, header, 1.0));
        assert!(!over_anchor((450, 200, 260), anchor, header, 1.0));
        // A desktop memo whose title is on the header row: hot.
        assert!(over_anchor((450, 90, 260), anchor, header, 1.0));
        // Wholly above the board: not.
        assert!(!over_anchor((450, 40, 260), anchor, header, 1.0));
        // Beside the anchor: not.
        assert!(!over_anchor((150, 148, 260), anchor, header, 1.0));
        // Scaled: the same in logical pixels.
        assert!(over_anchor(
            (900, 296, 520),
            (800, 220, 600, 56),
            (200, 296),
            2.0
        ));
        assert!(!over_anchor(
            (900, 330, 520),
            (800, 220, 600, 56),
            (200, 296),
            2.0
        ));
    }
}
