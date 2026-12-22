//! Moving a frameless window by a drag on its glass, and asking where it
//! is: shared by every Suite window with a `MoveHandle`.

use crate::native;
use crate::snap;
use glasslet_num::to_int;
use std::cell::{Cell, RefCell};

/// One window's drag. On X11 / XWayland, Windows and macOS the app moves
/// the window itself, so the cursor stays its own (a closed hand); a window
/// manager that ignores a few requests in a row, and native Wayland (which
/// cannot place windows), get the compositor's move instead.
#[derive(Default)]
pub struct Mover {
    state: Cell<DragState>,
    /// Where the last move asked the window to go (the window manager may
    /// not be there yet): a drop target tests this, not the lagging place.
    target: Cell<Option<(i32, i32)>>,
    /// The window's rectangle when the resize drag began.
    start: Cell<Option<(i32, i32, u32, u32)>>,
    /// What its edges pull to during this drag (gathered at its start).
    pulls: RefCell<snap::Targets>,
}

/// Where the window was at the last request, how many requests in a row
/// left it there, and whether the window manager took over.
type DragState = (Option<(i32, i32)>, u8, bool);

impl Mover {
    /// The pointer left the press point by (dx, dy) logical pixels;
    /// `first` on the first move of a drag.
    pub fn move_by(&self, window: &slint::Window, dx: f32, dy: f32, first: bool) {
        self.move_within(window, dx, dy, first, None);
    }

    /// As [`Mover::move_by`], kept inside `bounds` (x, y, w, h, physical):
    /// a memo on its board never leaves it.
    pub fn move_within(
        &self,
        window: &slint::Window,
        dx: f32,
        dy: f32,
        first: bool,
        bounds: Option<(i32, i32, u32, u32)>,
    ) {
        if first {
            self.state.set((None, 0, false));
            self.target.set(None);
            self.gather(window, bounds);
        }
        let (last, stuck, handed) = self.state.get();
        if handed {
            return;
        }
        let scale = native::scale_factor(window);
        match native::outer_position(window) {
            // Kept in bounds: never handed to the window manager, which would
            // not keep it there. Eight unmoved reads, not three: a fast drag
            // reads the old place while the window manager is still busy,
            // and a handed-over drag ends without the app (no drop on a
            // board's anchor).
            Some(p) if stuck < 8 || bounds.is_some() => {
                let (x, y) = (
                    p.0 + to_int::<i32>((f64::from(dx) * scale).round()),
                    p.1 + to_int::<i32>((f64::from(dy) * scale).round()),
                );
                let size = native::outer_size(window);
                let (x, y) = snap::snap_move(
                    (x, y, size.0, size.1),
                    &self.pulls.borrow(),
                    snap::Pull::at_scale(scale),
                );
                let (x, y) = clamp_into((x, y, size.0, size.1), bounds);
                // Held at the bounds' edge: nothing to ask, and not a
                // window manager that ignores us. (Counted as one, the
                // drag went to the window manager, which let a memo out
                // of its board: 기현님.)
                if (x, y) == p {
                    self.state.set((None, 0, false));
                    return;
                }
                let stuck = if last == Some(p) { stuck + 1 } else { 0 };
                self.state.set((Some(p), stuck, false));
                self.target.set(Some((x, y)));
                native::set_outer_position(window, x, y);
            }
            _ => {
                self.state.set((last, stuck, true));
                native::start_system_move(window);
            }
        }
    }
}

impl Mover {
    /// The place this drag last asked for (physical), if any.
    pub fn target(&self) -> Option<(i32, i32)> {
        self.target.get()
    }
}

impl Mover {
    /// What this drag's edges pull to: inside `bounds` only that area (a
    /// memo on its board); else the screens' work areas and the Suite's
    /// other windows beside this one.
    fn gather(&self, window: &slint::Window, bounds: Option<(i32, i32, u32, u32)>) {
        let t = if let Some(b) = bounds {
            snap::Targets {
                areas: vec![b],
                others: Vec::new(),
            }
        } else {
            let t = snap::Targets {
                areas: native::work_areas(window),
                others: native::suite_windows(window),
            };
            match outer_rect(window) {
                Some(r) => t.without_nested(r),
                None => t,
            }
        };
        *self.pulls.borrow_mut() = t;
    }
}

