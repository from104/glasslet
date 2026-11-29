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
}

/// Where the window was at the last request, how many requests in a row
/// left it there, and whether the window manager took over.
type DragState = (Option<(i32, i32)>, u8, bool);

impl Mover {
    /// The pointer left the press point by (dx, dy) logical pixels;
    /// `first` on the first move of a drag.
    pub fn move_by(&self, window: &slint::Window, dx: f32, dy: f32, first: bool) {
        if first {
            self.state.set((None, 0, false));
        }
        let (last, stuck, handed) = self.state.get();
        if handed {
            return;
        }
        window.with_winit_window(|w| {
            let k = w.scale_factor();
            match w.outer_position() {
                Ok(p) if stuck < 3 => {
                    let stuck = if last == Some((p.x, p.y)) { stuck + 1 } else { 0 };
                    self.state.set((Some((p.x, p.y)), stuck, false));
                    w.set_outer_position(PhysicalPosition::new(
                        p.x + (f64::from(dx) * k).round() as i32,
                        p.y + (f64::from(dy) * k).round() as i32,
                    ));
                }
                _ => {
                    self.state.set((last, stuck, true));
                    let _ = w.drag_window();
                }
            }
        });
    }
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
