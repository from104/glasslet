//! Window helpers for the frameless glass windows: X11 and KDE requests,
//! size limits, saved geometry, and Windows' live resize.

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::window::Window as WinitWindow;

/// FemtoVG (OpenGL) first, for see-through glass; else the software
/// renderer. winit's event loop can be made only once in a process, and a
/// failed OpenGL start has already made it, so the software fallback runs
/// as a fresh process with `SLINT_BACKEND=winit-software` (selecting it
/// here would fail: "EventLoop can't be recreated"). `SLINT_BACKEND` set
/// by the user wins.
pub fn select_renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return;
    }
    if slint::BackendSelector::new().backend_name("winit".into()).renderer_name("femtovg".into()).select().is_ok() {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Ok(status) = std::process::Command::new(exe).args(std::env::args_os().skip(1)).env("SLINT_BACKEND", "winit-software").status()
    {
        std::process::exit(status.code().unwrap_or(1));
    }
    let _ = slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select();
}

/// On KDE Plasma (X11 or XWayland), ask KWin to blur what is behind the
/// window: `_KDE_NET_WM_BLUR_BEHIND_REGION` with no rectangles means the
/// whole window. GNOME has no such request; elsewhere this does nothing.
pub fn kde_blur_behind(w: &WinitWindow) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    if !kde {
        return;
    }
    let Some(id) = x11_window_id(w) else { return };
    let Ok((conn, _)) = x11rb::connect(None) else { return };
    let Ok(Ok(atom)) = conn.intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION").map(|c| c.reply()) else { return };
    let empty: [u32; 0] = [];
    let _ = conn.change_property32(PropMode::REPLACE, id, atom.atom, AtomEnum::CARDINAL, &empty);
    let _ = conn.flush();
}

/// The X11 window id (X11 or XWayland), if this is one.
pub fn x11_window_id(w: &WinitWindow) -> Option<u32> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        // c_ulong: u64 on Linux, u32 on Windows (where this never runs).
        #[allow(clippy::unnecessary_cast)]
        RawWindowHandle::Xlib(h) => Some(h.window as u32),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// X11: while the window is resized, keep its old pixels instead of
/// clearing the new size to the background (no background pixmap) and pin
/// them to the top left (bit gravity), so nothing blinks before the app has
/// drawn the new frame (기현님: resizing flickered on XWayland).
pub fn x11_keep_contents(w: &WinitWindow) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt, Gravity};
    let Some(id) = x11_window_id(w) else { return };
    let Ok((conn, _)) = x11rb::connect(None) else { return };
    let aux = ChangeWindowAttributesAux::new().background_pixmap(x11rb::NONE).bit_gravity(Gravity::NORTH_WEST);
    let _ = conn.change_window_attributes(id, &aux);
    let _ = conn.flush();
}

/// Keep `child` above `parent` and with it (a memo on its board, the
/// board being a small desktop): X11 `WM_TRANSIENT_FOR`, Windows' owner
/// window (above it, minimised and closed with it). `None` lets it go.
/// Native Wayland has no such request here.
pub fn keep_above(child: &slint::Window, parent: Option<&slint::Window>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    let raw = |w: &slint::Window| w.with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten();
    let Some(c) = raw(child) else { return };
    let p = parent.and_then(raw);
    match c {
        #[allow(clippy::unnecessary_cast)]
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
            use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
            use x11rb::wrapper::ConnectionExt as _;
            let id = |h: RawWindowHandle| match h {
                RawWindowHandle::Xlib(h) => Some(h.window as u32),
                RawWindowHandle::Xcb(h) => Some(h.window.get()),
                _ => None,
            };
            let Some(cid) = id(c) else { return };
            let Ok((conn, _)) = x11rb::connect(None) else { return };
            // Waited for: a connection dropped right after its request
            // lost it now and then (seen on KWin).
            let _ = match p.and_then(id) {
                Some(pid) => conn.change_property32(PropMode::REPLACE, cid, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[pid]).map(|c| c.check()),
                None => conn.delete_property(cid, AtomEnum::WM_TRANSIENT_FOR.into()).map(|c| c.check()),
            };
        }
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
            }
            const GWLP_HWNDPARENT: i32 = -8;
            let owner = match p {
                Some(RawWindowHandle::Win32(o)) => o.hwnd.get(),
                _ => 0,
            };
            // SAFETY: both are this app's own top-level windows.
            unsafe { SetWindowLongPtrW(h.hwnd.get(), GWLP_HWNDPARENT, owner) };
        }
        _ => {}
    }
}