/// Where a rectangle (x, y, w, h) goes to lie inside `bounds`; one larger
/// than the bounds keeps its top left inside.
#[must_use]
pub fn clamp_into(r: (i32, i32, u32, u32), bounds: Option<(i32, i32, u32, u32)>) -> (i32, i32) {
    let Some((bx, by, bw, bh)) = bounds else {
        return (r.0, r.1);
    };
    let fit = |p: i32, len: u32, b: i32, blen: u32| {
        p.min(b + to_int::<i32>(blen) - to_int::<i32>(len)).max(b)
    };
    (fit(r.0, r.2, bx, bw), fit(r.1, r.3, by, bh))
}

impl Mover {
    /// A window resized by the app from one of its edges (see [`Resize`]).
    /// The window manager's resize cannot be kept in bounds or pulled to
    /// other edges, so such a window has no resize border and its edges
    /// call this instead.
    pub fn resize_within(&self, window: &slint::Window, r: Resize) {
        let k = native::scale_factor(window);
        let Some(now) = outer_rect(window) else {
            return;
        };
        // The edges that do not move stay where the drag found them: the
        // window manager applies place and size apart, so a rectangle read
        // between the two would let them creep.
        if r.first || self.start.get().is_none() {
            self.start.set(Some(now));
            self.gather(window, r.bounds);
        }
        let start = self.start.get().unwrap_or(now);
        let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
        let min = (
            to_int::<u32>(px(r.min.0).max(1)),
            to_int::<u32>(px(r.min.1).max(1)),
        );
        // An unbounded Slint max is huge: `px` saturates, and it is never
        // under the least size.
        let max = (
            to_int::<u32>(px(r.max.0).max(to_int::<i32>(min.0))),
            to_int::<u32>(px(r.max.1).max(to_int::<i32>(min.1))),
        );
        let n = snap::resize_rect(
            now,
            start,
            r.edge,
            (px(r.dx), px(r.dy)),
            r.bounds,
            (min, max),
        );
        let n = snap::snap_resize(
            n,
            r.edge,
            &self.pulls.borrow(),
            snap::Pull::at_scale(k),
            (min, max),
        );
        if n == now {
            return;
        }
        if (n.0, n.1) != (now.0, now.1) {
            native::set_outer_position(window, n.0, n.1);
        }
        if (n.2, n.3) != (now.2, now.3) {
            native::set_outer_size(window, n.2, n.3);
        }
    }
}

/// One step of a resize drag by the app.
#[derive(Clone, Copy, Debug)]
pub struct Resize {
    /// Which edge: (-1 left / 0 / 1 right, -1 top / 0 / 1 bottom).
    pub edge: (i32, i32),
    /// The pointer's move in logical pixels from the edge (which moves
    /// with the window).
    pub dx: f32,
    pub dy: f32,
    /// The first move of a drag.
    pub first: bool,
    /// Kept inside this (x, y, w, h, physical): a memo on its board (기현님).
    pub bounds: Option<(i32, i32, u32, u32)>,
    /// The least size, logical.
    pub min: (f32, f32),
    /// The largest size, logical: past it the moving edge stops, so the
    /// opposite edge never moves.
    pub max: (f32, f32),
}

/// The app resizes the window itself from its edges (so they can pull to
/// other edges, [`Mover::resize_within`]) where it can place windows: X11,
/// XWayland, Windows. Native Wayland keeps the system's resize border.
pub fn app_resizes(window: &slint::Window) -> bool {
    native::outer_position(window).is_some()
}

/// The window's outer rectangle in physical pixels, where the platform
/// tells (not native Wayland).
pub fn outer_rect(window: &slint::Window) -> Option<(i32, i32, u32, u32)> {
    let (x, y) = native::outer_position(window)?;
    let (w, h) = native::outer_size(window);
    Some((x, y, w, h))
}

/// The work area of the monitor holding the point (physical pixels):
/// (x, y, width, height).
pub fn monitor_at(window: &slint::Window, x: i32, y: i32) -> Option<(i32, i32, u32, u32)> {
    let list = native::monitors(window).0;
    let m = list.iter().find(|m| m.holds(x, y)).or(list.first())?;
    Some((m.x, m.y, m.width, m.height))
}

/// Put the window at a physical position (where the platform lets apps
/// place windows). Before `show` it becomes the place the window is created
/// at, so it does not first appear elsewhere.
pub fn place(window: &slint::Window, x: i32, y: i32) {
    native::set_outer_position(window, x, y);
}

