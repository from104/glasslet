//! The window: size, place and always on top.

#[cfg(not(target_os = "android"))]
use std::cell::RefCell;
#[cfg(not(target_os = "android"))]
use std::rc::Rc;
#[cfg(not(target_os = "android"))]
use std::time::Duration;

#[cfg(not(target_os = "android"))]
use glasslet_num::to_f32;
#[cfg(not(target_os = "android"))]
use slint::ComponentHandle;

use super::AppWindow;
use super::app::App;
#[cfg(not(target_os = "android"))]
use super::wire::Shared;

/// Always on top (X11, Windows, macOS; Wayland has no such request).
#[cfg(target_os = "android")]
pub fn apply_window(_app: &mut App, _ui: &AppWindow) {}

#[cfg(not(target_os = "android"))]
pub fn apply_window(app: &mut App, ui: &AppWindow) {
    use glasslet_shell::window::{kde_blur_behind, x11_keep_contents};
    let want = app.prefs.window_flags.always_on_top;
    if app.on_top_applied != Some(want) {
        // Before the window exists there is nothing to set yet.
        if glasslet_shell::native::exists(ui.window()) {
            glasslet_shell::native::set_on_top(ui.window(), want);
            kde_blur_behind(ui.window());
            x11_keep_contents(ui.window());
            ui.set_app_resize(glasslet_shell::drag::app_resizes(ui.window()));
            // A later change, not the start (`restore_window` times that one):
            // the window may be on another monitor by now.
            if app.on_top_applied.is_some() {
                apply_size_limits(ui);
            }
            #[cfg(windows)]
            if glasslet_shell::window::live_resize::install(ui.window(), {
                let weak = ui.as_weak();
                move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.window().request_redraw();
                    }
                }
            }) {
                // Animations run during the drag now: no need to wait.
                ui.set_settle_layout(false);
            }
            app.on_top_applied = Some(want);
        }
    }
}

#[cfg(not(target_os = "android"))]
/// Save the window size and everything else before closing.
pub fn remember_size(app: &Rc<RefCell<App>>, ui: &AppWindow) {
    remember(&mut app.borrow_mut(), ui);
}

#[cfg(not(target_os = "android"))]
pub fn remember(app: &mut App, ui: &AppWindow) {
    if let Some((size, pos)) = window_geometry(ui) {
        app.prefs.window = Some(size);
        if pos.is_some() {
            app.prefs.window_pos = pos;
        }
    }
    app.save();
}

/// The window's size and, where the platform tells, its place.
#[cfg(not(target_os = "android"))]
pub type Geometry = ((u32, u32), Option<(i32, i32)>);

/// None while maximized, full screen or minimized.
#[cfg(not(target_os = "android"))]
pub fn window_geometry(ui: &AppWindow) -> Option<Geometry> {
    glasslet_shell::window::normal_geometry(ui.window())
}

#[cfg(not(target_os = "android"))]
/// `QCalc`'s window limits (at least 400 × 604 here); Rust sets the maximum.
/// False while the monitors are not known yet.
fn apply_size_limits(ui: &AppWindow) -> bool {
    use glasslet_shell::window::{size_limits, size_limits_before_show};
    let limits = if glasslet_shell::native::exists(ui.window()) {
        size_limits
    } else {
        size_limits_before_show
    };
    let Some((w, h)) = limits(ui.window(), (400.0, 604.0)) else {
        return false;
    };
    ui.set_max_window_width(w);
    ui.set_max_window_height(h);
    true
}

#[cfg(not(target_os = "android"))]
pub fn restore_position(ui: &AppWindow, pos: (i32, i32)) {
    glasslet_shell::window::restore_position(ui.window(), pos);
}

/// The window's place and size come back once it is on screen (before,
/// the platform has no window to move), and are kept every two seconds
/// when they change, so a crash, a logout or a kill loses little.
#[cfg(not(target_os = "android"))]
pub fn restore_window(ui: &AppWindow, app: &Shared) {
    // Read first: moving the window may call back into the app.
    let (saved_size, saved_pos) = {
        let a = app.borrow();
        (a.prefs.window, a.prefs.window_pos)
    };
    // The limits come before the first frame: shrinking a window just shown
    // races the compositor, and it stayed at either height. With several
    // monitors these are the largest limits, and the start leaves it at that:
    // Qt on Wayland names the first monitor until the window has settled, and
    // no fixed wait is long enough on a busy machine. winit knows no monitors
    // before the show, so there they follow.
    if !apply_size_limits(ui) {
        for ms in [50, 400] {
            let weak = ui.as_weak();
            slint::Timer::single_shot(Duration::from_millis(ms), move || {
                if let Some(ui) = weak.upgrade() {
                    apply_size_limits(&ui);
                }
            });
        }
    }
    // Created where it was, so it does not first appear where the system
    // puts new windows and then jump (Windows); checked again once shown.
    if let Some((w, h)) = saved_size {
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }
    if let Some(p) = saved_pos {
        restore_position(ui, p);
    }
    for ms in [30, 300] {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some((w, h)) = saved_size {
                ui.window()
                    .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
            }
            if let Some(p) = saved_pos {
                restore_position(&ui, p);
            } else {
                glasslet_shell::window::keep_in_work_area(ui.window());
            }
        });
    }
}
