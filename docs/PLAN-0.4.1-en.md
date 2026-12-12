[한국어](PLAN-0.4.1.md)

# 0.4.1 plan: accessibility, consistency across the apps, short tips

2026-12-12. Three of the ROADMAP "after 0.4.0" tasks, carried to the end in this order (approved by 기현). Publishing to package stores is out of scope.

1. Verify and improve accessibility in the five apps (Calc, Memo, Day, Todo, Clock): desktop (Linux Qt backend, Windows winit) and Android.
2. UI/UX consistency across the apps, Android first.
3. Short tips in the apps other than Calc.

Each stage ends with a merge into devel and a check of the installed deb and Flatpak. Windows packages only on request.

## 1. Accessibility

The README says people with disabilities can use the apps. This turns that claim into checkable criteria: WCAG 2.2 AA applied to desktop and mobile apps (the WCAG2ICT reading).

### 1.1 Criteria

| Item | Criterion | Check |
|---|---|---|
| Name and role | Every element that can be pressed or focused has a name and role. A button with state says it ("Always on top, on") | AT-SPI dump (`tools/a11y`), Android `uiautomator dump` |
| Decoration hidden | Icon glyphs and decorative text are out of the tree (0 nameless `label`) | AT-SPI dump |
| Keyboard | Everything by keyboard alone. Focus is never trapped. Escape closes pop-ups | `wtype` in headless sway, per screen |
| Focus visible | The focused element is visible; ring contrast 3:1 or more | `grim`, 6 tints × 2 looks |
| Contrast | Body text 4.5:1, large text and icons 3:1, at the lowest glass opacity on both a white and a black desktop | contrast script (Look tokens) + screen samples |
| Text size | Follows the system text scale; no clipping or overlap up to 200% (Android); desktop: GNOME scale | headless, emulator `font_scale` |
| Reduced motion | Done in 0.3.0. Recheck that all five apps go through `Motion` | code search, screens |
| Screen reader speech | Results, toasts and errors are spoken (`accessible-live-region`) | AT-SPI events, Orca, TalkBack |
| System features | Sticky keys, IME composition and the system magnifier reach the app; no in-app substitute | UI-CHECKLIST §4 |

### 1.2 State at the start (measured 2026-12-12)

- **Linux AT-SPI works.** In `tools/a11y/session.sh` (isolated session, private a11y bus, headless sway) all five apps expose a tree. Nameless controls on the first screen: Calc 4, Memo 2, Day 5, Todo 2, Clock 2 (mostly `list` and `text`). Nameless `label`s (icon glyphs): Calc 16, Memo 8, Day 120, Todo 27, Clock 15.
- **Android.** All five apps enable Slint's `accessibility` feature; the AccessKit bridge of the fork (`fidderr/slint` 4cffa749dc) hands the tree to TalkBack. Not yet measured with `uiautomator dump`.
- **Text scale.** The desktop removes GNOME `text-scaling-factor` from the window scale on purpose (31c9a40: Flatpak windows grew 1.25×). There is no text-only path. Android uses a fixed 1.3× (ac64ce2) and ignores the system font size.
- **Orca and NVDA listening** unverified (ROADMAP "Accessibility").
- First screens only; dialogs, settings and lists are opened per screen in 1.3.

### 1.3 Tasks

