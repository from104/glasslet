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
/// place windows).
pub fn place(window: &slint::Window, x: i32, y: i32) {
    window.with_winit_window(|w| w.set_outer_position(PhysicalPosition::new(x, y)));
}

#[cfg(test)]
mod tests {
    use super::clamp_into;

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