#[cfg(test)]
mod tests {
    use super::clamp_into;
    use crate::snap::resize_rect;

    /// No largest size.
    const BIG: (u32, u32) = (u32::MAX, u32::MAX);

    #[test]
    fn resize_stays_in_bounds() {
        let b = Some((100, 100, 500, 400));
        // Right and bottom past the edge: stop at it.
        assert_eq!(
            resize_rect(
                (300, 300, 200, 150),
                (300, 300, 200, 150),
                (1, 1),
                (150, 90),
                b,
                ((50, 50), BIG)
            ),
            (300, 300, 300, 200)
        );
        // Left and top past the edge: stop at it, the far edges stay.
        assert_eq!(
            resize_rect(
                (150, 130, 200, 150),
                (150, 130, 200, 150),
                (-1, -1),
                (-90, -60),
                b,
                ((50, 50), BIG)
            ),
            (100, 100, 250, 180)
        );
        // Inside: as asked.
        assert_eq!(
            resize_rect(
                (200, 200, 200, 150),
                (200, 200, 200, 150),
                (1, 0),
                (30, 40),
                b,
                ((50, 50), BIG)
            ),
            (200, 200, 230, 150)
        );
        // Never under the least size.
        assert_eq!(
            resize_rect(
                (200, 200, 200, 150),
                (200, 200, 200, 150),
                (-1, 1),
                (400, -400),
                b,
                ((60, 70), BIG)
            ),
            (340, 200, 60, 70)
        );
        // No bounds: free.
        assert_eq!(
            resize_rect(
                (0, 0, 100, 100),
                (0, 0, 100, 100),
                (1, 1),
                (900, 900),
                None,
                ((10, 10), BIG)
            ),
            (0, 0, 1000, 1000)
        );
    }

    #[test]
    fn resize_past_the_edge_only_shrinks() {
        let b = Some((100, 100, 500, 400));
        // Already past the edge (a shrunk board): growing outward does nothing,
        // shrinking still works.
        assert_eq!(
            resize_rect(
                (100, 100, 600, 100),
                (100, 100, 600, 100),
                (1, 0),
                (20, 0),
                b,
                ((50, 50), BIG)
            ),
            (100, 100, 600, 100)
        );
        assert_eq!(
            resize_rect(
                (100, 100, 600, 100),
                (100, 100, 600, 100),
                (1, 0),
                (-150, 0),
                b,
                ((50, 50), BIG)
            ),
            (100, 100, 450, 100)
        );
        // The window manager moved the top but has not sized it yet: the
        // bottom stays where the drag began.
        assert_eq!(
            resize_rect(
                (200, 250, 200, 200),
                (200, 200, 200, 200),
                (0, -1),
                (0, 30),
                b,
                ((50, 50), BIG)
            ),
            (200, 280, 200, 120)
        );
        assert_eq!(
            resize_rect(
                (200, 250, 200, 200),
                (200, 200, 200, 200),
                (0, -1),
                (0, 500),
                b,
                ((50, 70), BIG)
            ),
            (200, 330, 200, 70)
        );
    }

    #[test]
    fn resize_stops_at_the_largest_size() {
        // Past the largest size the moving edge stops; the other stays.
        assert_eq!(
            resize_rect(
                (100, 100, 300, 300),
                (100, 100, 300, 300),
                (0, -1),
                (0, -80),
                None,
                ((50, 50), (300, 340))
            ),
            (100, 60, 300, 340)
        );
        assert_eq!(
            resize_rect(
                (100, 100, 300, 300),
                (100, 100, 300, 300),
                (1, 0),
                (90, 0),
                None,
                ((50, 50), (320, 900))
            ),
            (100, 100, 320, 300)
        );
    }

    #[test]
    fn clamps_inside() {
        let b = Some((100, 50, 800, 600));
        assert_eq!(clamp_into((0, 0, 200, 100), b), (100, 50));
        assert_eq!(clamp_into((850, 600, 200, 100), b), (700, 550));
        assert_eq!(clamp_into((300, 300, 200, 100), b), (300, 300));
        // Larger than the board: its top left stays in.
        assert_eq!(clamp_into((0, 0, 900, 700), b), (100, 50));
        assert_eq!(clamp_into((5, 5, 10, 10), None), (5, 5));
    }
}