1. **Tools.** `tools/a11y/`: `session.sh`, `atspi-dump.py` (`--issues`), `audit.sh`. Per app, a key sequence that opens each screen, so dialogs are dumped too. Output in `target/a11y/` (not committed).
2. **Names and roles.** `accessible-label` on nameless `list`, `text` and controls; shared parts (`glasslet-ui`) first, so all five apps get the fix.
3. **Hide decoration.** `accessible-role: none` on icon glyph `Text`, once in the shared icon parts.
4. **Keyboard walk.** Tab/Shift+Tab and arrows reach every control in each app; focus is neither trapped nor lost in pop-ups. A `TouchArea` focus cannot reach is wrapped in the shared `FocusScope` part.
5. **Focus ring.** Measure the `KeyFocus` ring over 6 tints × 2 looks; fix the token below 3:1.
6. **Contrast.** `tools/a11y/contrast.py` composites Look inks (`fg.with-alpha(a)`), danger and accent over each tint's glass at the lowest opacity on white and black, and reports the ratio. Fix tokens that fail.
7. **Android accessibility.** Dump the five apps with `uiautomator dump` on the emulator and find nameless controls. Listening with TalkBack on the A35 is for 기현 to check.
8. **Text scale.** Android: read `Configuration.fontScale` and use base × system scale instead of the fixed 1.3×; check clipping at 200%. Desktop: GNOME scale is not followed (1.4).
9. **Speech.** Check `accessible-live-region` for toasts, errors and results in the five apps. Try Orca on the private bus; if that fails, leave it for 기현 to check.
10. **Windows.** winit + AccessKit (UIA). Same code, so Linux fixes carry over. NVDA on real Windows when a Windows build is asked for.

### 1.4 Decisions

- **Desktop text scale.** Following GNOME "Large text" (1.25) would enlarge only the text in the same window, and 기현's desktop is at 1.25. Proposed: a "Text size" setting (follow system / 100% / 125% / 150%) starting at 100%. Decision (기현, 2026-12-12): the desktop text scale is not followed. No change in 0.4.1.

### 1.5 Results (end of stage 1)

