//! What a Suite window needs from the platform that Slint's public API does
//! not give, the same for both backends: winit (Windows, and Linux until the
//! move is done) and Qt (Linux, `qt` feature; docs/QT-BACKEND.md). Apps call
//! these and name neither backend.

use glasslet_num::{to_f32, to_int};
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
pub fn on_event(
    window: &slint::Window,
    mut hook: impl FnMut(&slint::Window, &Event) -> bool + 'static,
) {
    use slint::winit_030::EventResult;
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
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
                at = (to_f32(position.x) / k, to_f32(position.y) / k);
                Event::Pointer(at.0, at.1)
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => Event::RightPress(at.0, at.1),
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            } => Event::RightRelease,
            _ => return EventResult::Propagate,
        };
        if hook(w, &e) {
            EventResult::PreventDefault
        } else {
            EventResult::Propagate
        }
    });
}

/// The X11 window id, on X11 or XWayland.
pub fn x11_id(window: &slint::Window) -> Option<u32> {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::native_id(window).and_then(|id| u32::try_from(id).ok());
    }
    window
        .with_winit_window(crate::window::x11_window_id)
        .flatten()
}

/// The native window: the X11 id or, on Windows, the HWND.
pub(crate) fn raw(window: &slint::Window) -> Option<raw_window_handle::RawWindowHandle> {
    use raw_window_handle::HasWindowHandle;
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let id = qt::native_id(window)?;
        return Some(raw_window_handle::RawWindowHandle::Xcb(
            raw_window_handle::XcbWindowHandle::new(std::num::NonZeroU32::new(
                u32::try_from(id).ok()?,
            )?),
        ));
    }
    window
        .with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw()))
        .flatten()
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
    window
        .with_winit_window(|w| w.outer_position().ok().map(|p| (p.x, p.y)))
        .flatten()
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
        return (
            to_int::<u32>((f64::from(s.width) * k).round()),
            to_int::<u32>((f64::from(s.height) * k).round()),
        );
    }
    window
        .with_winit_window(slint::winit_030::winit::window::Window::outer_size)
        .map_or_else(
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
        let k = to_f32(scale_factor(window));
        window.set_size(slint::LogicalSize::new(to_f32(w) / k, to_f32(h) / k));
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
    if window
        .with_winit_window(|w| w.set_outer_position(PhysicalPosition::new(x, y)))
        .is_none()
    {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
}

/// Let the window manager move the window with the pointer (a press is held).
pub fn start_system_move(window: &slint::Window) -> bool {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::start_system_move(window);
    }
    window
        .with_winit_window(|w| w.drag_window().is_ok())
        .unwrap_or(false)
}

/// Always on top of other windows, or not.
pub fn set_on_top(window: &slint::Window, on: bool) {
    use slint::winit_030::winit::window::WindowLevel;
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        qt::set_on_top(window, on);
        return;
    }
    window.with_winit_window(|w| {
        w.set_window_level(if on {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
    });
}

/// Raise the window and give it the keyboard.
pub fn focus(window: &slint::Window) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        qt::activate(window);
        return;
    }
    window.with_winit_window(slint::winit_030::winit::window::Window::focus_window);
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
    #[must_use]
    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && x < self.x + to_int::<i32>(self.width)
            && y >= self.y
            && y < self.y + to_int::<i32>(self.height)
    }
}

/// Every monitor, and the index of the one the window is on (if known).
pub fn monitors(window: &slint::Window) -> (Vec<Monitor>, Option<usize>) {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        let s = qt::screens(window);
        let current = s.iter().position(|s| s.current);
        let k = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
        return (
            s.into_iter()
                .map(|s| Monitor {
                    name: Some(s.name),
                    x: s.x,
                    y: s.y,
                    width: s.width,
                    height: s.height,
                    scale: k(s.scale),
                })
                .collect(),
            current,
        );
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
                    Monitor {
                        name: m.name(),
                        x: p.x,
                        y: p.y,
                        width: s.width,
                        height: s.height,
                        scale: k(m.scale_factor()),
                    }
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
/// `show()`, from the event loop).
pub fn exists(window: &slint::Window) -> bool {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::native_id(window).is_some();
    }
    window.with_winit_window(|_| ()).is_some()
}

