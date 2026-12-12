# Slint 1.19.1, patched for Glasslet

`i-slint-common`, `i-slint-core` and `i-slint-compiler` 1.19.1 from crates.io, used through `[patch.crates-io]` in the workspace `Cargo.toml`. Search "Glasslet patch" for the changes:

- `StyledText` gets `function byte-offset-at(x: length, y: length) -> int`: the offset, in the text without markup, of the letter boundary under a point. Memo uses it to select rendered text across lines and to put the cursor where a press was (`docs/MEMO-RENDER-ANALYSIS.md`).
- Rust `StyledText::raw_text()`: that text without markup.

Drop this folder when upstream Slint has the same.

## `i-slint-backend-qt` (Linux Qt prototype, memo feature `qt`)

1.19.1 from crates.io, for the Qt backend experiment (Qt input method modules instead of XIM; see docs/QT-BACKEND.md). Search "Glasslet patch":

- Changing `always-on-top` (or `no-frame`) on a shown window no longer hides it and makes a new X11 window: the flags go to the window's `QWindow`, which updates its hints in place.
- The system's Control / Alt / Shift state (a latched sticky key) reaches Slint before a key, a mouse press or a wheel turn, and is released when the system drops it. The same idea as `glasslet_shell::window::OsModifiers` for winit.
- `resize-border-width` works on a frameless window, as with winit: a left press on the border starts the system resize (`QWindow::startSystemResize`), and the pointer shows the resize cursor there. Without it no Glasslet window could be resized with the mouse on Linux (기현님, 2026-12-08).
- `position` / `set_position` in physical pixels at any scale (Qt places in device-independent pixels; at scale 2 windows went twice too far).
- A mouse press first commits the input method's composition (`QInputMethod::commit`), as Qt widgets do on a focus change. A press that moves the focus to another text field of the same window (a board's memo frames) would else lose the composing syllable or carry it into the other field: Slint clears its focus item before the focus-out, so a later commit has nowhere to land.
- Text of 64 physical pixels or more (drawn as a path, the upstream work-around for slint#10568) is filled with no pen. Upstream set only the brush, so the pen left from the previous text stroked each glyph's outline: Calc's LCD digits had white or black rims at desktop scale 2.5 (2026-12-12).
- Accessibility: an item hidden by `visible: false` (or clipped away) has the AT-SPI state "invisible", so a screen reader does not read closed pop-ups and menus. The AccessKit backends (winit, Android) already mark such nodes hidden.
- Accessibility: the first time a screen reader builds the window's tree (`childCount`), the item that already has the keyboard focus is reported (`Slint_accessible_window_refocus`). Upstream reports focus only when it changes, so a focus set before the reader connected was never announced, and `accessible-delegate-focus` (a list's cursor row) did not follow.
- Accessibility: an item with `accessible-live-region` sends an AT-SPI announcement (`QAccessibleAnnouncementEvent`, Qt 6.8 and later) when its label changes. Upstream ignored live regions on Qt, so a result or a toast was never spoken.
- A `glasslet` module (`i_slint_backend_qt::glasslet`): window-event hook (focus, moved, resized, pointer, right press/release), native window id, screens (with their work area), always-on-top in place, system move, activate. `glasslet_shell::native` is its only user.