- **Names and roles.** Captions inside controls are hidden; rows, fields and menus are named. Three `slint-lint` warnings remain in `glasslet-ui/ui/time.slint` (clock face, chip, keypad: the parent's name does not hold the hidden text).
- **Keyboard.** Menu and Shift+F10 open the context menu in all five apps. Calc's tips dialog traps Tab and Shift+Tab and passes no key to the calculator behind it.
- **Focus follows the cursor.** The screen reader's focus follows the list cursor (`accessible-delegate-focus`): Clock alarms, Memo list, Todo list, Day month cells and time slots. No delegation while a page is open or the row is not shown.
- **Qt backend patches.** Hidden items left out; the focus reported on first contact, for the active window only; live regions spoken (`QAccessibleAnnouncementEvent`, Qt 6.8 or later).
- **Contrast.** Secondary text uses `Look.soft`, accent text `Look.ink`/`lift`: Both inks grow stronger the more the glass lets through (`Look.thin`, up to 0.8 where the plate takes over), so away from the light spots text keeps 4.5:1 over a white or black desktop at any opacity (`contrast.py` passes from 0.3 to 1). The default opacity is now 0.9 in all five apps (기현; was 0.78–0.88). The desktop's high contrast (portal `contrast`, Windows `SPI_GETHIGHCONTRAST`, `GLASSLET_SYSTEM_CONTRAST`) makes the glass solid. At the centre of a light spot on dark glass, even solid, `soft(0.34)` is 2.97:1 (`--spots`); the spots are unchanged.
- **Speech.** Calc results and toasts are spoken once each (AT-SPI `announcement` events seen).
- **Android.** Todo APK dumped with `uiautomator dump` on the emulator: with TalkBack on, every control has a name. If the app starts while no accessibility service runs, the tree is empty (AccessKit builds it when one starts). The phone's font size is read once at start (1.3 × scale, clamped to 0.85–2.0).
- **Unverified.** Listening with Orca, NVDA and TalkBack; Windows high contrast on real Windows; a full 200% clipping pass on Android; dumps of the other four APKs.
- **Deferred (agy findings not fixed).** Visible state of rows clipped by a Flickable and visibility change events on Qt (agy #1, #2). Focus delegated to cells behind a dialog in wide windows (#6). Windows high contrast changed while running (#21). Calc LCD digits against prefix and suffix text at large font scales (#22). On Clock's Timers and Stopwatches tabs the Menu key opens the list menu (those tabs have no row cursor). An Android font size change while the app runs needs the app reopened.

## 2. Consistency across the apps

1. **Inventory.** A table of the parts with the same role in the five apps: title bar, ≡ menu, settings panel, sync block, confirm dialog, toast, empty screen, search field, back (Android), key help. Note where apps differ.
2. **Move to shared parts.** Differences become one part in `glasslet-ui`; app-specific behaviour goes in properties.
3. **Android.** System back closes one step on every screen; top bar height, margins and text size; long press; edge-to-edge margins; the keyboard never covers the field. Capture the five APKs in the same order on the emulator and compare side by side.
4. Record the rules in `docs/UX-GUIDELINES.md`.

### 2.1 Results (end of stage 2)

- Inventory: agy tabled the parts of the five apps (`target/ux/agy-inventory.txt`, not committed) and picked 15 differences. Bugs and drift were fixed; four design calls were approved by 기현님 (2026-12-12, as recommended). The rules are in `docs/UX-GUIDELINES.md` §11.
- Fixed: the phone top bar (shared `PhoneButton` and `PhoneTitle`), finger-size phone menus, Clock's Back order, toast place and kind, Calc's confirm backdrop, the search field and Clock's tabs grow with the text size, Calc's colour bar is the shared `ColourBar` (old `GlassBar` and `TintList` removed), Day's sync icon, the shared About page (`glasslet_shell::about`), wording (shortcuts `Ctrl+1`, "Follow the desktop", Korean "종료" for Quit).
- Android: the five APKs captured on the emulator at text scale 1.0 and 2.0. A uiautomator dump with TalkBack on found one nameless node, in Calc (the whole-window FocusScope); it is named now.
- Rejected: a standard `Ctrl+,` for settings (conflicts with one-key shortcuts), moving Calc's toasts (QCalc parity), × closing pop-ups (it closes the window anyway).
- Deferred: one empty-state wording, the place of "Open the log folder" in the sync block, ≡ menu order. At Android text scale 2.0 the Todo title and Day month title are elided (intended when they overflow).

## 3. Short tips

1. Move Calc's tips dialog (F5, ≡ menu, show-on-start checkbox) into a shared `glasslet-ui` part.
2. Six to ten tips per app for Memo, Clock, Day and Todo, Korean and English, drawn from real keys and hidden actions (one-key operation, sticky keys, boards, sync). Korean in 합쇼체.
3. Default: shown once on first start, then by F5 and the ≡ menu; setting named like Calc's `showTips`.
4. Android gets the same dialog (from the ≡ menu).

### 3.1 Results (end of stage 3)

- Shared parts: `TipsDialog` in `glasslet-ui/ui/tips.slint` (Calc's dialog moved there) and `glasslet_shell::tips` (reading the tip files, picking the language, the open-once-at-first-start state).
- Tips: eight each in Memo, Clock, Day and Todo, in `crates/<app>/docs/tips-ko.md` and `tips-en.md`, picked from the real keys in each app's help.
- Ways in: once on the first start (when the `showTips` setting is missing), "Short tips" in the ≡ menu, F5 (Memo, Clock). F5 is already sync in Day and Todo, so there it is the menu only. Clock started at login does not open them. Memo opens them in the list window.
- Checked: headless, in the four apps they open on the first start, ← → page, Esc closes, a second start does not open them. In the screen reader tree the dialog has its name and the focus, and the buttons and the checkbox have names. The keys did not reach the dialog at start; fixed (the app's `focus-keys` looks at the dialog first).

## 4. Verification and merge

- Zero warnings (DEVELOP-en.md "Warnings"), full `cargo test`.
- Self-check every screen per stage (UI-CHECKLIST), tint and look samples.
- Build and install the deb and Flatpak, then rerun `tools/a11y/audit.sh` against the installed apps.
- agy cross-reviews the plan and the finished work; the advisor for hard calls.
- Per stage: merge into devel, CHANGELOG (noun phrases), ROADMAP ticks.
