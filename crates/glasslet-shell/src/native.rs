//! What a Suite window needs from the platform that Slint's public API does
//! not give, the same for both backends: winit (Windows, and Linux until the
//! move is done) and Qt (Linux, `qt` feature; docs/QT-BACKEND.md). Apps call
//! these and name neither backend.

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::dpi::PhysicalPosition;

#[cfg(all(target_os = "linux", feature = "qt"))]
use i_slint_backend_qt::glasslet as qt;

/// The window events the apps listen to. Positions are logical, inside the
/// window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Focused(bool),
    Moved,
    Resized,
    /// The pointer moved to (x, y).
    Pointer(f32, f32),
    /// The right button went down at (x, y).
    RightPress(f32, f32),
    RightRelease,
}

/// Calls `hook` for each [`Event`]; it returns true to keep the event from
/// Slint (only right press and release can be kept). One hook per window, a
/// new one replaces the old. The system's modifier state (sticky keys)
/// reaches Slint on both backends without the app doing anything.
pub fn on_event(window: &slint::Window, mut hook: impl FnMut(&slint::Window, &Event) -> bool + 'static) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        qt::on_event(window, move |w, e| {
            let e = match *e {
                qt::Event::Focused(f) => Event::Focused(f),
                qt::Event::Moved => Event::Moved,
                qt::Event::Resized => Event::Resized,
                qt::Event::Pointer(x, y) => Event::Pointer(x, y),
                qt::Event::RightPress(x, y) => Event::RightPress(x, y),
                qt::Event::RightRelease => Event::RightRelease,
            };
            hook(w, &e)
        });
        return;
    }
    use slint::winit_030::EventResult;
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
    let mut mods = crate::window::OsModifiers::default();
    let mut at = (0.0f32, 0.0f32);
    window.on_winit_window_event(move |w, ev| {
        mods.handle(w, ev);
        let k = w.scale_factor();
        let e = match ev {
            WindowEvent::Focused(f) => Event::Focused(*f),
            WindowEvent::Moved(_) => Event::Moved,
            WindowEvent::Resized(_) => Event::Resized,
            WindowEvent::CursorMoved { position, .. } => {
                at = (position.x as f32 / k, position.y as f32 / k);
                Event::Pointer(at.0, at.1)
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => Event::RightPress(at.0, at.1),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. } => Event::RightRelease,
            _ => return EventResult::Propagate,
        };
        if hook(w, &e) { EventResult::PreventDefault } else { EventResult::Propagate }
    });
}

/// The X11 window id, on X11 or XWayland.
pub fn x11_id(window: &slint::Window) -> Option<u32> {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::native_id(window).and_then(|id| u32::try_from(id).ok());
    }
    window.with_winit_window(crate::window::x11_window_id).flatten()
}

/// The native window: the X11 id or, on Windows, the HWND.
pub(crate) fn raw(window: &slint::Window) -> Option<raw_window_handle::RawWindowHandle> {
    use raw_window_handle::HasWindowHandle;
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let id = qt::native_id(window)?;
        return Some(raw_window_handle::RawWindowHandle::Xcb(raw_window_handle::XcbWindowHandle::new(std::num::NonZeroU32::new(u32::try_from(id).ok()?)?)));
    }
    window.with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten()
}

/// The window's top left on the screen in physical pixels, where the
/// platform tells (not native Wayland).
pub fn outer_position(window: &slint::Window) -> Option<(i32, i32)> {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        // Frameless: the outer place is the window's own.
        return qt::native_id(window).map(|_| {
            let p = window.position();
            (p.x, p.y)
        });
    }
    window.with_winit_window(|w| w.outer_position().ok().map(|p| (p.x, p.y))).flatten()
}

/// Physical pixels per logical pixel. On Qt, Slint's own `scale_factor()`
/// stays 1 (Qt scales the drawing itself), so this asks Qt.
pub fn scale_factor(window: &slint::Window) -> f64 {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if let Some(k) = qt::device_pixel_ratio(window) {
        return k;
    }
    f64::from(window.scale_factor())
}

/// The window's outer size in physical pixels.
pub fn outer_size(window: &slint::Window) -> (u32, u32) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let (s, k) = (window.size(), scale_factor(window));
        return ((f64::from(s.width) * k).round() as u32, (f64::from(s.height) * k).round() as u32);
    }
    window.with_winit_window(|w| w.outer_size()).map_or_else(
        || {
            let s = window.size();
            (s.width, s.height)
        },
        |s| (s.width, s.height),
    )
}

/// Make the window (w, h) physical pixels big.
pub fn set_outer_size(window: &slint::Window, w: u32, h: u32) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let k = scale_factor(window) as f32;
        window.set_size(slint::LogicalSize::new(w as f32 / k, h as f32 / k));
        return;
    }
    window.set_size(slint::PhysicalSize::new(w, h));
}

/// Put the window's top left at (x, y) physical pixels.
pub fn set_outer_position(window: &slint::Window, x: i32, y: i32) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        window.set_position(slint::PhysicalPosition::new(x, y));
        return;
    }
    // Before the window exists, Slint keeps the place for its creation.
    if window.with_winit_window(|w| w.set_outer_position(PhysicalPosition::new(x, y))).is_none() {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
}

/// Let the window manager move the window with the pointer (a press is held).
pub fn start_system_move(window: &slint::Window) -> bool {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::start_system_move(window);
    }
    window.with_winit_window(|w| w.drag_window().is_ok()).unwrap_or(false)
}

