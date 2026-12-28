//! Window helpers for the frameless glass windows: X11 and KDE requests,
//! size limits, saved geometry, and Windows' live resize.

use glasslet_num::{to_f32, to_int};
use slint::winit_030::winit::window::Window as WinitWindow;

/// FemtoVG (OpenGL) first, for see-through glass; else the software
/// renderer. winit's event loop can be made only once in a process, and a
/// failed OpenGL start has already made it, so the software fallback runs
/// as a fresh process with `SLINT_BACKEND=winit-software` (selecting it
/// here would fail: "`EventLoop` can't be recreated"). `SLINT_BACKEND` set
/// by the user wins. Then the symbol fallback fonts (fonts.rs), in the
/// process that renders.
pub fn select_renderer() {
    pick_renderer();
    crate::fonts::add_symbol_fallbacks();
}

fn pick_renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return;
    }
    // Linux: Qt, for its input method modules (docs/QT-BACKEND.md); winit
    // when Qt cannot start.
    #[cfg(all(target_os = "linux", feature = "qt"))]
    // HAS_NATIVE_STYLE: built with Qt (a build without it, as a Flatpak SDK
    // with no Qt, selects fine but makes no window).
    if i_slint_backend_qt::HAS_NATIVE_STYLE
        && slint::BackendSelector::new()
            .backend_name("qt".into())
            .select()
            .is_ok()
    {
        return;
    }
    if slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .select()
        .is_ok()
    {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Ok(status) = std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .env("SLINT_BACKEND", "winit-software")
            .status()
    {
        std::process::exit(status.code().unwrap_or(1));
    }
    let _ = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select();
}

/// On KDE Plasma (X11 or XWayland), ask `KWin` to blur what is behind the
/// window: `_KDE_NET_WM_BLUR_BEHIND_REGION` with no rectangles means the
/// whole window. GNOME has no such request; elsewhere this does nothing.
pub fn kde_blur_behind(w: &slint::Window) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"));
    if !kde {
        return;
    }
    let Some(id) = crate::native::x11_id(w) else {
        return;
    };
    let Ok((conn, _)) = x11rb::connect(None) else {
        return;
    };
    let Ok(Ok(atom)) = conn
        .intern_atom(false, b"_KDE_NET_WM_BLUR_BEHIND_REGION")
        .map(x11rb::cookie::Cookie::reply)
    else {
        return;
    };
    let empty: [u32; 0] = [];
    let _ = conn.change_property32(PropMode::REPLACE, id, atom.atom, AtomEnum::CARDINAL, &empty);
    let _ = conn.flush();
}

/// The X11 window id (X11 or XWayland), if this is one.
#[must_use]
pub fn x11_window_id(w: &WinitWindow) -> Option<u32> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        // c_ulong: u64 on Linux, u32 on Windows (where this never runs).
        RawWindowHandle::Xlib(h) => Some(to_int::<u32>(h.window)),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// X11: while the window is resized, keep its old pixels instead of
/// clearing the new size to the background (no background pixmap) and pin
/// them to the top left (bit gravity), so nothing blinks before the app has
/// drawn the new frame (기현님: resizing flickered on XWayland).
pub fn x11_keep_contents(w: &slint::Window) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt, Gravity};
    let Some(id) = crate::native::x11_id(w) else {
        return;
    };
    let Ok((conn, _)) = x11rb::connect(None) else {
        return;
    };
    let aux = ChangeWindowAttributesAux::new()
        .background_pixmap(x11rb::NONE)
        .bit_gravity(Gravity::NORTH_WEST);
    let _ = conn.change_window_attributes(id, &aux);
    let _ = conn.flush();
}

