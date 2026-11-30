# Slint 1.19.1, patched for Glasslet

`i-slint-common`, `i-slint-core` and `i-slint-compiler` 1.19.1 from crates.io, used through `[patch.crates-io]` in the workspace `Cargo.toml`. Search "Glasslet patch" for the changes:

- `StyledText` gets `function byte-offset-at(x: length, y: length) -> int`: the offset, in the text without markup, of the letter boundary under a point. Memo uses it to select rendered text across lines and to put the cursor where a press was (`docs/MEMO-RENDER-ANALYSIS.md`).
- Rust `StyledText::raw_text()`: that text without markup.

Drop this folder when upstream Slint has the same.
