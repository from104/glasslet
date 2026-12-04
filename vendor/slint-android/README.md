# Slint for the Android builds, patched for Glasslet

`i-slint-common`, `i-slint-core` and `i-slint-compiler` 1.20.0 from the
upstream Android accessibility series (fidderr/slint 4cffa749dc, pinned by
the `mobile/*` crates), normalized by `cargo vendor`, used through
`[patch."https://github.com/fidderr/slint"]` in each `mobile/*/rust/Cargo.toml`.
Search "Glasslet patch":

- The same `StyledText` `byte-offset-at` and `raw_text()` as `vendor/slint`
  (1.19.1, the desktop's).
- Generated `show()` makes the component its window's component again:
  Android has one window adapter for all, so the last component made owned
  the screen and an earlier one could not come back (Memo's windows).

Drop this folder when upstream Slint has these and the a11y series is merged.