/// Keep `child` above `parent` and with it (a memo on its board, the
/// board being a small desktop): X11 `WM_TRANSIENT_FOR`, Windows' owner
/// window (above it, minimised and closed with it). `None` lets it go.
/// Native Wayland has no such request here.
pub fn keep_above(child: &slint::Window, parent: Option<&slint::Window>) {
    use raw_window_handle::RawWindowHandle;
    #[cfg(all(target_os = "linux", feature = "qt"))]
    if i_slint_backend_qt::glasslet::is_qt(child) {
        // Qt's own transient parent, which it writes again on each map (and
        // would otherwise clear), then the property now, as below: Qt
        // writes it only when it maps the window.
        i_slint_backend_qt::glasslet::set_transient_parent(child, parent);
    }
    let raw = crate::native::raw;
    let Some(c) = raw(child) else { return };
    let p = parent.and_then(raw);
    match c {
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
            use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
            use x11rb::wrapper::ConnectionExt as _;
            let id = |h: RawWindowHandle| match h {
                RawWindowHandle::Xlib(h) => Some(to_int::<u32>(h.window)),
                RawWindowHandle::Xcb(h) => Some(h.window.get()),
                _ => None,
            };
            let Some(cid) = id(c) else { return };
            let Ok((conn, _)) = x11rb::connect(None) else {
                return;
            };
            // Waited for: a connection dropped right after its request
            // lost it now and then (seen on KWin).
            let _ = match p.and_then(id) {
                Some(pid) => conn
                    .change_property32(
                        PropMode::REPLACE,
                        cid,
                        AtomEnum::WM_TRANSIENT_FOR,
                        AtomEnum::WINDOW,
                        &[pid],
                    )
                    .map(x11rb::cookie::VoidCookie::check),
                None => conn
                    .delete_property(cid, AtomEnum::WM_TRANSIENT_FOR.into())
                    .map(x11rb::cookie::VoidCookie::check),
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
    use raw_window_handle::RawWindowHandle;
    let Some(h) = crate::native::raw(window) else {
        return;
    };
    match h {
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => {
            use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, StackMode};
            let id = match h {
                RawWindowHandle::Xlib(h) => to_int::<u32>(h.window),
                RawWindowHandle::Xcb(h) => h.window.get(),
                _ => return,
            };
            let Ok((conn, _)) = x11rb::connect(None) else {
                return;
            };
            // Waited for, as in keep_above.
            let _ = conn
                .configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))
                .map(x11rb::cookie::VoidCookie::check);
        }
        #[cfg(windows)]
        RawWindowHandle::Win32(h) => {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn SetWindowPos(
                    hwnd: isize,
                    after: isize,
                    x: i32,
                    y: i32,
                    cx: i32,
                    cy: i32,
                    flags: u32,
                ) -> i32;
            }
            const SWP_NOSIZE: u32 = 0x1;
            const SWP_NOMOVE: u32 = 0x2;
            const SWP_NOACTIVATE: u32 = 0x10;
            // SAFETY: this app's own window; HWND_TOP is 0.
            unsafe {
                SetWindowPos(
                    h.hwnd.get(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
                )
            };
        }
        _ => {}
    }
}

/// The window's logical size and, where the platform tells (not native
/// Wayland), its top-left position in physical pixels.
pub fn geometry(window: &slint::Window) -> ((u32, u32), Option<(i32, i32)>) {
    let size = window.size().to_logical(window.scale_factor());
    let pos = crate::native::outer_position(window);
    (
        (
            to_int::<u32>(size.width.round()),
            to_int::<u32>(size.height.round()),
        ),
        pos,
    )
}

/// The geometry to save, or None while it is not the normal window's:
/// minimized, maximized, full screen, or as large as the screen or its work
/// area (the size comes before the state). The caller keeps what it saved
/// last. Day and Todo, which track full screen, use
/// [`crate::native::Fullscreen::normal_geometry`] instead.
pub fn normal_geometry(window: &slint::Window) -> Option<crate::fullscreen::Geometry> {
    let now = geometry(window);
    let normal = !window.is_minimized() && !crate::native::is_or_looks_big(window, now.0);
    normal.then_some(now)
}

/// `QCalc`'s window limits: at most half the monitor's width and two thirds
/// of its height on a landscape screen (two thirds × one third on a portrait
/// one), never below the minimum and never beyond the screen. The largest
/// logical size, or None before the window has a monitor.
pub fn size_limits(window: &slint::Window, min: (f64, f64)) -> Option<(f32, f32)> {
    Some(limits_on(&crate::native::current_monitor(window)?, min))
}

/// The same before the window shows. Its monitor is not known yet, so the
/// largest limits of all: right with one monitor, and never too small for the
/// one it opens on. `None` where the monitors are not known yet either (winit).
pub fn size_limits_before_show(window: &slint::Window, min: (f64, f64)) -> Option<(f32, f32)> {
    let (all, _) = crate::native::monitors(window);
    all.iter()
        .map(|m| limits_on(m, min))
        .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
}

