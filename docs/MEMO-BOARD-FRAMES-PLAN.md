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

## Status (2026-12-08)
All seven steps are done: 6b7c941 (1), a4701a5 (2), 97349ca (3), dc41be3 (5), f8970a6 (6), c20586c (7). Step 4 needed no change: a memo's menus were already drawn inside its body; only the board's own menus are `MenuWindow`s.

Checked on Xvfb + KWin inside `tools/iso/iso.sh` (Qt backend, no input method): the board is one X11 window with its memos drawn in it; frames move, pull to each other and the board's inside (0 and 10 px), resize from their edges, and keep their place in `board.json`; typing in each frame saves to its file; right press opens the frame's glass menu; dragged up over the anchor a frame comes out as a desktop memo where it stood, and a desktop memo dropped on the anchor glides in as a frame; a new memo on the board opens as a frame with the keys; a pinned frame stays above a focused one; × hides a frame (the header counts it); a smaller board keeps its frames inside; light and dark both look right; key navigation lights only the frame that had the keys.

Not checked:
- Korean composition while clicking from one frame to another (step 6). No input method may run in a test session. To check: compose a syllable in one board memo, click another memo on the board, keep typing. The syllable should stay in the first memo.
- Windows (winit): it builds and passes clippy, but nothing ran there. Its IME on a frame switch is untested too.
- A board header button that takes the keys leaves the last frame lit (cosmetic; autosave still keeps its text).
- Search next-hit raise, deleting a frame from its menu, and the auto view (source while focused) when the board window itself loses focus.

agy review (2026-12-08), fixed: a hidden frame keeps its row aside until its memo window goes (a save after hiding read an empty memo); a frame moved to another open board leaves the first; a command sent to a frame before it exists is sent again when it is made; a pending resize save is kept before another frame's or before frames are put back; a frame brought forward gets the keys.
