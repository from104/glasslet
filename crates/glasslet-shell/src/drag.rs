//! Moving a frameless window by a drag on its glass, and asking where it
//! is: shared by every Suite window with a MoveHandle.

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::dpi::PhysicalPosition;
use std::cell::Cell;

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
    pub fn move_within(&self, window: &slint::Window, dx: f32, dy: f32, first: bool, bounds: Option<(i32, i32, u32, u32)>) {
        if first {
            self.state.set((None, 0, false));
            self.target.set(None);
        }
        let (last, stuck, handed) = self.state.get();
        if handed {
            return;
        }
        window.with_winit_window(|w| {
            let k = w.scale_factor();
            match w.outer_position() {
                // Kept in bounds: never handed to the window manager, which would
                // not keep it there. Eight unmoved reads, not three: a fast drag
                // reads the old place while the window manager is still busy,
                // and a handed-over drag ends without the app (no drop on a
                // board's anchor).
                Ok(p) if stuck < 8 || bounds.is_some() => {
                    let (x, y) = (p.x + (f64::from(dx) * k).round() as i32, p.y + (f64::from(dy) * k).round() as i32);
                    let s = w.outer_size();
                    let (x, y) = clamp_into((x, y, s.width, s.height), bounds);
                    // Held at the bounds' edge: nothing to ask, and not a
                    // window manager that ignores us. (Counted as one, the
                    // drag went to the window manager, which let a memo out
                    // of its board: 기현님.)
                    if (x, y) == (p.x, p.y) {
                        self.state.set((None, 0, false));
                        return;
                    }
                    let stuck = if last == Some((p.x, p.y)) { stuck + 1 } else { 0 };
                    self.state.set((Some((p.x, p.y)), stuck, false));
                    self.target.set(Some((x, y)));
                    w.set_outer_position(PhysicalPosition::new(x, y));
                }
                _ => {
                    self.state.set((last, stuck, true));
                    let _ = w.drag_window();
                }
            }
        });
    }
}

impl Mover {
    /// The place this drag last asked for (physical), if any.
    pub fn target(&self) -> Option<(i32, i32)> {
        self.target.get()
    }
}

/// Where a rectangle (x, y, w, h) goes to lie inside `bounds`; one larger
/// than the bounds keeps its top left inside.
pub fn clamp_into(r: (i32, i32, u32, u32), bounds: Option<(i32, i32, u32, u32)>) -> (i32, i32) {
    let Some((bx, by, bw, bh)) = bounds else { return (r.0, r.1) };
    let fit = |p: i32, len: u32, b: i32, blen: u32| p.min(b + blen as i32 - len as i32).max(b);
    (fit(r.0, r.2, bx, bw), fit(r.1, r.3, by, bh))
}

impl Mover {
    /// A window resized by the app from one of its edges, kept inside
    /// `bounds` (a memo on its board: 기현님). The window manager's resize
    /// cannot be kept in bounds, so a bounded window has no resize border
    /// and its edges call this instead. `edge` is (-1 left / 0 / 1 right,
    /// -1 top / 0 / 1 bottom); (dx, dy) the pointer's move in logical
    /// pixels from the edge (which moves with the window); `first` on the
    /// first move of a drag; `min` the least size (logical).
    #[allow(clippy::too_many_arguments)]
    pub fn resize_within(&self, window: &slint::Window, edge: (i32, i32), dx: f32, dy: f32, first: bool, bounds: Option<(i32, i32, u32, u32)>, min: (f32, f32)) {
        let k = f64::from(window.scale_factor());
        let Some(r) = outer_rect(window) else { return };
        // The edges that do not move stay where the drag found them: the
        // window manager applies place and size apart, so a rectangle read
        // between the two would let them creep.
        if first || self.start.get().is_none() {
            self.start.set(Some(r));
        }
        let start = self.start.get().unwrap_or(r);
        let px = |v: f32| (f64::from(v) * k).round() as i32;
        let n = resize_rect(r, start, edge, (px(dx), px(dy)), bounds, (px(min.0).max(1) as u32, px(min.1).max(1) as u32));
        if n == r {
            return;
        }
        window.with_winit_window(|w| {
            if (n.0, n.1) != (r.0, r.1) {
                w.set_outer_position(PhysicalPosition::new(n.0, n.1));
            }
        });
        if (n.2, n.3) != (r.2, r.3) {
            window.set_size(slint::PhysicalSize::new(n.2, n.3));
        }
    }
}