fn limits_on(m: &crate::native::Monitor, min: (f64, f64)) -> (f32, f32) {
    let (w, h) = (f64::from(m.width) / m.scale, f64::from(m.height) / m.scale);
    let (max_w, max_h) = if w > h {
        (w / 2.0, h * 2.0 / 3.0)
    } else {
        (w * 2.0 / 3.0, h / 3.0)
    };
    let (min_w, min_h) = (min.0.min(w), min.1.min(h));
    (
        to_f32(max_w.min(w).max(min_w)),
        to_f32(max_h.min(h).max(min_h)),
    )
}

/// Before the platform window exists (before `show`), a place handed to
/// Slint becomes the window's place at creation, so it opens there and does
/// not first appear where the system puts new windows and then jump
/// (Windows). Monitors are not known yet: the ones last seen are used, and
/// the caller moves the window once more after it shows, a no-op when the
/// place was right.
fn place_before_show(
    window: &slint::Window,
    pos: Option<(i32, i32)>,
    monitor: Option<(&str, (f64, f64))>,
) -> bool {
    if crate::native::exists(window) {
        return false;
    }
    let want = monitor
        .and_then(|(name, (x, y))| {
            SEEN_MONITORS.with(|m| {
                let m = m.borrow();
                let (_, mp, k) = m.iter().find(|(n, _, _)| n == name)?;
                Some((
                    mp.0 + to_int::<i32>((x * k).round()),
                    mp.1 + to_int::<i32>((y * k).round()),
                ))
            })
        })
        .or(pos);
    if let Some((x, y)) = want {
        window.set_position(slint::PhysicalPosition::new(x, y));
    }
    true
}

/// A monitor seen by a shown window: (name, physical top-left, scale).
type SeenMonitor = (String, (i32, i32), f64);