use crate::fullscreen::Track;
pub use crate::fullscreen::{Big, Geometry, on_off, pick_normal};

/// The big states of a Suite window, the same on both backends: maximize
/// (Slint `set_maximized`: the window manager's own, so it stops at the work
/// area, panels and the task bar left alone; winit answers `WM_NCCALCSIZE`
/// with the monitor's work area for a frameless window) and full screen
/// (`set_fullscreen`: Qt's window state on Linux, winit's borderless full
/// screen `Fullscreen::Borderless(None)` on Windows). Both backends report a
/// change the window manager made (Super+Up, sway `fullscreen toggle`) back
/// through `is_maximized` / `is_fullscreen`. It keeps the normal window's
/// geometry, so what an app saves is never the screen's or the work area's
/// size (GCAL-PARITY §E.3); the rules are [`crate::fullscreen::Track`]'s.
#[derive(Default)]
pub struct Fullscreen {
    track: std::cell::Cell<Track>,
    kind: std::cell::Cell<Big>,
}

/// The logical sizes a big window takes: the monitor's and its work area's.
fn bigs(w: &slint::Window) -> Vec<(u32, u32)> {
    let Some(m) = current_monitor(w) else {
        return Vec::new();
    };
    let k = if m.scale.is_finite() && m.scale > 0.0 {
        m.scale
    } else {
        1.0
    };
    let logical = |pw: u32, ph: u32| {
        (
            to_int::<u32>((f64::from(pw) / k).round()),
            to_int::<u32>((f64::from(ph) / k).round()),
        )
    };
    let mut v = vec![logical(m.width, m.height)];
    // The work area inside this monitor (its middle on the monitor).
    let inside = |&(x, y, ww, wh): &Rect| {
        let (cx, cy) = (x + to_int::<i32>(ww) / 2, y + to_int::<i32>(wh) / 2);
        cx >= m.x
            && cy >= m.y
            && cx < m.x + to_int::<i32>(m.width)
            && cy < m.y + to_int::<i32>(m.height)
    };
    if let Some(&(_, _, ww, wh)) = work_areas(w).iter().find(|r| inside(r)) {
        v.push(logical(ww, wh));
    }
    v
}

/// Maximized or full screen.
fn is_big(w: &slint::Window) -> bool {
    w.is_fullscreen() || w.is_maximized()
}

impl Fullscreen {
    /// Maximized or full screen.
    pub fn is_on(&self, w: &slint::Window) -> bool {
        is_big(w)
    }

    /// Which big state the window is in, or the next [`Self::set`] asks for.
    pub fn kind(&self) -> Big {
        self.kind.get()
    }

    /// The big state the next [`Self::set`] (on) asks for.
    pub fn choose(&self, kind: Big) {
        self.kind.set(kind);
    }

    /// The geometry saved last time (`load_window`): kept as the normal one
    /// until the window says otherwise.
    pub fn seed(&self, g: Geometry) {
        let mut t = self.track.get();
        t.seed(g);
        self.track.set(t);
    }

    /// Enters the chosen big state ([`Self::choose`]) or leaves both.
    /// Entering keeps the normal geometry.
    pub fn set(&self, w: &slint::Window, on: bool) {
        let mut t = self.track.get();
        // No window yet: no size to keep (Track keeps the seed, agy 2차 #10).
        let g = if exists(w) {
            crate::window::geometry(w)
        } else {
            ((0, 0), None)
        };
        t.ask(on, is_big(w), g, &bigs(w), crate::time::now_ms());
        self.track.set(t);
        match (on, self.kind.get()) {
            // Full screen over maximized: leaving it ends both (below).
            (true, Big::Full) => w.set_fullscreen(true),
            (true, Big::Max) => {
                if w.is_fullscreen() {
                    w.set_fullscreen(false);
                }
                w.set_maximized(true);
            }
            (false, _) => {
                if w.is_fullscreen() {
                    w.set_fullscreen(false);
                }
                if w.is_maximized() {
                    w.set_maximized(false);
                }
            }
        }
    }