/// Put a window above its siblings without giving it the keys: a memo
/// pinned on its board stays above that board's other memos (only there,
/// not above other apps). X11: a restack request; Windows: `HWND_TOP`
/// without activation. Native Wayland: nothing.
pub fn raise(window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    let Some(h) = window.with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten() else { return };
    match h {
        #[allow(clippy::unnecessary_cast)]
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
            use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, StackMode};
            let id = match h {
                RawWindowHandle::Xlib(h) => h.window as u32,
                RawWindowHandle::Xcb(h) => h.window.get(),
                _ => return,
            };
            let Ok((conn, _)) = x11rb::connect(None) else { return };
            // Waited for, as in keep_above.
            let _ = conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)).map(|c| c.check());
        }
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
            }
            const SWP_NOSIZE: u32 = 0x1;
            const SWP_NOMOVE: u32 = 0x2;
            const SWP_NOACTIVATE: u32 = 0x10;
            // SAFETY: this app's own window; HWND_TOP is 0.
            unsafe { SetWindowPos(h.hwnd.get(), 0, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE) };
        }
        _ => {}
    }
}

/// The window's logical size and, where the platform tells (not native
/// Wayland), its top-left position in physical pixels.
pub fn geometry(window: &slint::Window) -> ((u32, u32), Option<(i32, i32)>) {
    let size = window.size().to_logical(window.scale_factor());
    let pos = window.with_winit_window(|w| w.outer_position().ok().map(|p| (p.x, p.y))).flatten();
    ((size.width.round() as u32, size.height.round() as u32), pos)
}

/// QCalc's window limits: at most half the monitor's width and two thirds
/// of its height on a landscape screen (two thirds × one third on a portrait
/// one), never below the minimum and never beyond the screen. The largest
/// logical size, or None before the window has a monitor.
pub fn size_limits(window: &slint::Window, min: (f64, f64)) -> Option<(f32, f32)> {
    let screen = window
        .with_winit_window(|w| {
            let m = w.current_monitor().or_else(|| w.available_monitors().next())?;
            let k = m.scale_factor();
            let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
            let s = m.size();
            Some((f64::from(s.width) / k, f64::from(s.height) / k))
        })
        .flatten();
    let (w, h) = screen?;
    let (max_w, max_h) = if w > h { (w / 2.0, h * 2.0 / 3.0) } else { (w * 2.0 / 3.0, h / 3.0) };
    let (min_w, min_h) = (min.0.min(w), min.1.min(h));
    Some((max_w.min(w).max(min_w) as f32, max_h.min(h).max(min_h) as f32))
}