thread_local! {
    static SEEN_MONITORS: std::cell::RefCell<Vec<SeenMonitor>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn remember_monitors(mons: &[crate::native::Monitor]) {
    let seen: Vec<_> = mons
        .iter()
        .filter_map(|m| Some((m.name.clone()?, (m.x, m.y), m.scale)))
        .collect();
    if !seen.is_empty() {
        SEEN_MONITORS.with(|m| *m.borrow_mut() = seen);
    }
}

/// Moves a shown window unless it already stands there (a pixel or two of
/// rounding is no reason to move it again).
fn move_to(window: &slint::Window, x: i32, y: i32) {
    if let Some(p) = crate::native::outer_position(window)
        && (p.0 - x).abs() <= 2
        && (p.1 - y).abs() <= 2
    {
        return;
    }
    crate::native::set_outer_position(window, x, y);
}

/// Put the window back where it was; a place off every screen now is
/// pulled inside the nearest one. Called before `show`, the window opens
/// there (see `place_before_show`).
pub fn restore_position(window: &slint::Window, pos: (i32, i32)) {
    restore_place(window, Some(pos), None);
}

/// The monitor a window is on, by name, and the window's place on it in
/// logical pixels: a place that survives monitors moving around or a
/// different scale on each (MEMO-DESIGN §2).
pub fn monitor_place(window: &slint::Window) -> Option<(String, (f64, f64))> {
    let (list, current) = crate::native::monitors(window);
    let m = list.get(current?)?;
    let name = m.name.clone()?;
    let (x, y) = crate::native::outer_position(window)?;
    Some((
        name,
        (f64::from(x - m.x) / m.scale, f64::from(y - m.y) / m.scale),
    ))
}

/// Put a window back: on its monitor (by name, logical place) when that is
/// there, else at its physical place; and if that is off every screen now,
/// pulled inside the nearest one instead of left out of reach.
/// Called before `show`, the window opens there (see `place_before_show`);
/// call it again once it shows, to check the place against the monitors.
///
/// # Panics
///
/// Never in practice: the `expect` is on a monitor list checked to be non-empty.
pub fn restore_place(
    window: &slint::Window,
    pos: Option<(i32, i32)>,
    monitor: Option<(&str, (f64, f64))>,
) {
    if place_before_show(window, pos, monitor) {
        return;
    }
    let mons = crate::native::monitors(window).0;
    remember_monitors(&mons);
    let want = monitor
        .and_then(|(name, (x, y))| {
            let m = mons.iter().find(|m| m.name.as_deref() == Some(name))?;
            Some((
                m.x + to_int::<i32>((x * m.scale).round()),
                m.y + to_int::<i32>((y * m.scale).round()),
            ))
        })
        .or(pos);
    let Some((x, y)) = want else {
        keep_in_work_area(window);
        return;
    };
    let (ww, wh) = crate::native::outer_size(window);
    let (ww, wh) = (to_int::<i32>(ww), to_int::<i32>(wh));
    let fits = |m: &crate::native::Monitor| {
        x + 40 > m.x
            && x < m.x + to_int::<i32>(m.width) - 40
            && y >= m.y - 10
            && y < m.y + to_int::<i32>(m.height) - 40
    };
    let (x, y) = if mons.is_empty() || mons.iter().any(fits) {
        (x, y)
    } else {
        // The nearest monitor (by its middle), and inside it.
        let m = mons
            .iter()
            .min_by_key(|m| {
                let (cx, cy) = (
                    m.x + to_int::<i32>(m.width) / 2,
                    m.y + to_int::<i32>(m.height) / 2,
                );
                (i64::from(cx - x)).pow(2) + (i64::from(cy - y)).pow(2)
            })
            .expect("not empty");
        (
            x.clamp(m.x, (m.x + to_int::<i32>(m.width) - ww).max(m.x)),
            y.clamp(m.y, (m.y + to_int::<i32>(m.height) - wh).max(m.y)),
        )
    };
    move_to(window, x, y);
    // Saved while maximized (0.4.7 and before): the title bar's top is off.
    if hangs_over_top((x, y), &crate::native::work_areas(window)) {
        keep_in_work_area(window);
    }
}

/// A place a frame's width above a work area, as Windows gives a maximized
/// window (-8, -8; more at a larger scale).
fn hangs_over_top((x, y): (i32, i32), areas: &[(i32, i32, u32, u32)]) -> bool {
    areas.iter().any(|&(ax, ay, w, _)| {
        (ay - 20..ay).contains(&y) && x + 40 > ax && x < ax + to_int::<i32>(w) - 40
    })
}

/// The first window has no saved place. Windows puts it a little lower and
/// further right each time, whatever its height, so its foot can end under
/// the taskbar: move it inside the work area, and make it lower when it is
/// taller than that. Call it once the window shows. Elsewhere the window
/// manager does this.
#[cfg(windows)]
pub fn keep_in_work_area(window: &slint::Window) {
    let Some((x, y)) = crate::native::outer_position(window) else {
        return;
    };
    let (width, height) = crate::native::outer_size(window);
    let (place, fit) = inside((x, y, width, height), &crate::native::work_areas(window));
    if fit < height {
        let scale = window.scale_factor();
        let size = window.size().to_logical(scale);
        window.set_size(slint::LogicalSize::new(
            size.width,
            size.height - to_f32(height - fit) / scale,
        ));
    }
    move_to(window, place.0, place.1);
}

/// The window manager places the first window here.
#[cfg(not(windows))]
pub fn keep_in_work_area(_window: &slint::Window) {}

/// [`keep_in_work_area`] now and twice more within a second: a first window
/// may not have its place or its full size yet when it is asked at once, and
/// what is missed is saved as its place. Not again once the user moved it.
pub fn settle_in_work_area<T: slint::ComponentHandle + 'static>(ui: &T) {
    keep_in_work_area(ui.window());
    let seen = std::rc::Rc::new(std::cell::Cell::new(crate::native::outer_position(
        ui.window(),
    )));
    for ms in [270, 970] {
        let (weak, seen) = (ui.as_weak(), seen.clone());
        slint::Timer::single_shot(std::time::Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            let at = crate::native::outer_position(ui.window());
            let moved = seen.get().is_some() && seen.get() != at;
            if !moved && normal_geometry(ui.window()).is_some() {
                keep_in_work_area(ui.window());
                seen.set(crate::native::outer_position(ui.window()));
            }
        });
    }
}

/// Where a window (x, y, width, height) goes to be inside the work area it
/// is mostly on, and its height there.
#[cfg(any(windows, test))]
fn inside(
    (x, y, width, height): (i32, i32, u32, u32),
    areas: &[(i32, i32, u32, u32)],
) -> ((i32, i32), u32) {
    let (wide, tall) = (to_int::<i32>(width), to_int::<i32>(height));
    let shared = |area: &&(i32, i32, u32, u32)| {
        let over = |start: i32, len: i32, from: i32, span: u32| {
            i64::from(((start + len).min(from + to_int::<i32>(span)) - start.max(from)).max(0))
        };
        over(x, wide, area.0, area.2) * over(y, tall, area.1, area.3)
    };
    let Some(area) = areas.iter().max_by_key(shared) else {
        return ((x, y), height);
    };
    let fit = height.min(area.3);
    let right = (area.0 + to_int::<i32>(area.2) - wide).max(area.0);
    let foot = area.1 + to_int::<i32>(area.3 - fit);
    ((x.clamp(area.0, right), y.clamp(area.1, foot)), fit)
}