    /// The geometry to save: the one before the big state while in it (or
    /// leaving it), else the window's own.
    pub fn normal_geometry(&self, w: &slint::Window) -> Geometry {
        self.track.get().normal_geometry(
            is_big(w),
            crate::window::geometry(w),
            &bigs(w),
            crate::time::now_ms(),
        )
    }

    /// Call a moment after [`Event::Resized`] and [`Event::Moved`] (Qt
    /// sends the resize before its window state changes; call it again a
    /// little later too): follows a change the window manager made. Some(new
    /// state) when it changed; while normal it keeps the geometry, so a big
    /// state the window manager starts still leaves the normal one to save.
    pub fn sync(&self, w: &slint::Window) -> Option<bool> {
        if !exists(w) {
            return None;
        }
        if w.is_fullscreen() {
            self.kind.set(Big::Full);
        } else if w.is_maximized() {
            self.kind.set(Big::Max);
        }
        let mut t = self.track.get();
        let r = t.sync(
            is_big(w),
            crate::window::geometry(w),
            &bigs(w),
            crate::time::now_ms(),
        );
        self.track.set(t);
        r
    }
}

/// A rectangle in physical pixels: x, y, width, height.
pub type Rect = (i32, i32, u32, u32);

/// The work areas of the monitors (without panels and docks), physical
/// pixels. Where the platform does not tell, the whole monitors.
pub fn work_areas(window: &slint::Window) -> Vec<Rect> {
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if qt::is_qt(window) {
        return qt::screens(window).into_iter().map(|s| s.work).collect();
    }
    #[cfg(windows)]
    {
        let _ = window;
        win::work_areas()
    }
    #[cfg(not(windows))]
    {
        monitors(window)
            .0
            .into_iter()
            .map(|m| (m.x, m.y, m.width, m.height))
            .collect()
    }
}

/// The other shown windows of the Glasslet Suite (this app's and the other
/// apps'), physical pixels, for edges to pull to. Empty where the platform
/// does not tell (native Wayland).
pub fn suite_windows(window: &slint::Window) -> Vec<Rect> {
    #[cfg(windows)]
    {
        let own = match raw(window) {
            Some(raw_window_handle::RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        win::suite_windows(own)
    }
    #[cfg(not(windows))]
    {
        x11_id(window).map(x11::suite_windows).unwrap_or_default()
    }
}

#[cfg(not(windows))]
mod x11 {
    use super::Rect;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

    /// Every mapped, not minimised client whose `WM_CLASS` names a Glasslet
    /// app, but `own`.
    pub fn suite_windows(own: u32) -> Vec<Rect> {
        let Ok((conn, screen)) = x11rb::connect(None) else {
            return Vec::new();
        };
        let root = conn.setup().roots[screen].root;
        let atom = |n: &[u8]| {
            conn.intern_atom(false, n)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| r.atom)
        };
        let (Some(list), Some(state), Some(hidden)) = (
            atom(b"_NET_CLIENT_LIST"),
            atom(b"_NET_WM_STATE"),
            atom(b"_NET_WM_STATE_HIDDEN"),
        ) else {
            return Vec::new();
        };
        let Some(clients) = conn
            .get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return Vec::new();
        };
        let ids: Vec<u32> = clients
            .value32()
            .map(std::iter::Iterator::collect)
            .unwrap_or_default();
        ids.into_iter()
            .filter(|&w| w != own)
            .filter_map(|w| {
                let class = conn
                    .get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
                    .ok()?
                    .reply()
                    .ok()?;
                if !is_suite(&class.value) {
                    return None;
                }
                let attrs = conn.get_window_attributes(w).ok()?.reply().ok()?;
                if attrs.map_state != MapState::VIEWABLE {
                    return None;
                }
                let st = conn
                    .get_property(false, w, state, AtomEnum::ATOM, 0, 64)
                    .ok()?
                    .reply()
                    .ok()?;
                if st.value32().is_some_and(|mut v| v.any(|a| a == hidden)) {
                    return None;
                }
                let g = conn.get_geometry(w).ok()?.reply().ok()?;
                let at = conn
                    .translate_coordinates(w, root, 0, 0)
                    .ok()?
                    .reply()
                    .ok()?;
                Some((
                    i32::from(at.dst_x),
                    i32::from(at.dst_y),
                    u32::from(g.width),
                    u32::from(g.height),
                ))
            })
            .collect()
    }

    /// `WM_CLASS` is "instance\0class\0": a Glasslet app's binary name.
    fn is_suite(class: &[u8]) -> bool {
        class
            .split(|&b| b == 0)
            .any(|p| p.len() > 9 && p[..9].eq_ignore_ascii_case(b"glasslet-"))
    }

    #[cfg(test)]
    #[test]
    fn suite_classes() {
        assert!(is_suite(b"glasslet-memo\0Glasslet-memo\0"));
        assert!(is_suite(b"x\0Glasslet-calc\0"));
        assert!(!is_suite(b"firefox\0Firefox\0"));
        assert!(!is_suite(b"glasslet\0"));
    }
}