/// Before the platform window exists (before `show`), a place handed to
/// Slint becomes the window's place at creation, so it opens there and does
/// not first appear where the system puts new windows and then jump
/// (Windows). Monitors are not known yet: the ones last seen are used, and
/// the caller moves the window once more after it shows, a no-op when the
/// place was right.
fn place_before_show(window: &slint::Window, pos: Option<(i32, i32)>, monitor: Option<(&str, (f64, f64))>) -> bool {
    if window.with_winit_window(|_| ()).is_some() {
        return false;
    }
    let want = monitor
        .and_then(|(name, (x, y))| {
            SEEN_MONITORS.with(|m| {
                let m = m.borrow();
                let (_, mp, k) = m.iter().find(|(n, _, _)| n == name)?;
                Some((mp.0 + (x * k).round() as i32, mp.1 + (y * k).round() as i32))
            })
        })
        .or(pos);
    if let Some((x, y)) = want {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
    true
}

thread_local! {
    /// Monitors seen by a shown window: (name, physical top-left, scale).
    static SEEN_MONITORS: std::cell::RefCell<Vec<(String, (i32, i32), f64)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn remember_monitors(w: &slint::winit_030::winit::window::Window) {
    let seen: Vec<_> = w.available_monitors().filter_map(|m| Some((m.name()?, (m.position().x, m.position().y), m.scale_factor()))).collect();
    if !seen.is_empty() {
        SEEN_MONITORS.with(|m| *m.borrow_mut() = seen);
    }
}

/// Moves a shown window unless it already stands there (a pixel or two of
/// rounding is no reason to move it again).
fn move_to(w: &slint::winit_030::winit::window::Window, x: i32, y: i32) {
    use slint::winit_030::winit::dpi::PhysicalPosition;
    if let Ok(p) = w.outer_position()
        && (p.x - x).abs() <= 2
        && (p.y - y).abs() <= 2
    {
        return;
    }
    w.set_outer_position(PhysicalPosition::new(x, y));
}

/// Put the window back where it was, if that place is on a screen now.
/// Called before `show`, the window opens there (see `place_before_show`).
pub fn restore_position(window: &slint::Window, pos: (i32, i32)) {
    if place_before_show(window, Some(pos), None) {
        return;
    }
    window.with_winit_window(|w| {
        remember_monitors(w);
        // At least 40 px of the title bar must be on some monitor.
        let on_screen = w.available_monitors().any(|m| {
            let (mp, ms) = (m.position(), m.size());
            pos.0 + 40 > mp.x && pos.0 < mp.x + ms.width as i32 - 40 && pos.1 >= mp.y - 10 && pos.1 < mp.y + ms.height as i32 - 40
        });
        if on_screen {
            move_to(w, pos.0, pos.1);
        }
    });
}

/// The monitor a window is on, by name, and the window's place on it in
/// logical pixels: a place that survives monitors moving around or a
/// different scale on each (MEMO-DESIGN §2).
pub fn monitor_place(window: &slint::Window) -> Option<(String, (f64, f64))> {
    window
        .with_winit_window(|w| {
            let m = w.current_monitor()?;
            let name = m.name()?;
            let p = w.outer_position().ok()?;
            let k = m.scale_factor();
            let mp = m.position();
            Some((name, (f64::from(p.x - mp.x) / k, f64::from(p.y - mp.y) / k)))
        })
        .flatten()
}

/// Put a window back: on its monitor (by name, logical place) when that is
/// there, else at its physical place; and if that is off every screen now,
/// pulled inside the nearest one instead of left out of reach.
/// Called before `show`, the window opens there (see `place_before_show`);
/// call it again once it shows, to check the place against the monitors.
pub fn restore_place(window: &slint::Window, pos: Option<(i32, i32)>, monitor: Option<(&str, (f64, f64))>) {
    if place_before_show(window, pos, monitor) {
        return;
    }
    window.with_winit_window(|w| {
        remember_monitors(w);
        let mons: Vec<_> = w.available_monitors().collect();
        let want = monitor
            .and_then(|(name, (x, y))| {
                let m = mons.iter().find(|m| m.name().as_deref() == Some(name))?;
                let (mp, k) = (m.position(), m.scale_factor());
                Some((mp.x + (x * k).round() as i32, mp.y + (y * k).round() as i32))
            })
            .or(pos);
        let Some((x, y)) = want else { return };
        let size = w.outer_size();
        let (ww, wh) = (size.width as i32, size.height as i32);
        let fits = |m: &slint::winit_030::winit::monitor::MonitorHandle| {
            let (mp, ms) = (m.position(), m.size());
            x + 40 > mp.x && x < mp.x + ms.width as i32 - 40 && y >= mp.y - 10 && y < mp.y + ms.height as i32 - 40
        };
        let (x, y) = if mons.is_empty() || mons.iter().any(fits) {
            (x, y)
        } else {
            // The nearest monitor (by its middle), and inside it.
            let m = mons
                .iter()
                .min_by_key(|m| {
                    let (mp, ms) = (m.position(), m.size());
                    let (cx, cy) = (mp.x + ms.width as i32 / 2, mp.y + ms.height as i32 / 2);
                    (i64::from(cx - x)).pow(2) + (i64::from(cy - y)).pow(2)
                })
                .expect("not empty");
            let (mp, ms) = (m.position(), m.size());
            (x.clamp(mp.x, (mp.x + ms.width as i32 - ww).max(mp.x)), y.clamp(mp.y, (mp.y + ms.height as i32 - wh).max(mp.y)))
        };
        move_to(w, x, y);
    });
}

/// Windows holds the app in its own modal loop while the user drags the
/// window's edge, and Slint's clock stops there, so transitions (narrow ↔
/// wide) froze until the drag ended. A window subclass starts a 16 ms timer
/// when the drag starts; each tick advances Slint's timers and animations
/// and asks for a redraw, which winit renders from WM_PAINT inside the loop.
#[cfg(windows)]
pub mod live_resize {
    use std::cell::RefCell;

    type Proc = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;
    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: isize, proc_: Proc, id: usize, data: usize) -> i32;
        fn DefSubclassProc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetTimer(hwnd: isize, id: usize, ms: u32, func: usize) -> usize;
        fn KillTimer(hwnd: isize, id: usize) -> i32;
    }
    const WM_TIMER: u32 = 0x0113;
    const WM_ENTERSIZEMOVE: u32 = 0x0231;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const TICK: usize = 0x6C61;

    /// Asks a window to redraw (the app holds the only handle to it); one
    /// per subclassed window, by its HWND (Memo has many windows).
    type Redraw = Box<dyn Fn()>;
    thread_local!(static UI: RefCell<Vec<(isize, Redraw)>> = const { RefCell::new(Vec::new()) });

    unsafe extern "system" fn proc_(hwnd: isize, msg: u32, wparam: usize, lparam: isize, _id: usize, _data: usize) -> isize {
        match msg {
            // SAFETY: plain Win32 calls on our own window.
            WM_ENTERSIZEMOVE => unsafe {
                SetTimer(hwnd, TICK, 16, 0);
            },
            WM_EXITSIZEMOVE => unsafe {
                KillTimer(hwnd, TICK);
            },
            WM_TIMER if wparam == TICK => {
                slint::platform::update_timers_and_animations();
                UI.with(|u| {
                    if let Some((_, redraw)) = u.borrow().iter().find(|(h, _)| *h == hwnd) {
                        redraw();
                    }
                });
                return 0;
            }
            _ => {}
        }
        // SAFETY: hands every message on to the window's own procedure.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    /// Subclass a window once; false when it could not be done. `redraw`
    /// asks that window for a new frame on each tick.
    pub fn install(window: &slint::Window, redraw: impl Fn() + 'static) -> bool {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        let hwnd = window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                _ => None,
            })
            .flatten();
        let Some(hwnd) = hwnd else { return false };
        if UI.with(|u| u.borrow().iter().any(|(h, _)| *h == hwnd)) {
            return true;
        }
        // SAFETY: subclassing our own top-level window on its own thread.
        let ok = unsafe { SetWindowSubclass(hwnd, proc_, TICK, 0) } != 0;
        if ok {
            UI.with(|u| u.borrow_mut().push((hwnd, Box::new(redraw))));
        }
        ok
    }
}

