# Board memos as frames inside the board window: plan

기현님 chose the big path of docs/MEMO-BOARD-ONE-WINDOW.md (2026-12-08): a board's memos are drawn inside the board window, so the board is one window in the taskbar and Alt+Tab. Desktop memos stay OS windows. `board.json` does not change.

## What the spike showed (Qt backend, offscreen, 2026-12-08)
A `for m[i] in cards` of frames, each with a `TextInput`:
- `text <=> m.source` (two-way to the model row) is the way. Typing writes the row; Rust's `set_row_data` with a new source shows in the editor at once, and typing goes on (the cursor keeps its byte offset). A plain `text: m.source` breaks at the first key (the user's edit replaces the binding), so Rust's later rewrites (bold, outside change) would not show.
- Changing other fields of the same row (x, z, a seq) while typing keeps the text, cursor and focus. Inserting a row before it keeps focus in the right frame.
- Rust to one frame (focus, select, end of text): a `cmd` + `cmd-seq` field in the row and `changed` on it inside the `for`. `changed` handlers run once per event-loop turn with the latest value, so one row takes one command per turn; different rows are independent. A root-level op + seq loses all but the last op of a turn.
- `ComponentContainer` cannot embed a compiled component (the Rust `ComponentFactory` is deprecated and hidden; generated code ignores the factory context), so each frame has no handle of its own.

## Steps (each builds warning-free on Linux, the Windows check and Android, and is committed)
1. **`MemoBody`.** Move the memo's insides out of `MemoWindow` into `MemoBody inherits Rectangle` (ui/memo.slint). `MemoWindow` keeps only what a window has (title, icon, sizes, resize border, safe area and keyboard room, passed in) and forwards the rest. No behaviour change.
2. **A memo view in Rust.** `main.rs` reaches a memo only through a `MemoUi` type with the same setter, getter and invoke names, and the callbacks become functions taking the memo id. No behaviour change.
3. **Frames.** `BoardWindow` gets `for m in frames: MemoBody { … }` from a `FrameCard` model; `MemoUi::Frame` writes rows; frame callbacks carry the id. Move, resize, raise (z), pin and fold are coordinates; `snap.rs` pulls to the board's inside and the other frames.
4. **In and out.** A desktop memo dropped on the board's anchor becomes a frame (its window closes); a frame dragged past the board's edge becomes a desktop memo at that place. Menus that were `MenuWindow`s open inside the board.
5. **Keys and focus.** One focus per window: shortcuts go to the focused frame; the board's `OsModifiers` hook covers all frames; the auto view (source while focused) follows the frame's focus and the board window's.
6. **IME.** Commit the Qt input method's composition when focus moves between frames (vendored Qt backend, `handle_focus_change`). Check Korean only in an isolated session (`tools/iso/iso.sh`); else ask 기현님.
7. **Remove** the OS-window-on-board paths (keep_above for board memos, anchors' glide of windows, per-memo restore_place on a board).
