# Memo board: a small desktop

> **2026-12-01 evening, 기현님:** the board is not a basket of cards but a
> **sub-desktop**. This section replaces the card board below (kept as
> history; cards, zoom and card picking are gone).

## The model

- **One place.** A memo lives in exactly one place: the desktop (the data
  folder's top) or one board (a sub-folder). The file's folder *is* the
  place; nothing is shown in two places at once.
- **Same window.** On a board a memo is the same memo window as on the
  desktop (same look, band, menus, keys), only kept inside the board: it
  cannot be dragged out, it moves with the board, it hides and comes back
  with the board, and it stays just above the board (X11
  `WM_TRANSIENT_FOR`, Windows owner window: `glasslet_shell::window::keep_above`).
- **Places are relative.** A board memo's place and size are kept in the
  board's `board.json` card (`x y w h`, logical pixels from the board's
  inner top left), so the board can move or open on another monitor. A
  desktop memo keeps its screen place in `settings.json` as before.
- **Shown or hidden.** `settings.json` memo `state` is `float` (shown in its
  place) or `hidden` (×). The old `board` state (card only) reads as shown.
- **A window per board, opened from the list only** (기현님, 12-02). Every
  board can be open at once, each in its own window (`BoardWin`, keyed by an
  id that survives a rename); a board window is that one board, with no way
  to another from it. A board opens from the memo list (its heading); one
  already open comes to the front. Each board keeps its own window place,
  opacity, always on top and open state in `settings.json` `boards`
  (the old single `board` entry becomes its folder's). A memo moved to a
  board that is not open goes with that board (a toast says where). The open
  boards come back at the next start.
- **The list** groups memos by place, the desktop first, then each board
  (empty ones too); a board's heading opens that board, the ▾ before it
  folds the group (kept in `settings.json` `list.folded`).
- **Drag in and out** (기현님, 12-02). While a memo window is dragged near
  the open board, an anchor shows in the middle of the board's header (no
  memo can lie over the header): "drop here to put it on this board" for a
  desktop memo, "drop here to take it out" for one of the board's memos
  (they stop at the board's top, so the zone reaches a little below the
  header). Over it the anchor grows and lights up. Let go there and the memo
  glides (a fifth of a second, eased; at once with animation off): into the
  top of the board, then it is a board memo; or out above the board (beside
  it when the board is at the top of the screen), then it is a desktop memo.
  The drag's end comes from `MoveHandle::move-end`. A desktop memo's drag is
  handed to the window manager only after eight unmoved reads (was three: a
  fast drag lost its drop). Seen with a real pointer on KWin.
- **A pin on a board holds on that board only** (기현님, 12-02). A board
  memo's "always on top" keeps it above that board's other memos, never
  above other apps: its window level stays normal and it is restacked
  (`glasslet_shell::window::raise`, no focus taken) whenever the board or
  one of its memos gets the focus. Moved to the desktop, the pin is a real
  always-on-top again. Seen on KWin: the pinned memo stays above a focused
  board memo; a desktop memo raised goes above it.
- **Kept inside, also at the edge.** The app moves a board memo itself and
  never hands the drag to the window manager: pushed against the board's
  edge the window stands still, which the old "the window manager ignores
  us" guess took for a refusal, so it handed over and the memo got out
  (기현님, 12-02; seen with a real pointer on KWin before and after).
- **Search on a board** lights the matching memo windows (glow); Enter
  brings the next to the front. The chip for other boards stays.
- **Native Wayland** (no window places): the memos still belong to their
  board (shown and hidden with it) but the system places them.
- **Migration.** Old `board` and `float` states of board memos become shown
  board memos at their card's place (clamped inside). Zoom and pan stay in
  `board.json` untouched and unused.

### Checked (2026-12-01, KWin X11 on a headless Xwayland)

Seen: board memos open in the board at their place and only there (the
desktop shows only desktop memos); they follow a board moved by the window
manager; a memo moved past the board's edge by the window manager comes back
inside and its place is saved; activating the board brings its memos up with
it, other windows can go between only above the board's group; minimising
the board minimises its memos and restoring brings them back; closing the
board hides them and the board (with them) comes back at the next start;
F2 renames the board in place (folder, settings and open windows follow);
+ makes a memo on the board at a free place; the list shows the desktop and
each board as groups and a board's heading opens it.

Found on the way: `WM_TRANSIENT_FOR` set over a connection dropped right
after the request was lost on KWin; the request is now waited for.

Not seen: the app's own drag of a memo inside the board (xdotool drags did
not move any Glasslet window here, desktop memos included; the clamp is unit
tested), GNOME (mutter) and Windows, native Wayland.

# Before: a big memo window (2026-12-01 morning)