/// The system's modifier state, latched ones included, passed on to Slint.
///
/// Slint follows Ctrl and Alt only by their own key presses, and takes from
/// the system's modifier state only what was let go. A modifier the system
/// keeps for the next key (sticky keys: Ctrl, then E) is then lost: the E
/// arrives without Ctrl. For keys Shift was not affected, as the system
/// already types the shifted letter; a pointer press (Shift+click, Ctrl+click,
/// Ctrl+wheel) lost all three. This passes the system's state on as a press
/// of the modifier, and its end as the release: nothing of the app's own,
/// only what the desktop says.
///
/// Call [`OsModifiers::handle`] from the window's winit event hook.
#[derive(Default)]
pub struct OsModifiers {
    /// What the system last said is on.
    ctrl: bool,
    alt: bool,
    shift: bool,
    /// What this has told Slint is pressed.
    sent_ctrl: bool,
    sent_alt: bool,
    sent_shift: bool,
}

impl OsModifiers {
    pub fn handle(&mut self, w: &slint::Window, ev: &slint::winit_030::winit::event::WindowEvent) {
        use slint::platform::{Key, WindowEvent as SE};
        use slint::winit_030::winit::event::{ElementState, WindowEvent};
        // Before a key or a press of the pointer (Ctrl+click picks several,
        // Ctrl+wheel zooms): the modifiers the system holds are pressed for
        // Slint too.
        let press = |me: &mut Self| {
            for (on, sent, key) in [(me.ctrl, &mut me.sent_ctrl, Key::Control), (me.alt, &mut me.sent_alt, Key::Alt), (me.shift, &mut me.sent_shift, Key::Shift)] {
                if on && !*sent {
                    *sent = true;
                    w.dispatch_event(SE::KeyPressed { text: key.into() });
                }
            }
        };
        use slint::winit_030::winit::keyboard::{Key as WK, NamedKey};
        match ev {
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                (self.ctrl, self.alt) = if cfg!(target_os = "macos") { (s.super_key(), s.alt_key()) } else { (s.control_key(), s.alt_key()) };
                self.shift = s.shift_key();
                if !self.shift && self.sent_shift {
                    self.sent_shift = false;
                    w.dispatch_event(SE::KeyReleased { text: Key::Shift.into() });
                }
                if !self.ctrl && self.sent_ctrl {
                    self.sent_ctrl = false;
                    w.dispatch_event(SE::KeyReleased { text: Key::Control.into() });
                }
                if !self.alt && self.sent_alt {
                    self.sent_alt = false;
                    w.dispatch_event(SE::KeyReleased { text: Key::Alt.into() });
                }
            }
            // Before a key that is not a modifier.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !matches!(event.logical_key, WK::Named(NamedKey::Control | NamedKey::Alt | NamedKey::Shift | NamedKey::Super)) =>
            {
                press(self);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::MouseWheel { .. } => press(self),
            WindowEvent::Focused(false) => {
                self.ctrl = false;
                self.alt = false;
                self.shift = false;
                self.sent_ctrl = false;
                self.sent_alt = false;
                self.sent_shift = false;
            }
            _ => {}
        }
    }
}
