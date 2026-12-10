# Glasslet basic UI checklist

Every Suite app (Calc, Memo, Clock, …) must pass this before a screen,
pop-up or button is called done. It is the list of things the user should
never have to ask for. Go through it for **each** window, page and pop-up,
in Korean and in English.

Why each rule is there, and the Suite-wide decisions (tints, light/dark,
sticky keys, boards): [UX-GUIDELINES.md](UX-GUIDELINES.md) (Korean).

How to use it: copy the table of section 0 into the review note, one row
per screen or pop-up, and mark each item ✓ / ✗ / n/a. An ✗ is a bug, not a
wish.

## 0. Inventory first

- [ ] List every window, page (settings, trash, help, …), pop-up (menus,
      pickers, confirms, toasts, banners) and every button on each. The audit
      covers all of them, not a sample.
- [ ] For each item note how it opens and every way it closes.

## 1. Every screen and pop-up can be left

- [ ] **Back.** A page that is not the app's home shows a back arrow at the
      top left, where the menu button was. It returns to where the user came
      from, not to the start.
- [ ] **Esc** closes the topmost thing only: pop-up, then edit field, then
      page (back), then selection. It never closes the window or loses text.
- [ ] **Outside click** closes a pop-up. The click is eaten (it does not also
      press what is under it), except the title band, whose buttons (×, pin,
      +) keep working while a pop-up is open.
- [ ] **Title band click** closes every pop-up too: its name, the gaps
      between its buttons and its edges, not only its buttons. A drag there
      still moves the window. Shared: `MoveHandle.press-down` and
      `TitleBar.dismiss` (glasslet-ui); an app wires each to its own
      close-the-pop-ups function, on every MoveHandle it has.
- [ ] **Focus loss** (clicking another window or the desktop) closes the app's
      pop-ups.
- [ ] **Repeat press** of the button that opened a pop-up closes it (toggle).
- [ ] A confirm dialog has Cancel as the safe default, answers to Esc
      (cancel) and Enter (the shown default), and says what will happen.
- [ ] **Dialogs in a big window** (UX-GUIDELINES §10): settings, trash, help
      and editors open as a centred `ModalDialog`; the title band above its
      backdrop still drags, minimizes, goes full screen and closes; ×, Esc
      and a press on the backdrop close it; a small window or a phone gets
      the page or sheet instead.
- [ ] Only one pop-up is open at a time. Opening another closes the first.
- [ ] Toasts and banners go away on their own, and can be dismissed.
- [ ] Nothing traps: there is always a visible way out without the keyboard
      and without the mouse.

## 2. Pointer conventions

- [ ] **Right-click** opens a context menu on every item the user can act on
      (a memo, a list row, a card, a selection, the empty area, text). The
      menu holds the same actions as the … menu.
- [ ] Right-click on a row that is not selected selects it first; on a
      selection it acts on the whole selection.
- [ ] **Double-click** opens an item (list row, board card); single click
      selects it. In text it selects a word.
- [ ] **Multi-select** works in every list: Ctrl+click toggles, Shift+click
      takes a range, Ctrl+A takes all, Esc clears. Bulk actions (open, hide,
      delete, move) act on the whole selection, and one Undo restores it.
- [ ] **Drag** moves the window from any empty glass and the title band;
      the cursor shows it (grab/grabbing). Resizable windows resize from
      every edge and corner.
- [ ] **Hover** shows a pressable state and a tooltip on icon-only buttons.
- [ ] **Scroll** works with the wheel everywhere content can overflow, and
      the scrolled area shows where it is (scroll bar or fade).
- [ ] Targets are at least 28 px; nothing pressable hides under another.

## 3. Keyboard

- [ ] Every action reachable by pointer is reachable by keyboard, and the
      other way round.
- [ ] Shortcuts are **one key** where possible (built for people with
      disabilities). Two-key chords only where a single key would collide with
      typing, and then they must work with system sticky keys (section 4).
- [ ] Tab / Shift+Tab move focus in reading order; arrows move inside a list
      or menu; Enter activates; Space toggles; Home/End, PgUp/PgDn work in
      lists.
- [ ] Focus is visible (a ring or a highlight), and lands somewhere useful
      when a window, page or pop-up opens: search field, first row, editor.
- [ ] When a pop-up closes, focus goes back where it was.
- [ ] F1 opens help; help lists every shortcut and stays in sync with the
      code.
- [ ] Typing into a search field never triggers a single-key shortcut.

## 4. System accessibility