The board (one folder's memos as cards) is treated as a big memo window:
whatever a memo window can do to itself, the board can do too. This note
records what that means and where each piece lives.

## Parity with a memo window

| Memo window | Board | Stored |
|---|---|---|
| Colour (6 tints) on the palette button | The same 6 tints, same `ColourBar` (the cork is gone; old boards show autumn) | `board.json` `bg` (travels with the folder) |
| Glass opacity 50–100 % | Same slider | `settings.json` `board.alpha` (this machine) |
| Always on top (pin) | Pin button in the header | `settings.json` `board.onTop` |
| Right press menu | Card menu, empty-cork menu (now with Select all, Color and opacity) | — |
| F1, Esc, Alt+D | Same | — |

- `bg` was already in `board.json` (MEMO-DESIGN §2, always `"cork"`). It now
  takes a tint name. The cork choice is gone (기현님, 2026-12-01): `"cork"`,
  a missing `bg` and a value this version does not know all show autumn, the
  cork's old glass. An unknown value is kept in the file as written, so a
  later background type does not break older builds.
- The window's glass takes the board's tint. The board surface is the tint
  one shade deeper than its cards (they lie on it): on dark glass the tint's
  `top/bottom` darkened, on light glass its sticky-note `note` darkened.
- `ColourBar` (`glasslet-memo/ui/parts.slint`) is the memo window's glass bar
  moved out, not a copy; the memo window uses it too. It is still separate
  from Calc's `GlassBar` (a tint list submenu), as UI-AUDIT-2026-11-30 notes.
- One pop-up at a time: `close-popups()` closes the ▾/card menu and the
  colour bar; Esc, a press outside, focus loss (the OS-modifier hook) and
  every header button go through it.

## Picking several cards

As in the list (UI-CHECKLIST §2):

- Click picks a card alone; Ctrl+click toggles; Shift+click adds; a click on
  bare cork clears. Ctrl+A picks all; Esc closes a pop-up first, then unpicks.
- Dragging a picked card moves every pick (the others follow live, saved
  once on release).
- Right press on an unpicked card picks it alone; on a pick, the menu acts on
  all: open, move to the desktop, next tint (all take the pressed card's next
  tint), select all, clear, delete. Delete is one toast and one Undo.
- Keys (never while the search field has the keys): ← → ↑ ↓ move the current
  card to the nearest one that way and fly there, Enter opens the picks (or
  the current card), Space picks or unpicks the current card, Delete deletes,
  Ctrl+Z undoes.

## Sticky keys and the pointer

`glasslet_shell::window::OsModifiers` passed a latched Ctrl/Alt to Slint
only before a key. A pointer press lost them, so with the desktop's sticky
keys Ctrl+click, Shift+click and Ctrl+wheel did nothing. It now passes Ctrl,
Alt and Shift before a pointer press and a wheel turn too (every app that
wires the hook gets it). Checked headless: a modifier held by a live virtual
keyboard (`wtype -M ctrl -s 1500 -m ctrl &`, then a `vp` click) picked a
second card with this build and not with the one before.

Note for headless tests: a `wtype -M ctrl` in its own call ends with the
call (the virtual keyboard goes), so keep the modifier in a background
`wtype` that sleeps (`-s`) while the pointer clicks.

## Self-audit (UI-CHECKLIST, 2026-12-01, headless sway)

✓ seen working, ✗ missing, n/a, ? not checked here.

| Screen / pop-up | Leave (Esc, outside, re-press, focus loss) | Right press | Keyboard | Light + dark | Korean + English |
|---|---|---|---|---|---|
| Board window | ✓ × and – (unchanged) | ✓ card, picks, empty cork | ✓ arrows, Enter, Space, Ctrl+A, Delete, Ctrl+Z, Esc, F1, Alt+D | ✓ | ✓ |
| Colour bar | ✓ Esc, ✓ outside, ✓ re-press, ? focus loss (wired through `close-popups`) | n/a | ? swatches and slider have `KeyFocus`, Tab into them not tried | ✓ | ✓ |
| ▾ board menu | ✓ (unchanged), switching boards re-applies the colour ✓ | n/a | ✗ no keys (UI-AUDIT row 2, shared `PopupMenu`) | ✓ | ✓ |
| Card menu (one / picks) | ✓ outside | ✓ | ✗ same shared `PopupMenu` | ✓ | ✓ |
| Empty-cork menu | ✓ outside | ✓ | ✗ same | ✓ | ✓ |
| Toast (delete) | ✓ Undo, Ctrl+Z on the board | n/a | ✓ Ctrl+Z | ✓ dark | ✓ |

Also seen: Delete and arrows do nothing under an open pop-up; opacity saved
(`board.alpha`) and restored after a restart with the board, its folder and
its colour; Ctrl+click and Shift+click, Ctrl+wheel with the modifier held only
as system state; picks follow a dragged card; list Ctrl+click and typing in a
memo window still work with the changed `OsModifiers`.

Not seen headless: always on top's real effect and its restore after a
restart (the pin lights and `onTop` is saved), the desktop's real sticky
keys, F1 while the board is on top (help opens in the list, which the board
then covers).

Found and fixed on the way: the board's `settle` and `land` timers were
declared not running and only `restart()`ed, which does nothing on a timer
never started (Slint). So wheel pan and zoom were never saved, and after the
first search fly-to every pan kept animating. They are started now.

## Not done

- Shift+click takes no range (cards have no order); it adds.
- No rubber-band (lasso) pick: a drag on the cork pans.
- Calc does not wire `OsModifiers` yet (CLAUDE.md).
- Menus (`PopupMenu`) have no keys yet, and moving, sizing and switching
  boards have no keyboard path (UI-AUDIT-2026-11-30 row 2).
- A card in the board's own colour sits on the same hue: the board is a
  deep shade of it (dark) or a darker paper (light), so the card still shows,
  but less than other colours.

## 2026-12-02: sizes, drop zone, hidden memos, menus (기현님)

- A board memo resizes in the app (`ResizeEdges` in glasslet-ui,
  `drag::resize_within` / `resize_rect` in glasslet-shell): its window has no
  window-manager resize border while on a board, so no edge can leave the
  board. A board made smaller crops larger memos to it. Board min height
  340 px (a memo at its least size fits under the header).
- The resize keeps the edges that do not move where the drag found them
  (`Mover::resize_within`): KWin applies place and size apart, and reading
  the rectangle between the two let the bottom creep on a top-edge drag.
- The drop zone is the memo's title row over the board's header row
  (`over_anchor`), not 72 px below the header.
- Hidden memos: the header shows an eye and their number; its menu lists
  them (title and next line; "Show all" for two or more).
- The board's menus (right press on the board, hidden memos) open in their
  own small window (`MenuWindow`), kept above the board (keep_above) and over
  its memo windows. It takes the keys; another window taking them closes it.
  A new window reports a focus loss before its first focus, so only a loss
  after the menu has had the keys counts (read at the event, not later).
  It fades in and out (150 ms); the window hides after the fade.
- Checked on KWin X11 headless with a real pointer: edges and corners stop at
  the board (top edge keeps the bottom), least size holds, out/in through the
  anchor and resizing a memo just put in, menu toggle, Esc, arrows + Enter,
  press elsewhere, light and dark, the scroll bar in rendered and source
  view, the hidden-count tooltip in Korean.
- Not checked: Windows (owner window, focus and the drop zone there), GNOME
  stacking of the menu window, a pinned memo under the menu.
- Still drawn inside the board, so a memo can cover them: the colour bar and
  the toasts.

## 2026-12-10: deleting a board (기현님)

기현님: there was no way to delete a board. A big delete asks twice; an
empty board asks once.

- **Where.** The board's own menu (a right press on the bare board:
  "Delete board", red, last), a right press on a board's heading in the
  list, a phone's long press on a board row, and the CLI
  (`glasslet-cli memo board delete BOARD [--yes]`, `memo board list`).