/// Windows holds the app in its own modal loop while the user drags the
/// window's edge, and Slint's clock stops there, so transitions (narrow ↔
/// wide) froze until the drag ended. A window subclass starts a 16 ms timer
/// when the drag starts; each tick advances Slint's timers and animations
/// and asks for a redraw, which winit renders from `WM_PAINT` inside the loop.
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

    unsafe extern "system" fn proc_(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        _data: usize,
    ) -> isize {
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
    held: Modifiers,
    /// What this has told Slint is pressed.
    sent: Modifiers,
}

/// Which of the three modifiers are down.
#[derive(Clone, Copy, Default)]
struct Modifiers {
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl OsModifiers {
    pub fn handle(&mut self, w: &slint::Window, ev: &slint::winit_030::winit::event::WindowEvent) {
        use slint::platform::{Key, WindowEvent as SE};
        use slint::winit_030::winit::event::{ElementState, WindowEvent};
        use slint::winit_030::winit::keyboard::{Key as WK, NamedKey};
        // Before a key or a press of the pointer (Ctrl+click picks several,
        // Ctrl+wheel zooms): the modifiers the system holds are pressed for
        // Slint too.
        let press = |me: &mut Self| {
            for (on, sent, key) in [
                (me.held.ctrl, &mut me.sent.ctrl, Key::Control),
                (me.held.alt, &mut me.sent.alt, Key::Alt),
                (me.held.shift, &mut me.sent.shift, Key::Shift),
            ] {
                if on && !*sent {
                    *sent = true;
                    w.dispatch_event(SE::KeyPressed { text: key.into() });
                }
            }
        };
        match ev {
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                (self.held.ctrl, self.held.alt) = if cfg!(target_os = "macos") {
                    (s.super_key(), s.alt_key())
                } else {
                    (s.control_key(), s.alt_key())
                };
                self.held.shift = s.shift_key();
                if !self.held.shift && self.sent.shift {
                    self.sent.shift = false;
                    w.dispatch_event(SE::KeyReleased {
                        text: Key::Shift.into(),
                    });
                }
                if !self.held.ctrl && self.sent.ctrl {
                    self.sent.ctrl = false;
                    w.dispatch_event(SE::KeyReleased {
                        text: Key::Control.into(),
                    });
                }
                if !self.held.alt && self.sent.alt {
                    self.sent.alt = false;
                    w.dispatch_event(SE::KeyReleased {
                        text: Key::Alt.into(),
                    });
                }
            }
            // Before a key that is not a modifier.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !matches!(
                        event.logical_key,
                        WK::Named(
                            NamedKey::Control | NamedKey::Alt | NamedKey::Shift | NamedKey::Super
                        )
                    ) =>
            {
                press(self);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
            | WindowEvent::MouseWheel { .. } => press(self),
            WindowEvent::Focused(false) => {
                self.held.ctrl = false;
                self.held.alt = false;
                self.held.shift = false;
                self.sent.ctrl = false;
                self.sent.alt = false;
                self.sent.shift = false;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hangs_over_top, inside};

    #[test]
    fn a_place_saved_while_maximized_is_told_apart() {
        let areas = [(0, 0, 1280, 752), (1280, 40, 1920, 1040)];
        assert!(hangs_over_top((-8, -8), &areas));
        assert!(hangs_over_top((1272, 32), &areas));
        for own in [(0, 0), (-30, 100), (1300, 40), (1300, 10), (5000, -8)] {
            assert!(!hangs_over_top(own, &areas), "{own:?}");
        }
    }

    #[test]
    fn a_first_window_ends_inside_the_work_area() {
        let one = [(0, 0, 1280, 752)];
        // Low: up. Taller than the area: lower. Inside: as it is.
        assert_eq!(inside((157, 157, 400, 740), &one), ((157, 12), 740));
        assert_eq!(inside((157, 157, 400, 800), &one), ((157, 0), 752));
        assert_eq!(inside((10, 5, 400, 600), &one), ((10, 5), 600));
        // The monitor it is mostly on, left of the first too.
        let two = [(0, 0, 1280, 752), (-1920, 0, 1920, 1040)];
        assert_eq!(inside((-500, 600, 400, 740), &two), ((-500, 300), 740));
        assert_eq!(inside((5, 5, 400, 740), &[]), ((5, 5), 740));
    }
}