/// The rectangle `r` (x, y, w, h) with its `edge` moved by `d`, the
/// opposite edge kept where it was at the drag's `start`: never past
/// `bounds`, never under `min`.
pub fn resize_rect(r: (i32, i32, u32, u32), start: (i32, i32, u32, u32), edge: (i32, i32), d: (i32, i32), bounds: Option<(i32, i32, u32, u32)>, min: (u32, u32)) -> (i32, i32, u32, u32) {
    // One axis: now (start, length), at the drag's start, edge, move,
    // bounds, least length.
    let axis = |now: (i32, u32), was: (i32, u32), e: i32, d: i32, lo: i32, hi: i32, least: u32| -> (i32, u32) {
        let end = now.0 + now.1 as i32;
        match e {
            1 => {
                let p = was.0;
                let e2 = (end + d).min(hi.max(end)).max(p + least as i32);
                (p, (e2 - p) as u32)
            }
            -1 => {
                let end = was.0 + was.1 as i32;
                let p2 = (now.0 + d).max(lo.min(now.0)).min(end - least as i32);
                (p2, (end - p2) as u32)
            }
            _ => now,
        }
    };
    let (bx0, by0, bx1, by1) = bounds.map_or((i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2), |(x, y, w, h)| (x, y, x + w as i32, y + h as i32));
    let (x, w) = axis((r.0, r.2), (start.0, start.2), edge.0, d.0, bx0, bx1, min.0);
    let (y, h) = axis((r.1, r.3), (start.1, start.3), edge.1, d.1, by0, by1, min.1);
    (x, y, w, h)
}

/// The window's outer rectangle in physical pixels, where the platform
/// tells (not native Wayland).
pub fn outer_rect(window: &slint::Window) -> Option<(i32, i32, u32, u32)> {
    window
        .with_winit_window(|w| {
            let p = w.outer_position().ok()?;
            let s = w.outer_size();
            Some((p.x, p.y, s.width, s.height))
        })
        .flatten()
}

/// The work area of the monitor holding the point (physical pixels):
/// (x, y, width, height).
pub fn monitor_at(window: &slint::Window, x: i32, y: i32) -> Option<(i32, i32, u32, u32)> {
    window
        .with_winit_window(|w| {
            let mut best = None;
            for m in w.available_monitors() {
                let (p, s) = (m.position(), m.size());
                let r = (p.x, p.y, s.width, s.height);
                if x >= p.x && x < p.x + s.width as i32 && y >= p.y && y < p.y + s.height as i32 {
                    return Some(r);
                }
                best.get_or_insert(r);
            }
            best
        })
        .flatten()
}

/// Put the window at a physical position (where the platform lets apps
/// place windows). Before `show` it becomes the place the window is created
/// at, so it does not first appear elsewhere.
pub fn place(window: &slint::Window, x: i32, y: i32) {
    if window.with_winit_window(|w| w.set_outer_position(PhysicalPosition::new(x, y))).is_none() {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_into, resize_rect};

    #[test]
    fn resize_stays_in_bounds() {
        let b = Some((100, 100, 500, 400));
        // Right and bottom past the edge: stop at it.
        assert_eq!(resize_rect((300, 300, 200, 150), (300, 300, 200, 150), (1, 1), (150, 90), b, (50, 50)), (300, 300, 300, 200));
        // Left and top past the edge: stop at it, the far edges stay.
        assert_eq!(resize_rect((150, 130, 200, 150), (150, 130, 200, 150), (-1, -1), (-90, -60), b, (50, 50)), (100, 100, 250, 180));
        // Inside: as asked.
        assert_eq!(resize_rect((200, 200, 200, 150), (200, 200, 200, 150), (1, 0), (30, 40), b, (50, 50)), (200, 200, 230, 150));
        // Never under the least size.
        assert_eq!(resize_rect((200, 200, 200, 150), (200, 200, 200, 150), (-1, 1), (400, -400), b, (60, 70)), (340, 200, 60, 70));
        // No bounds: free.
        assert_eq!(resize_rect((0, 0, 100, 100), (0, 0, 100, 100), (1, 1), (900, 900), None, (10, 10)), (0, 0, 1000, 1000));
        // Already past the edge (a shrunk board): growing outward does nothing,
        // shrinking still works.
        assert_eq!(resize_rect((100, 100, 600, 100), (100, 100, 600, 100), (1, 0), (20, 0), b, (50, 50)), (100, 100, 600, 100));
        assert_eq!(resize_rect((100, 100, 600, 100), (100, 100, 600, 100), (1, 0), (-150, 0), b, (50, 50)), (100, 100, 450, 100));
        // The window manager moved the top but has not sized it yet: the
        // bottom stays where the drag began.
        assert_eq!(resize_rect((200, 250, 200, 200), (200, 200, 200, 200), (0, -1), (0, 30), b, (50, 50)), (200, 280, 200, 120));
        assert_eq!(resize_rect((200, 250, 200, 200), (200, 200, 200, 200), (0, -1), (0, 500), b, (50, 70)), (200, 330, 200, 70));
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
