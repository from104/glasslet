# Slint Qt backend on Linux (2026-12-03)

**Status:** 기현님 decided (2026-12-03) to move Linux fully to the Qt backend. Done on branch
`claude/project-thread-77p0yz`: every app (Calc, Memo, Clock, Day, Todo) builds Slint's Qt
backend on Linux by default and picks it first (`glasslet_shell::window::select_renderer`);
winit stays for Windows and as Linux's fallback. Apps call only `glasslet_shell::native`
(window events, X11 id, place, monitors, always on top, focus, system move) and never winit
or Qt directly. Left: Flatpak/Snap (below), dropping winit from Linux. UNIM's two fixes are in (see the table).

The prototype findings follow.

Why: on GNOME Wayland, Glasslet runs on X11 (XWayland) and gets Korean input through XIM.
UNIM's XIM front end corrects typos by sending BackSpace through XTest, and on GNOME that
opens the remote-desktop portal and takes the focus. Qt apps get input through a Qt input
method module (`QT_IM_MODULE=unim`, UNIM's `libunim.so`), which talks to `unim-daemon` over
D-Bus and replaces text in place. Windows keeps winit.

Branch `claude/project-thread-77p0yz` (clone `~/work/glasslet-qt`): memo feature `qt`
(`cargo build -p glasslet-memo --features qt`, run with `SLINT_BACKEND=qt`), vendored
`i-slint-backend-qt` with two patches (vendor/slint/README.md), `examples/qtprobe.rs`.

## Checked (isolated: private D-Bus, own unim-daemon, headless sway + Xwayland, KWin X11)

| What | Result |
|---|---|
| Korean composition in a memo | works (3-bul, BackSpace in composition) |
| UNIM auto typo fix (English keys → 한글) | text replaced in place, at the end and mid-line with Hangul on both sides; goes through `QInputMethodEvent` replacement, no XIM, no XTest. The GNOME portal popup itself is **not** checked on a live session |
| `QT_IM_MODULES="wayland;unim"` (the session's value) on xcb | picks unim |
| Glass: frameless, translucent, rounded corners | works (Qt sets `WA_TranslucentBackground`) |
| `slint::Window::set_position` / `position` | works on X11 |
| always-on-top changed at run time | **Qt backend bug**: the window vanished and got a new X11 id. Patched: same window, `_NET_WM_STATE_ABOVE` set and cleared |
| Sticky keys (latched Ctrl) | Qt backend ignores `QKeyEvent::modifiers()`, same gap as winit. Patched: latched Ctrl + a reaches Slint as Ctrl+A (A/B checked on the probe); in a memo, latched Ctrl + e switches the view, with the installed UNIM plugin in English mode |
| Ctrl+key while a syllable is composing | Fixed in UNIM 0.5.0 (Linux): it commits the syllable and passes the key on, as usual Korean IMEs do. Before 0.5.0 UNIM reported the key consumed and the shortcut was lost (latched Ctrl+E in a memo with ㅇ composing) |
| Keys with no text field focused | **UNIM bug**: its Qt plugin filters every key, even when no text input has focus, so FocusScope keys (shortcuts, Calc keys) went into the composition. One line in `filterEvent` (`if (!inputMethodAccepted()) return false;`) fixes it, with no Slint change (A/B: a Slint `ImEnabled` patch was not needed and was dropped); checked with a scratch build of the plugin, memo typing and typo fix still work with it. Fixed in UNIM by from104/unim#49 (merged to develop 2026-12-19, not in a tagged release as of 0.5.1); until a release carries it, Calc keys go into the composition in Korean mode with a released UNIM |
| Scale on GNOME (Xft.dpi 240) | Qt takes 2.5, as winit did: 1.25× too big. `QT_SCALE_FACTOR=0.8` gives the right size; `choose_display_server` can set it the way it sets `WINIT_X11_SCALE_FACTOR` |
| Release size, memo | winit only 15.73 MB → winit + Qt 15.93 MB (+0.2 MB). Qt 6 itself is a system library (Core, Gui, Widgets, DBus) |

## Ported (was winit-only)

`glasslet_shell::native` + the vendored backend's `glasslet` module replace every
`with_winit_window` / `on_winit_window_event` call. Checked on KWin X11 (isolated): Memo drag,
place restore after restart, pin in place, glass right-click menu, Korean input; Calc typing,
drag, pin; Clock, Day, Todo open and draw. Not checked: board keep-above (same XID path as
winit), Day/Todo interactions, multi-monitor, a live GNOME or KDE session.

Release sizes with Qt + winit on Linux: Calc 15.83, Memo 15.42, Clock 16.02, Day 16.34,
Todo 15.25 MB. Build needs `qt6-base-dev` and `qmake6` (CI and release jobs updated).

## Before the port (kept for the record)

`with_winit_window` / `on_winit_window_event` return nothing on the Qt backend:

| crate | `with_winit_window` | event hooks |
|---|---|---|
| glasslet-shell (drag, places, monitors, raise, keep-above, KDE blur) | 13 | — |
| memo | 8 | 4 |
| calc | 5 | 1 |
| clock | 8 | 1 |
| day | 5 | 1 |
| todo | 0 | 0 |

So on Qt: window drag and in-board resize, place restore by monitor, board keep-above
(transient-for), raise, minimise, the glass right-click menu, focus tracking (faint band,
rename on blur). The Qt backend gives no native window handle (`window_handle_06` is not
implemented), so the x11rb helpers have no XID. Needed: a fourth backend patch (XID +
a small event hook for focus / right press), then the shell helpers rewritten on XID +
x11rb (`_NET_WM_MOVERESIZE`, `WM_TRANSIENT_FOR`, `_NET_WM_STATE`) and Slint's own window API.

Not checked: render-view click-at-letter / cross-line select (the Qt backend lays text out
with parley too, so `byte-offset-at` should hold), animation smoothness of the QPainter
renderer, KDE live session, GNOME live session.

## Packaging

- deb / rpm / Arch: depend on Qt 6 (Core, Gui, Widgets, DBus). UNIM's own `unim-im-qt` package
  already depends on them (checked on gofu, unim 0.4.5), but it is a separate package.
- Flatpak (built and run, 2026-12-03): runtime `org.kde.Platform` 6.10, UNIM's qt6 module built
  in the manifest from from104/unim d8dca28 with `packaging/flatpak/unim-qt6-input-method-accepted.patch`
  (same change as from104/unim#49; drop it once a UNIM release carries that PR), `--talk-name=org.atit.unim(.*)`. Checked with `flatpak build`
  on the bundle in an isolated session: with `QT_IM_MODULE=` (UNIM's global override) and the
  host's `QT_IM_MODULES="wayland;unim"`, Qt picks unim; typo fix English → 한글 and Korean typing
  land in a memo; Calc keys in Korean mode reach Calc. Bundle 19 MB; the KDE runtime is ~1.1 GB
  on a machine that does not have it.
- Snap: the same question with the KDE neon 6 extension.