#[cfg(windows)]
mod win {
    use super::Rect;

    #[repr(C)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: RectW,
        work: RectW,
        flags: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: isize,
            clip: *const RectW,
            f: unsafe extern "system" fn(isize, isize, *mut RectW, isize) -> i32,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(m: isize, info: *mut MonitorInfo) -> i32;
        fn EnumWindows(f: unsafe extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
        fn IsWindowVisible(h: isize) -> i32;
        fn IsIconic(h: isize) -> i32;
        fn GetWindowRect(h: isize, r: *mut RectW) -> i32;
        fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(p: isize, flags: u32, name: *mut u16, len: *mut u32) -> i32;
        fn CloseHandle(h: isize) -> i32;
    }

    fn rect(r: &RectW) -> Rect {
        (
            r.left,
            r.top,
            (r.right - r.left).max(0) as u32,
            (r.bottom - r.top).max(0) as u32,
        )
    }

    unsafe extern "system" fn monitor(m: isize, _dc: isize, _r: *mut RectW, data: isize) -> i32 {
        let mut info = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            monitor: RectW {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            work: RectW {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            flags: 0,
        };
        // SAFETY: `data` is the Vec passed by work_areas, alive for the call.
        let out = unsafe { &mut *(data as *mut Vec<Rect>) };
        if unsafe { GetMonitorInfoW(m, &mut info) } != 0 {
            out.push(rect(&info.work));
        }
        1
    }

    pub fn work_areas() -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        // SAFETY: the callback only writes into `out`, which outlives the call.
        unsafe {
            EnumDisplayMonitors(
                0,
                std::ptr::null(),
                monitor,
                &mut out as *mut Vec<Rect> as isize,
            )
        };
        out
    }

    /// The process's program file name, lower case, without folders.
    fn program(h: isize) -> Option<String> {
        const QUERY_LIMITED: u32 = 0x1000;
        let mut pid = 0u32;
        // SAFETY: plain queries on a window handle EnumWindows gave.
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        let p = unsafe { OpenProcess(QUERY_LIMITED, 0, pid) };
        if p == 0 {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` holds `len` u16s; the handle is closed right after.
        let ok = unsafe { QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) } != 0;
        unsafe { CloseHandle(p) };
        ok.then(|| {
            String::from_utf16_lossy(&buf[..len as usize])
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_lowercase()
        })
    }

    struct Walk {
        own: isize,
        out: Vec<Rect>,
    }

    unsafe extern "system" fn window(h: isize, data: isize) -> i32 {
        // SAFETY: `data` is the Walk passed by suite_windows, alive for the call.
        let walk = unsafe { &mut *(data as *mut Walk) };
        // SAFETY: plain queries on a window handle EnumWindows gave.
        if h == walk.own || unsafe { IsWindowVisible(h) } == 0 || unsafe { IsIconic(h) } != 0 {
            return 1;
        }
        if program(h).is_some_and(|n| n.starts_with("glasslet-")) {
            let mut r = RectW {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { GetWindowRect(h, &mut r) } != 0 {
                walk.out.push(rect(&r));
            }
        }
        1
    }

    pub fn suite_windows(own: isize) -> Vec<Rect> {
        let mut walk = Walk {
            own,
            out: Vec::new(),
        };
        // SAFETY: the callback only writes into `walk`, which outlives the call.
        unsafe { EnumWindows(window, &mut walk as *mut Walk as isize) };
        walk.out
    }
}
