# Slint for the Android builds, patched for Glasslet

`i-slint-common`, `i-slint-core`, `i-slint-compiler` and
`i-slint-backend-android-activity` 1.20.0 from the
upstream Android accessibility series (fidderr/slint 4cffa749dc, pinned by
the `mobile/*` crates), normalized by `cargo vendor`, used through
`[patch."https://github.com/fidderr/slint"]` in each `mobile/*/rust/Cargo.toml`.
Search "Glasslet patch":

- The same `StyledText` `byte-offset-at` and `raw_text()` as `vendor/slint`
  (1.19.1, the desktop's).
- Generated `show()` makes the component its window's component again:
  Android has one window adapter for all, so the last component made owned
  the screen and an earlier one could not come back (Memo's windows).
- `WindowInner::set_component` asks the adapter to rebuild its accessibility
  tree for the new component (else AccessKit panicked on the old focus), and
  first takes the focus away properly, so the old screen's keyboard and text
  handles go too.

- Generated `hide()` hides the window only for the component on screen.
- `set_component` closes pop-ups before dropping the focus (and tells the
  adapter), and clears the keyboard room on the new component.
- `window::glasslet_on_deactivated(f)`: `f` runs when the window stops being
  active (Android: the app left the screen), so apps save before a kill.
- The backend's `safeArea()` counts the system's title bar of a floating
  window (`captionBar`) as the top inset (Java helper).

Drop this folder when upstream Slint has these and the a11y series is merged.
