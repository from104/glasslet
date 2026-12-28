//! The desktop window calls the Glasslet apps make (`glasslet_shell::window`,
//! native, drag), as a phone answers them: one full-screen window, nothing
//! to move, place, resize or keep on top. Same names and signatures, so an
//! app's code builds for both through its platform.rs.

pub mod window {
    use glasslet_num::to_int;

    pub fn select_renderer() {}
    pub fn kde_blur_behind(_w: &slint::Window) {}
    pub fn x11_keep_contents(_w: &slint::Window) {}
    pub fn keep_above(_child: &slint::Window, _parent: Option<&slint::Window>) {}
    pub fn raise(_window: &slint::Window) {}

    /// The window's size; no place on a phone.
    pub fn geometry(window: &slint::Window) -> ((u32, u32), Option<(i32, i32)>) {
        let s = window.size().to_logical(window.scale_factor());
        ((to_int(s.width), to_int(s.height)), None)
    }

    /// The same: a phone's window has no other state to tell apart.
    pub fn normal_geometry(window: &slint::Window) -> Option<glasslet_shell::fullscreen::Geometry> {
        Some(geometry(window))
    }

    pub fn monitor_place(_window: &slint::Window) -> Option<(String, (f64, f64))> {
        None
    }

    pub fn restore_place(
        _window: &slint::Window,
        _pos: Option<(i32, i32)>,
        _monitor: Option<(&str, (f64, f64))>,
    ) {
    }
    pub fn restore_position(_window: &slint::Window, _pos: (i32, i32)) {}
    pub fn settle_in_work_area<T: slint::ComponentHandle + 'static>(_ui: &T) {}

    pub mod live_resize {
        pub fn install(_window: &slint::Window, _redraw: impl Fn() + 'static) -> bool {
            false
        }
    }
}

pub mod native {
    /// The same events as `glasslet_shell::native`; a phone sends none.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Event {
        Focused(bool),
        Moved,
        Resized,
        Pointer(f32, f32),
        RightPress(f32, f32),
        RightRelease,
    }

    pub fn on_event(
        _window: &slint::Window,
        _hook: impl FnMut(&slint::Window, &Event) -> bool + 'static,
    ) {
    }

    pub fn scale_factor(window: &slint::Window) -> f64 {
        f64::from(window.scale_factor())
    }

    pub fn outer_size(window: &slint::Window) -> (u32, u32) {
        let s = window.size();
        (s.width, s.height)
    }

    pub fn set_outer_size(_window: &slint::Window, _w: u32, _h: u32) {}
    pub fn set_on_top(_window: &slint::Window, _on: bool) {}
    pub fn focus(_window: &slint::Window) {}

    pub fn exists(_window: &slint::Window) -> bool {
        true
    }

    pub use glasslet_shell::fullscreen::{Big, Geometry};

    /// The full-screen state the desktop tracks: a phone app is always full
    /// screen, so there is nothing to track.
    /// `{}`, not a unit struct: as `drag::Mover`.
    #[derive(Default)]
    pub struct Fullscreen {}

    impl Fullscreen {
        pub fn seed(&self, _g: Geometry) {}
        #[must_use]
        pub fn kind(&self) -> Big {
            Big::Full
        }
        pub fn choose(&self, _kind: Big) {}
        pub fn set(&self, _w: &slint::Window, _on: bool) {}
        #[must_use]
        pub fn normal_geometry(&self, w: &slint::Window) -> Geometry {
            super::window::geometry(w)
        }
        #[must_use]
        pub fn sync(&self, _w: &slint::Window) -> Option<bool> {
            None
        }
    }
}

pub mod drag {
    /// Moving or resizing a window by its glass: nothing moves on a phone.
    /// `{}`, not a unit struct: the desktop Mover has fields, so shared code
    /// can only write `Mover::default()`, and this stand-in takes the same.
    #[derive(Default)]
    pub struct Mover {}

    /// A phone's app is full screen: never resized by its edges.
    pub fn app_resizes(_window: &slint::Window) -> bool {
        false
    }

    /// One step of a resize drag (as the desktop's).
    #[derive(Clone, Copy, Debug)]
    pub struct Resize {
        pub edge: (i32, i32),
        pub dx: f32,
        pub dy: f32,
        pub first: bool,
        pub bounds: Option<(i32, i32, u32, u32)>,
        pub min: (f32, f32),
        pub max: (f32, f32),
    }

    impl Mover {
        pub fn move_by(&self, _window: &slint::Window, _dx: f32, _dy: f32, _first: bool) {}
        pub fn move_within(
            &self,
            _window: &slint::Window,
            _dx: f32,
            _dy: f32,
            _first: bool,
            _bounds: Option<(i32, i32, u32, u32)>,
        ) {
        }
        pub fn resize_within(&self, _window: &slint::Window, _r: Resize) {}
        #[must_use]
        pub fn target(&self) -> Option<(i32, i32)> {
            None
        }
    }

    #[must_use]
    pub fn clamp_into(
        r: (i32, i32, u32, u32),
        _bounds: Option<(i32, i32, u32, u32)>,
    ) -> (i32, i32) {
        (r.0, r.1)
    }

    /// The window fills the screen at (0, 0).
    pub fn outer_rect(window: &slint::Window) -> Option<(i32, i32, u32, u32)> {
        let s = window.size();
        Some((0, 0, s.width, s.height))
    }

    pub fn monitor_at(window: &slint::Window, _x: i32, _y: i32) -> Option<(i32, i32, u32, u32)> {
        outer_rect(window)
    }

    pub fn place(_window: &slint::Window, _x: i32, _y: i32) {}
}

/// `glasslet_shell::desktop`: notifications and the tray. A phone app posts
/// its own notifications (the app's Java side); here they are nothing.
pub mod notices {
    use std::sync::mpsc::Sender;

    #[derive(Clone, Debug)]
    pub struct Answer {
        pub tag: String,
        pub action: String,
    }

    pub fn notify(
        _app: &str,
        _icon: &str,
        _summary: &str,
        _body: &str,
        _actions: &[(&str, &str)],
        _tag: &str,
        _reply: Option<Sender<Answer>>,
    ) {
    }

    pub fn close(_tag: &str) {}

    /// No tray on a phone.
    #[must_use]
    pub fn tray_host() -> bool {
        false
    }
}
