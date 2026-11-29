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

/// Put the window back where it was, if that place is on a screen now.
pub fn restore_position(window: &slint::Window, pos: (i32, i32)) {
    use slint::winit_030::winit::dpi::PhysicalPosition;
    window.with_winit_window(|w| {
        // At least 40 px of the title bar must be on some monitor.
        let on_screen = w.available_monitors().any(|m| {
            let (mp, ms) = (m.position(), m.size());
            pos.0 + 40 > mp.x && pos.0 < mp.x + ms.width as i32 - 40 && pos.1 >= mp.y - 10 && pos.1 < mp.y + ms.height as i32 - 40
        });
        if on_screen {
            w.set_outer_position(PhysicalPosition::new(pos.0, pos.1));
        }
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

    /// Asks the app's window to redraw (the app holds the only handle to it).
    type Redraw = Box<dyn Fn()>;
    thread_local!(static UI: RefCell<Option<Redraw>> = const { RefCell::new(None) });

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
                    if let Some(redraw) = u.borrow().as_ref() {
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

    /// Subclass the window once; false when it could not be done. `redraw`
    /// asks the app's window for a new frame on each tick.
    pub fn install(window: &slint::Window, redraw: impl Fn() + 'static) -> bool {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        if UI.with(|u| u.borrow().is_some()) {
            return true;
        }
        let hwnd = window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
                _ => None,
            })
            .flatten();
        let Some(hwnd) = hwnd else { return false };
        // SAFETY: subclassing our own top-level window on its own thread.
        let ok = unsafe { SetWindowSubclass(hwnd, proc_, TICK, 0) } != 0;
        if ok {
            UI.with(|u| *u.borrow_mut() = Some(Box::new(redraw)));
        }
        ok
    }
}
