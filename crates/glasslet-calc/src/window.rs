//! The window: size, place and always on top.

use super::AppWindow;
use super::app::App;
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

impl App {
    /// Always on top (X11, Windows, macOS; Wayland has no such request).
    #[cfg(target_os = "android")]
    pub fn apply_window(&mut self, _ui: &AppWindow) {}

    #[cfg(not(target_os = "android"))]
    pub fn apply_window(&mut self, ui: &AppWindow) {
        use glasslet_shell::window::{kde_blur_behind, x11_keep_contents};
        let want = self.prefs.always_on_top;
        if self.on_top_applied != Some(want) {
            // Before the window exists there is nothing to set yet.
            if glasslet_shell::native::exists(ui.window()) {
                glasslet_shell::native::set_on_top(ui.window(), want);
                self.on_top_applied = Some(want);
                kde_blur_behind(ui.window());
                x11_keep_contents(ui.window());
                ui.set_app_resize(glasslet_shell::drag::app_resizes(ui.window()));
                apply_size_limits(ui);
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
            }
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
    let (size, pos) = window_geometry(ui);
    app.prefs.window = Some(size);
    if pos.is_some() {
        app.prefs.window_pos = pos;
    }
    app.save();
}

/// The window's size and, where the platform tells, its place.
pub type Geometry = ((u32, u32), Option<(i32, i32)>);

#[cfg(not(target_os = "android"))]
pub fn window_geometry(ui: &AppWindow) -> Geometry {
    glasslet_shell::window::geometry(ui.window())
}

#[cfg(not(target_os = "android"))]
/// `QCalc`'s window limits (at least 400 × 604 here); Rust sets the maximum.
fn apply_size_limits(ui: &AppWindow) {
    if let Some((w, h)) = glasslet_shell::window::size_limits(ui.window(), (400.0, 604.0)) {
        ui.set_max_window_width(w);
        ui.set_max_window_height(h);
    }
}

#[cfg(not(target_os = "android"))]
pub fn restore_position(ui: &AppWindow, pos: (i32, i32)) {
    glasslet_shell::window::restore_position(ui.window(), pos);
}
