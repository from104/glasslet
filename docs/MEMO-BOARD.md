# Memo board: a big memo window

The board (one folder's memos as cards) is treated as a big memo window:
whatever a memo window can do to itself, the board can do too. This note
records what that means and where each piece lives.

## Parity with a memo window

| Memo window | Board | Stored |
|---|---|---|
| Colour (6 tints) on the palette button | Cork + the same 6 tints, same `ColourBar` | `board.json` `bg` (travels with the folder) |
| Glass opacity 50–100 % | Same slider | `settings.json` `board.alpha` (this machine) |
| Always on top (pin) | Pin button in the header | `settings.json` `board.onTop` |
| Right press menu | Card menu, empty-cork menu (now with Select all, Color and opacity) | — |
| F1, Esc, Alt+D | Same | — |

- `bg` was already in `board.json` (MEMO-DESIGN §2, always `"cork"`). It now
  takes `"cork"` or a tint name. A value this version does not know is kept
  in the file and shown as cork, so a later background type does not break
  older builds. Old files without `bg` stay cork.
- The window's glass takes the board's tint (autumn on cork). The board
  surface is the tint one shade deeper than its cards (they lie on it): on
  dark glass the tint's `top/bottom` darkened, on light glass its sticky-note
  `note` darkened. The cork is brown on dark glass and pale cork on light
  glass (before, the empty-board hint in `Look.fg` was dark on dark brown in
  the light look).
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