/// Always on top of other windows, or not.
pub fn set_on_top(window: &slint::Window, on: bool) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        qt::set_on_top(window, on);
        return;
    }
    use slint::winit_030::winit::window::WindowLevel;
    window.with_winit_window(|w| w.set_window_level(if on { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
}

/// Raise the window and give it the keyboard.
pub fn focus(window: &slint::Window) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        qt::activate(window);
        return;
    }
    window.with_winit_window(|w| w.focus_window());
}

/// A monitor: name, rectangle in physical pixels, scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

impl Monitor {
    /// True when (x, y) is on it.
    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width as i32 && y >= self.y && y < self.y + self.height as i32
    }
}

/// Every monitor, and the index of the one the window is on (if known).
pub fn monitors(window: &slint::Window) -> (Vec<Monitor>, Option<usize>) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let s = qt::screens(window);
        let current = s.iter().position(|s| s.current);
        let k = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
        return (s.into_iter().map(|s| Monitor { name: Some(s.name), x: s.x, y: s.y, width: s.width, height: s.height, scale: k(s.scale) }).collect(), current);
    }
    window
        .with_winit_window(|w| {
            let cur = w.current_monitor();
            let list: Vec<_> = w.available_monitors().collect();
            let current = cur.and_then(|c| list.iter().position(|m| *m == c));
            let k = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
            let list = list
                .iter()
                .map(|m| {
                    let (p, s) = (m.position(), m.size());
                    Monitor { name: m.name(), x: p.x, y: p.y, width: s.width, height: s.height, scale: k(m.scale_factor()) }
                })
                .collect();
            (list, current)
        })
        .unwrap_or_default()
}

/// The monitor the window is on, else the first one.
pub fn current_monitor(window: &slint::Window) -> Option<Monitor> {
    let (mut list, current) = monitors(window);
    match current {
        Some(i) if i < list.len() => Some(list.swap_remove(i)),
        _ => list.into_iter().next(),
    }
}

/// True once the platform window exists (Slint makes it lazily, after
/// show(), from the event loop).
pub fn exists(window: &slint::Window) -> bool {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::native_id(window).is_some();
    }
    window.with_winit_window(|_| ()).is_some()
}

/// A window's size and place: logical size, physical top left where known
/// (as [`crate::window::geometry`]).
pub type Geometry = ((u32, u32), Option<(i32, i32)>);

/// Full screen for a Suite window, the same on both backends: Slint's
/// `set_fullscreen` is followed by Qt's window state (Linux) and by winit's
/// borderless full screen (`Fullscreen::Borderless(None)`, Windows); both
/// report a change the window manager made (sway `fullscreen toggle`) back
/// through `is_fullscreen`. It keeps the normal window's geometry, so what
/// an app saves is never the screen's size (GCAL-PARITY §E.3).
#[derive(Default)]
pub struct Fullscreen {
    on: std::cell::Cell<bool>,
    normal: std::cell::Cell<Option<Geometry>>,
}

impl Fullscreen {
    pub fn is_on(&self, w: &slint::Window) -> bool {
        w.is_fullscreen()
    }

    /// Enters or leaves full screen. Entering keeps the normal geometry.
    pub fn set(&self, w: &slint::Window, on: bool) {
        if on && !w.is_fullscreen() {
            self.normal.set(Some(crate::window::geometry(w)));
        }
        self.on.set(on);
        w.set_fullscreen(on);
    }

    /// Flips full screen; the new state.
    pub fn toggle(&self, w: &slint::Window) -> bool {
        let on = !w.is_fullscreen();
        self.set(w, on);
        on
    }

    /// The geometry to save: the one before full screen while full screen,
    /// else the window's own.
    pub fn normal_geometry(&self, w: &slint::Window) -> Geometry {
        pick_normal(w.is_fullscreen(), self.normal.get(), crate::window::geometry(w))
    }

    /// Call a moment after [`Event::Resized`] and [`Event::Moved`] (Qt
    /// sends the resize before its window state changes): follows a change the
    /// window manager made. Some(new state) when it changed; while normal it
    /// keeps the geometry, so a full screen the window manager starts still
    /// leaves the normal one to save.
    pub fn sync(&self, w: &slint::Window) -> Option<bool> {
        let now = w.is_fullscreen();
        if now != self.on.get() {
            self.on.set(now);
            return Some(now);
        }
        if !now && exists(w) {
            self.normal.set(Some(crate::window::geometry(w)));
        }
        None
    }
}

/// `on` / `off` for a full screen request; anything else (`toggle`) flips.
pub fn on_off(word: &str) -> Option<bool> {
    match word {
        "on" | "true" | "1" => Some(true),
        "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// The geometry to save (see [`Fullscreen::normal_geometry`]).
pub fn pick_normal(fullscreen: bool, normal: Option<Geometry>, now: Geometry) -> Geometry {
    match (fullscreen, normal) {
        (true, Some(n)) => n,
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_geometry_is_saved_not_the_screen() {
        let normal = ((760, 580), Some((100, 80)));
        let screen = ((1920, 1080), Some((0, 0)));
        assert_eq!(pick_normal(true, Some(normal), screen), normal);
        assert_eq!(pick_normal(false, Some(normal), screen), screen);
        // Full screen from the start with nothing kept: what there is.
        assert_eq!(pick_normal(true, None, screen), screen);
    }
}