- **Asking.** A board with memos: first "Delete the board “X”?" with how
  many memos and sub-boards it holds, then, after the first dialog has
  gone (300 ms, so the second reads as new), "Really delete N memos?".
  Both start on No. An empty board: one question. The question shows in
  the window that asked (the board window has its own ConfirmDialog).
  ConfirmDialog ignores key repeats, so a held Enter or y cannot pass both.
  The CLI's second question is `--yes` (exit 3 without it, nothing moved);
  an empty board needs none.
- **What happens.** `Store::trash_board` (memo-core): every memo of the
  board and its sub-boards goes to the trash at its path
  (`.glasslet/trash/<board>/…`, so Restore puts it back in its board),
  the boards' `board.json` goes, then each folder that is now empty. A
  folder that holds other files (images, anything that is not a memo)
  stays with only those, and a toast says so. The data folder itself ("")
  is not a board and cannot be deleted, so there is always somewhere to
  keep memos.
- **Undo.** The toast's Undo (`Store::untrash_board`) brings back the
  folders (empty sub-boards too), each layout (colour, places) and the
  memos. Later, single memos come back from the trash as before.
- **Windows.** Open memos of the board are saved and closed, its board
  windows (and sub-boards') close, the list shows (so the Undo toast is
  seen); its settings (window place, folds) are forgotten. A phone in the
  board's sub-list goes back to the top list.
- **Drive sync.** Nothing new: the next sync sees the memos gone (each a
  tombstone; other PCs move theirs to their trash) and the folder gone (a
  folder tombstone; other PCs remove it once empty). Tested with the fake
  Drive (`a_deleted_board_goes_on_every_pc`): the board does not come
  back from its `board.json`, and Undo after the sync brings it back
  everywhere. A board holding half or more of all memos trips the sync's
  "would delete N of M" stop; the user confirms it there, as before.
- 미확인: a real Drive account, a phone (Android build checked, not run).