- [ ] **Sticky keys:** a latched Ctrl / Alt / Shift from the desktop reaches
      every shortcut. Each window's winit hook calls
      `glasslet_shell::window::OsModifiers::handle`. Test with
      `wtype -M ctrl` then the key.
- [ ] No in-app substitute for a system feature (no own sticky keys, own
      zoom, own screen reader). Fix why the system feature does not reach us.
- [ ] Icon-only buttons have an `accessible-label`; state buttons say their
      state ("Always on top, on").
- [ ] Text honours the system font scale and stays readable at 200 %.
- [ ] Contrast of text on glass is readable on a white and a black desktop
      (aim for WCAG AA, 4.5:1 for body text).
- [ ] Reduced motion: the desktop's setting (portal `reduced-motion`, see
      UX-GUIDELINES §9) turns off moves and keeps short fades; the app's
      own "Animations" off turns off everything.
- [ ] Input methods: Korean IME composition works in every text field;
      Enter during composition commits the syllable, it does not submit.

## 5. Language

- [ ] Every visible string, tooltip, accessible label, tray item, toast,
      error and help line goes through `@tr` / the string table. No English
      leaks in the Korean UI and no Korean in the English one.
- [ ] `strings.tsv` has a Korean line for every `@tr` string (script below).
- [ ] Korean text fits: buttons and menus do not clip or wrap badly
      (Korean is often wider than English).
- [ ] Switching the language in settings takes effect without a restart, or
      the setting says a restart is needed.
- [ ] Dates, times and numbers follow the language (2026년 11월 30일 / Nov 30,
      2026).

Check for strings without Korean (run in `crates/`):

```sh
export LC_ALL=C
grep -ohE '@tr\("[^"]+"' glasslet-*/ui/*.slint | sed 's/@tr("//;s/"$//' | sort -u > /tmp/tr
cut -f1 glasslet-memo-core/src/strings.tsv | sort -u > /tmp/tsv
comm -23 /tmp/tr /tmp/tsv     # must print nothing
```

## 6. Motion

- [ ] Pop-ups and pages animate in and out (fade, short slide); nothing just
      blinks into place, and nothing is slow: 100–200 ms for small things,
      ≤ 300 ms for moves. Ease-out on enter.
- [ ] Hover and press feedback is immediate (≤ 120 ms).
- [ ] An animation can be interrupted: a second press mid-animation does the
      right thing and does not queue.
- [ ] A closing pop-up stops taking clicks as soon as it starts to close.
- [ ] No animation delays work: typing, search results and opening a memo
      are instant.
- [ ] The motion setting off means no motion, everywhere.
- [ ] Every `animate` takes its duration and easing from `Motion` tokens
      (`grep -n "animate" ui/*.slint | grep "[0-9]ms"` finds nothing).
- [ ] Nothing that appears is a bare `if cond:` with no fade: popups,
      badges, row buttons, empty-state text all fade (and the popups slide
      by `Motion.shift`).
- [ ] Typed digits and text, results and search hits are never animated.

## 7. Tone and manner (match Calc)

- [ ] Drawn glass: translucent fill, gradient, radial light spot; no reliance
      on compositor blur. Same corner radius, border and shadow as Calc.
- [ ] Shared parts come from `glasslet-ui` (buttons, menus, search, settings
      page, icons); no look-alike copy in an app crate.
- [ ] Same icon set and stroke, same font and sizes, same accent colours.
- [ ] Title band layout matches Calc: same button order and spacing.
- [ ] Empty states say what to do next ("Press + to write one").
- [ ] Destructive actions are red and undoable (toast with Undo), or ask
      first when they cannot be undone (empty trash, delete for good).
- [ ] Settings use the shared settings page; every setting takes effect at
      once and is remembered.

## 8. State and safety

- [ ] The app remembers window place, size, page and view per window.
- [ ] No text is ever lost: closing, hiding, a crash, a change on disk from
      outside (shows the conflict banner), two windows on one file.
- [ ] Every delete goes to the trash and can be undone right away.
- [ ] The visible state is true: pin, view mode, selection and filters show
      their state on the button.
- [ ] Loading or saving that can take long shows that it is working.

## 9. How to verify

Headless, without touching the desktop (see `CLAUDE.md`, "Verify on a
headless display"): scratch `GLASSLET_CONFIG_DIR` and `GLASSLET_MEMO_DIR`,
`wtype` for keys, `tools/vp/vp` for the pointer (272 left, 273 right),
`grim` for screenshots. Things headless sway cannot show (desktop click,
window places on X11, real sticky keys on GNOME/KDE) are marked
"unverified" in the audit, never ✓.
