# Roadmap

[한국어](ROADMAP.md)

Glasslet takes over from QCalc (Quasar/Tauri, `github.com/from104/qcalc`).
Each item is checked against QCalc's behaviour and tests, which are the oracle.

## 0.1: basic calculator (now)
- [x] Engine port: entry, `+ − × ÷`, `%`, `x²`, `√x`, `1/x`, `±`, history
- [x] 64-digit decimals, overflow guard, display rounding
- [x] Glass UI with four tints, keyboard shortcuts
- [x] Copy the result (Ctrl+C) and paste a number (Ctrl+V)
- [x] Remember the tint and window size

## 0.2: QCalc parity
- [x] Shift layer in the engine: `n!`, `10ˣ`, `int`, `frac`, `sin`/`cos`/`tan`, `xʸ`, `ʸ√x`, `mod`, constants π π/2 e φ ln2 ln10, quick `×10`-style keys (engine only, for the unit/currency modes)
- [x] Memory in the engine: MS, MR, MC, M+, M−, M×, M÷
- [x] Shift key `'` (twice = lock), QCalc letters work directly (`q w e` = sin cos tan), `'` + base key reaches the key in the same place (`'` Delete = MC), Ctrl memory shortcuts kept; tint moved to `p` and the header
- [x] History panel (`y` or the header): search (Ctrl+F), memo, use, copy, delete + undo (Ctrl+Z), clear, text size (Ctrl+[ ])
- [x] Saved between runs: `settings.json` (QCalc export shape) and `history.csv` (QCalc CSV) in the config folder
- [x] Export history CSV to Downloads; import a QCalc/Glasslet CSV or settings JSON from the clipboard (text, path or file:// copied in a file manager). A file dialog (`rfd`) is not in yet: it costs size, measure first
- [x] Number format engine: grouping on/off, 3/4 digits (Alt+,), decimal places (−1, 0, 2, 4, 6, 8, 16, half-even). Settings screen comes with 0.8
- [x] Modes: tabs, ←/→, Ctrl+1–5 (Calc and Radix so far); keypads per mode come from layout tables in `glasslet-core::keys`
- [x] Radix mode: input/shown base 2/8/10/16 (`<` `>`, `\\` swaps), word size ∞/4/8/16/32/64 (`#`), `x<<y x>>y AND OR XOR NOT NAND NOR XNOR`, `x<<1 x>>1 x<<4 x>>4`, A–F on the shift layer at QCalc's letters (`z x c a s d`), base marks `₁₆` or `0x` (Alt+\\, Ctrl+Alt+\\); numbers become whole and positive before a bit operation, with a notice
- [x] Unit and currency shift layers (×2…÷1000, +5…−100) are in the tables, waiting for their modes
- [x] Unit mode: QCalc's 16 categories and 175 units (generated table), °C/°F/K/… as exact affine formulas, a searchable picker (`#` category, `<` from, `>` to, ↑/↓ Enter Esc), `\\` swaps, Alt+\\ hides unit names; QCalc unit settings import
- [x] Favorites in the pickers: ★ click or `*` on the highlighted item, listed first; QCalc `favoriteCategories`, `favoriteUnits`, `favoriteCurrencies` import and export
- [x] Currency mode: QCalc's 340 currencies and its built-in rate snapshot; Frankfurter merged over fawazahmed0 (jsDelivr fallback) on a worker thread, only in currency mode and only when the saved rates (`rates.json`) are over 12 hours old; `#` updates now; symbols before the number (Alt+\\ hides them); system TLS via `ureq` + `native-tls` (+0.5 MB; rustls would be +1.3 MB)
- [x] Formula mode: own parser on 64-digit decimals (no mathjs): `+ − * / ^`, `%` (remainder between numbers, percent after one), `!`, implicit `×` (`2pi`, `2(3)`), `@` current, `$` memory, `deg`/`rad`, constants `pi e phi tau`, 26 functions from QCalc's help (`?` lists them and inserts one), degrees for trig and inverse trig; QCalc's 7-row formula keypad and wrapping keys; Space opens the editor, ↑/↓ recall formulas, Esc leaves; formula records keep their text (CSV `expression` column, QCalc JSON `mode`/`expression`)
- Not ported from mathjs: matrices, units inside formulas, complex numbers, user variables
- [x] Tints: the Suite's six, shared with Memo (autumn, forest, azalea, amethyst, ocean, grey; 2026-12-01, was 13). QCalc `themes.currentTheme` imports, mapped to the nearest of the six (`glasslet_shell::tint::canonical`); an old saved index moves too
- [x] Settings (`o` or the header): tint, number format per mode (QCalc `numberFormatPerCalculator`), grouping, digits per group, decimal places, history text size, key letters on keys (QCalc `showButtonAddedLabel`), always on top (not on Wayland, as QCalc), start at 0 (QCalc `initPanel`; otherwise the last number comes back), export settings + history JSON, import from the clipboard, reset (choose twice)
- [x] History: copy the whole line (`=` button: expression = result, memo)
- [x] Settings → Keyboard shortcuts (current mode, from the tables) and About
- [ ] Theme editor (own tints) and QCalc `userThemes`: partly there (the Suite's six tints, light and dark, QCalc themes mapped to the nearest tint); own tints later (기현님, 2026-12-10)
- [x] Dark/light mode: a light look beside the dark one, following the desktop or chosen in settings (docs/LIGHT-THEME-DESIGN.md, 2026-12)
- [x] Korean and English (기현님: these two first): every interface string, key names for screen readers, errors, help, and QCalc's unit, category and currency names; Settings → Language: system / 한국어 / English; QCalc `useSystemLocale`/`locale` import
- [ ] The other eight languages (ja zh hi de es fr pt ru): unit and currency names are in already; interface strings fall back to English. Later (기현님, 2026-12-10)

## 0.3: Glasslet Suite (2026-12-02)
- [x] Glasslet becomes Glasslet Calc; shared crates `glasslet-shell` and `glasslet-ui`; files in `calc/`
- [x] Glasslet Memo, first version (see "Glasslet Memo" below)
- [x] Glasslet Clock, first version: alarms (lunar, holidays), timers, stopwatches, Memo reminders, `glasslet-cli clock`
- [x] Light look per app, six shared tints, motion tokens with reduced motion
- [x] One Suite package per format on the GitHub release (deb, rpm, Flatpak, MSI; Snap dropped after 0.4.0), AppImage and setup.exe dropped; Clock's daily update check (docs/PACKAGING-PLAN.md)
- [x] Build and install every package: the MSI over 0.2 (built and tried in a Windows VM). In 0.4.1 the deb (Ubuntu 26.04) and rpm (Fedora 44) in containers, the Flatpak (KDE 6.10 runtime) and the MSI in a Windows 11 VM were installed and tested hands-on (docs/TEST-REPORT-2026-12-13.md)
- [ ] Check on real desktops: Clock on X11, live GNOME light/dark and reduced-motion changes, Memo and Clock on Windows

## 0.4: Day, Todo, Google, Android (2026-12-08)
- [x] Glasslet Day, first version: Google Calendar's views, keys, mouse and side bar; Google Calendar or CalDAV sync (docs/DAY-DESIGN.md)
- [x] Glasslet Todo, first version: Google Tasks' look, keys and mouse, lists as columns of one board; Google Tasks mirror and Drive sync (docs/TODO-DESIGN.md)
- [x] Google sync for the Suite with a built-in client, one Google block in every app's settings, several accounts (docs/GOOGLE-ACCOUNTS-DESIGN.md)
- [x] Calc, Memo, Clock, Day and Todo on Android from the desktop code (docs/MOBILE-BUILD.md)
- [x] Tablet and foldable layouts: two panes by window width, the half-open posture (docs/ADAPTIVE-DESIGN.md stages 1-5)
- [ ] Memo boards on a wide screen (docs/ADAPTIVE-DESIGN.md stage 6)
- [ ] Check on a real foldable and tablet: folding, the half-open posture, Korean composition while folding, TalkBack order
- [x] Window snapping for every Suite window; Memo's board memos are frames inside one board window
- [ ] Check with a real Google account: sign-in, every kind of sync, several accounts
- [ ] Check on real systems: Korean typing across board memo frames, board memos on Windows, touch on a tablet
- [x] Memo takes shares (docs/MEMO-SHARE-PLAN.md, 2026-12-10): Android's share sheet and text-selection menu ("메모로"), `glasslet-memo --new [-|TEXT] [--title T]` and `--import FILE…`, a file manager's "Open with" (.desktop MimeType), Windows' "Open with"; a memo goes out through Android's share sheet
- [ ] Check share-in on real systems: Flatpak "Open with" through the document portal, Windows Open with (MSI), Android on a phone (Chrome links, Files)

## 0.4.1: Accessibility, consistency, tips (2026-12-14)
- [x] Accessibility, the five apps made alike, short tips (docs/PLAN-0.4.1-en.md)
- [x] Memo lock stages 1 and 2 (see "Memo and board locks" below); change Memo's data folder in settings
- [x] Clock's digit and flip-card faces, its Android home-screen widget
- [x] `glasslet-cli memo`, the agent skill `skills/glasslet/`
- [x] Todo share in; Android Memo takes several files and shares a memo as a .md file
- [x] Hands-on test procedure and tools on installed packages (docs/E2E-TEST.md, `tools/e2e/`)
- [x] Snap dropped: the 0.4.0 Snap did not start, and a strict Snap cannot reach the UNIM input method
- [x] Install and test every package built by the release CI, and sign in to Google in those packages (DEVELOP-en.md "Release")

## 0.4.2: Per-memo passwords, CLI cleanup, security (2026-12-16)
- [x] Memo: a password per memo and password boards (lock format GLK2, docs/MEMO-LOCK-KEYS-en.md), the new lock card, *Hide locked memos*
- [x] `glasslet-cli` cleanup: every list `--json` is `{"v": 1, "items": [...]}` (breaking), `--help` never runs a command, `sync pause|resume`, `memo import --jsonl`, `--created`
- [x] Day and Todo title-bar button: window-manager maximize
- [x] Memory leak and security review: closed memo windows freed, recovery public key pinned on the device, Argon2 cost cap, new data files 0600, `write_atomic` races
- [ ] Install and test every package built by the release CI, and sign in to Google in those packages (DEVELOP-en.md "Release")

## 0.4.3: fixes after 0.4.2 (2026-12-17)
- [x] Day cloud sync: one iCalUID in several calendars told apart by (calendar, UID), sync state v2, CLI key `<calendar id>/<UID>`
- [x] Day settings: an account row's error no longer overflows; sync errors as a short sentence by kind
- [x] Android: `INTERNET` permission for Memo and Clock, backup exclusion for Calc, Memo and Clock
- [x] Android build warnings at 0: AGP 9.2.0, Gradle 9.4.1, `DisplayListener`
- [x] Android Google sign-in: the token request is sent again until the app is back (five apps); errors as a short sentence by kind
- [x] Android Memo memo sync: the desktop's Drive sync
- [x] Android Calc: display marks on the baseline and result row placement, select box height, settings button always in the top bar
- [ ] Google sign-in, Memo and Clock sync checked on a real phone
- [x] One event in several calendars synced with a real Google account
- [x] Release steps 1 to 6: version, docs, CI test build, install tests (DEVELOP-en.md "Release")
- [x] Release step 7: real-account sign-in
- [x] Install tests of packages with the Android fixes after 0d022e9 (tag build f32333a): deb Ubuntu 39/39, MSI Windows VM, five APKs on the emulator 21/21
- [x] Release steps 8 to 9: tag and publish (2026-12-17), one-line install (clean Ubuntu container), skill pinned to v0.4.3

## 0.4.4: fixes after 0.4.3 (2026-12-18)
- [x] Day: Google Calendar event edits failed to sync with 400 "Required" (null for absent extended-property keys)
- [x] Release steps 1 to 6: version, docs, CI test build (20b8815), install tests
- [x] Release step 7: real-account sync without error on gofu from a deb of the same code (0.4.3 version string); a real sync on the 0.4.4 deb not checked
- [x] Release steps 8 to 9: tag and publish (2026-12-18), one-line install (clean Ubuntu container). Skill unchanged, pin stays v0.4.3

## 0.4.5: one shortcut scheme (2026-12-20)
- [x] One shortcut scheme across the five apps (docs/SHORTCUTS.md): F5 sync now, F6 tips, Ctrl+, settings, Ctrl+F search, Ctrl+N new, `?` help. Calc F2 and `q` removed
- [x] Shortcut bugs from the agy review fixed (shortcuts acting behind open dialogs and menus, held Clock Ctrl+N, Memo read-only F5)
- [x] Release steps 1 to 6: version, docs, CI test build (505cbae), install tests (deb, rpm, Flatpak, MSI, APK)
- [x] Release step 7: on gofu's 0.4.5 deb, 기현님 synced Day, Todo and Memo with F5 on a real account without error
- [x] The Day search bar's screen-reader name reads "Quick add" (fixed after 0.4.5)
- [x] Clock: after the window loses and regains focus, open tips miss Esc (since 0.4.4, fixed after 0.4.5; the other four apps were fine)
- [x] Release steps 8 to 9: tag and publish (2026-12-20), one-line install (clean Ubuntu container, 0.4.5), site text and key guide for 0.4.5. Skill unchanged, pin stays v0.4.3

## 0.4.6: fixes after 0.4.5 (2026-12-23)
- [x] Keyboard focus lost right after a dialog, menu or sheet opened (all five apps)
- [x] Todo: Tab and Shift+Tab make and undo a subtask, also while Korean is being composed (container, fcitx5 hangul)
- [x] Day: moves between Google calendars use `events.move` and keep a change made on Google meanwhile. Accounts added outside the window are seen
- [x] Saves on their own thread (all five apps): the window froze on a busy disk
- [x] Calc: first window height on a low screen
- [x] Memo: typed text lost in a memo the CLI or the sync changed, in a new memo whose window came late, and in an empty memo after a visit to another window
- [x] Memo: after leaving and coming back to a memo with text, typing goes on where it was (before, letters and Ctrl+N did nothing until a line was clicked)
- [ ] Memo: where the tray icon cannot be made, the app keeps running after its last window closes (the text is saved)
- [x] Test code cut to half (735 → 382 tests)
- [x] Code cleanup (docs/MODERNIZE-PLAN.md): clippy pedantic, split modules, `cargo deny`
- [x] Release steps 1 to 6: version, docs, CI test build (aac971c), install tests (deb, rpm, Flatpak, MSI, APK)
- [ ] Release step 7: sync on a real account, move an event between calendars
- [x] Release steps 8 to 9: 2026-12-23 tag v0.4.6 (91aa0c7f) and publication (9 assets checked against SHA256SUMS), one-line install (Ubuntu 24.04 container, 0.4.6), site

## 0.4.8: glass tile clock, Windows runtime (2026-12-29)
- [x] Clock as glass tiles, world clocks, Android widget "Alarm and timer" (docs/CLOCK-DESIGN.md)
- [x] Windows: the C runtime inside the programs (`.cargo/config.toml`); the MSI build checks for `vcruntime140`
- [x] Windows: a first window under the taskbar; the place of a window closed while maximized (Calc, Memo, Clock). A first window that appears late was never reproduced, so its cause is presumed; after the fix all 60 openings were right
- [x] Release test suite `tools/e2e/suite.sh` (docs/REAL-DEVICE-TEST-en.md): all ten lanes pass on packages of the final code
- [x] Windows: maximize and the tray (virtual machine), display scaling and several monitors (real PC)
- [ ] Real phone and tablet
- [ ] Clock (Android): with notifications refused, the screen of a locked phone may stay dark when an alarm rings. The power button shows Dismiss. Three ways to wake the screen were unreliable; put off
- [ ] Android widget timer: one failure in the phone test, where the timer seems not to have started. Cause unknown; not seen again in 7 valid repeats and a full rerun
- [ ] Remove the RUSTSEC-2026-0724 exception in `deny.toml` (when the advisory lists zbus 5.19.1 as fixed)
- [x] Release steps 1 to 6: version, docs, CI test build, install tests (deb, rpm, Flatpak, MSI, APK)
- [x] Release step 7: sync with a real account (Windows PC, MSI)
- [x] Release steps 8 to 9: tag and publish, one-line install, site

## 0.4.7: tablets and foldables, flip clock (2026-12-25)
- [x] Android wide-screen layouts (docs/ADAPTIVE-DESIGN.md, stages 1 to 5): Clock and Memo in two panes, half-open Clock and Calc, Calc and Day after the desktop
- [x] Folding or unfolding the device restarted Calc, Memo and Clock
- [x] Clock: flip clock, Android digital and analog widgets, alarm over the lock screen with Dismiss
- [x] Shorter CI: push 8.5 to 2.7 minutes, test build 30 to 11.5. A tag publishes the tested packages of the same commit
- [ ] Memo boards on a wide screen (docs/ADAPTIVE-DESIGN.md, stage 6)
- [ ] Real tablet, foldable and phone; the alarm on a locked phone
- [x] Release steps 1 to 6: version, docs, CI test build, install tests (deb, rpm, Flatpak, MSI, APK)
- [ ] Release step 7: sync with a real account
- [x] Release steps 8 to 9: tag and publish, one-line install, site
- [ ] Todo: with search opened right after the first-run tips close, Esc and F6 are sometimes lost once (seen only in e2e `tipsesc`, also in 0.4.6, cause unknown)

## Sharing, after the first step (docs/MEMO-SHARE-PLAN.md)
- [ ] GNOME on Wayland: send the selected text to Memo (no app may read another's selection there; a key that brings Memo up and reads the clipboard, the user having copied)
- [x] Android: several files at once (`SEND_MULTIPLE`, the first 10, 2026-12-13)
- [ ] Windows "Send to": a per-user shortcut, which the per-machine MSI cannot place for the right user (ICE91; an elevated or SYSTEM install puts it in that account)
- [ ] Dolphin service menu ("Make a memo")
- [x] Todo takes shares the same way ("할 일로", 2026-12-13): the Android share sheet and text-selection menu, `glasslet-todo --add`
- [ ] Windows: send a memo through the system share sheet (`IDataTransferManagerInterop`)
- [ ] Linux: send a memo by mail (portal OpenURI, `mailto:`)
- [x] Android: send a memo as an .md file (the app's own `ShareFiles` provider, no AndroidX, 2026-12-13)
- [ ] Pictures and PDFs (needs an attachment store in Memo and in Drive sync first)
- [ ] Windows Share target (needs an MSIX package)
- [ ] Text in other encodings (EUC-KR): today refused, not guessed

## Clock widgets and digital faces (기현님, 2026-12-10)
- [x] Android home-screen widget for Clock (time, date, next alarm; a tap opens Clock)
- [ ] Windows widget for Clock (Widgets board, or a small always-on-top desktop clock if the board cannot host it)
- [x] Digital faces for the main window: segment digits and flip cards, chosen in settings, the face menu, the F key or `glasslet-cli clock face`
- [x] Digital faces for the widgets (the Android widget is a digital clock)
- [x] Flip clock redesign (2026-12-25): one digital face, the flip clock; the rounded rectangle behind the dial removed; Android digital (flip) and analog widgets; alarms on a locked screen completed
- [x] Full redesign (2026-12-28): every screen as glass tiles, four tiles on the first screen in place of the tabs, a world clock page, the Android widget "Alarm and timer" (`docs/CLOCK-DESIGN.md` §3)

## Memo and board locks (기현님, 2026-12-10)
- [x] Memo lock, stage 1: one app password and a recovery key, locked memos hidden from the list's previews and search, auto-lock, `glasslet-cli memo lock|unlock` (`docs/MEMO-LOCK-DESIGN-en.md`)
- [x] The lock with md files and Drive sync: ciphertext inside the same `.md` (encrypted file). Sharing only once the lock is open
- [x] Lock, stage 2: a whole board, changing the password, hidden titles, the phone's own unlock (fingerprint, PIN), lock on screen lock (`docs/MEMO-LOCK-DESIGN-en.md` §9)

## After 0.4.0 (기현님, 2026-12-11)
- [x] One consistent UI and UX across the apps, Android first (0.4.1, `docs/PLAN-0.4.1-en.md` §2.1, `docs/UX-GUIDELINES.md` §11)
- [x] Short tips in the apps other than Calc (Memo, Clock, Day, Todo) (0.4.1, shared `TipsDialog`, `docs/PLAN-0.4.1-en.md` §3.1)
- [x] Check and complete the accessibility features (0.4.1, `docs/PLAN-0.4.1-en.md` §1.5). Listening is under "Accessibility" below
- [ ] Publish in package stores: Flathub, Play Store and others (winget: listed 2027-01-01)
- [ ] Ways to keep store reviewers and users from taking the Suite for AI slop. Proposed: real screenshots in store listings, dry docs and wording, say who makes it and what for (accessibility for disabled people)
- [ ] Google OAuth app verification: check how Google classes the scopes in use (`calendar`, `calendar.events`, `calendar.calendarlist.readonly`, `tasks`, `drive.appdata`) and apply for sensitive-scope verification
- [ ] Next new app candidate: Glasslet Scribe (dictation and transcription). Design in docs/SCRIBE-DESIGN.md
- Glasslet Clip (clipboard manager): dropped (기현님, 2026-12-17). It touches the system too much and better apps already exist. Research kept in docs/CLIP-RESEARCH.md

## QCalc behaviour audit (기현님, 2026-11-27: "모양 말고 기능만")
- [x] Toasts at the top as QCalc's Notify: done/error 2 s, warning with Undo 8 s, `$q.notify` ones 5 s
- [x] Result field: fixed height; the label shows the last calculation while its result is shown or the left number while the second is typed; pending-operator icon; memory chip (shows memory 3 s); MS/MR/MC toasts
- [x] Result field menu (click or right click): copy displayed result, copy result number, paste (the sub field pastes converted back); Ctrl+C/V main, Ctrl+Shift+C/V sub, Ctrl+Insert
- [x] Keys: long press (600 ms) runs the other layer; the shift function that ran shows over the key 1 s; hover 0.5 s shows the shortcut keys; a key that is off says "Disabled button"
- [x] History: local time per record; record menu (copy memo/displayed/number/time/expression, load to formula/main/sub, delete); memo edit in place; delete → Undo toast per record; search over memo, calculation and time with marked matches; scroll-to-top; ↑ ↓ PgUp PgDn Home End; text-size FAB
- [x] Yes/no dialogs: clear history, import history, reset settings, import settings
- [x] F1 help, F2 about, F3 settings, F4 history, F5 tips; Escape closes the page (and no longer clears); Alt+T toast; the ≡ menu has Tips and shows shortcuts
- [x] Short tips dialog (QCalc's 15 tips in ko/en, start checkbox `glasslet.showTips`)
- [x] Screen reader: polite live region "Result: …" on a completed calculation; toasts are live regions

## Layout (기현님, 2026-11-26): QCalc's arrangement, Glasslet's look
- [x] Narrow window: ≡ menu, mode tabs, history and settings buttons; pages (history, settings, help, about) replace the calculator, ← goes back
- [x] Wide window (≥ 660px, as QCalc): calculator and a page side by side, history by default; ? ⓘ ⚙ ✕ in the page header
- [x] Compact result field with the expression above and QCalc's Digital-7 Mono for numbers (units, symbols, base marks in the normal font); converter selections and a second result field below
- [x] Keys show the shift label small on top (QCalc `showButtonAddedLabel`, `;`), lit while shifted
- [x] QCalc shortcuts: `,` grouping on/off, `[` `]` decimal places, `;` added labels, `q` quits, Alt+T/I/N; `,` is no longer a decimal point and `q w e` need Shift as in QCalc
- [x] Help and About pages written for Glasslet in Korean and English
- [x] Closer to QCalc (compared with QCalc 0.13.7 screenshots at 400 and 860px): header bands with QCalc's Material icons (tabs, history, settings, ? ⓘ, 🔍 ⤓ ⤒ 🗑), compact result field, select boxes with captions and a swap icon, settings page with toggles, selects, stepped sliders and the reset/export/import group in QCalc's order, history empty state and text-size button, help with three expandable sections and calculator buttons, about with developer/license/GitHub rows
- [x] Digital-7 Mono (Style-7, "freeware for personal use") replaced by Glasslet LCD, built from DSEG7 Classic Italic (SIL OFL 1.1) with the same metrics (`tools/fonts/make-lcd.py`, 2026-12-10)

- [x] Transitions as QCalc (Settings → Screen transitions, on by default): modes slide 180ms in their direction, history fades and other pages slide in from the right 220ms, back in a narrow window the calculator comes in from the left, narrow ↔ wide eases the split
- [x] Lists (units, currencies, tints, functions) sit over the keypad only, so the result stays visible; wide: half the width, centered
- [x] ≡ is a drop-down menu (modes, history, settings, help, about; ↑ ↓ Enter Esc)
- [x] Select boxes show a list icon when they open a list and a loop icon when they cycle (bases, word size, opacity, language)
- [x] Mode change swipes both faces: the old one leaves as the new one comes; with transitions off nothing flashes

## Blur behind the window
- Liquid glass (an OpenGL underlay refracting the app's own background) was built and taken out again (기현님, 2026-11-26): it could not bend or blur the desktop behind the window on GNOME. Notes: docs/slint-research.md §3
- [x] KDE Plasma: ask KWin to blur behind the window (`_KDE_NET_WM_BLUR_BEHIND_REGION`); untested on KDE
- [-] ~~GNOME (Wayland only since GNOME 50)~~ dropped: apps cannot read or blur what is behind them, and Glasslet draws its glass itself (no compositor blur)
- [-] ~~Windows blur behind (DWM Acrylic)~~ dropped: Glasslet draws its glass itself and never depends on compositor blur (CLAUDE.md); explored, not built

## Window (기현님, 2026-11-26)
- [x] In a Wayland session Glasslet runs on XWayland (always on top needs it; nothing else differs); `GLASSLET_WAYLAND=1` keeps native Wayland; the X11 scale leaves out GNOME's text scaling
- [x] Frameless, rounded (22px), truly translucent glass (window alpha, no blur); own title bar: drag, opacity slider (30–100%), tint drop-down with swatches, ◇ always on top, minimize, close; resize from edges and corners
- [x] FemtoVG renderer with software fallback (`SLINT_BACKEND` overrides)

## Accessibility (before 1.0)
- [x] Have the screen reader announce each result: Slint 1.19 has `accessible-live-region`, used for the result and toasts. Not yet heard with Orca: here AT-SPI reports `IsEnabled` false (no screen reader running), so AccessKit stays off the bus; check with Orca on.
- [ ] Verify every key and the display with Orca and NVDA.
- [x] Names and roles, Menu-key menus, a reader focus that follows the list cursor, the desktop's high contrast, the phone's font size on Android (0.4.1)
- [x] Secondary and accent text at 4.5:1 over a white desktop: default opacity 0.9 (기현), inks that strengthen with the glass's transparency (0.4.1)
- [ ] Secondary text over the centre of a light spot on dark glass is below 4.5:1 even when solid (`contrast.py --spots`)
- [ ] Listening with TalkBack on a real phone; a full 200% clipping pass on Android
- [x] Respect reduced-motion: the desktop's setting (portal, else GNOME) stops moves and slides and keeps fades (0.3.0). A live change on a real GNOME desktop is not checked yet.

## Distribution
- [x] Windows installer (MSI), deb, Flatpak (`io.github.from104.glasslet`)
- [x] rpm (`glasslet-suite`; installed and tested in a Fedora 44 container in 0.4.1)
- [x] Snap dropped (0.4.1)
- [x] winget (`from104.GlassletSuite`, from 0.4.8, listed 2027-01-01)
- [x] Android, which Slint supports (0.4: all five apps)
- [x] Choose the Slint license: royalty-free (기현님, 2026-12-10); "Made with Slint" in every app (since 0.4.1 the same About page in all five apps' ≡ menu) and the badge in the README

## Known follow-up from QCalc
- QCalc 0.13.7 deletes an unrelated history record on `5 × %`. Glasslet already fixes this: `percent()` only replaces a record it just made.
- QCalc returns NaN for odd roots of negatives (`-8 ⁿ√ 3`); Glasslet gives −2.
- QCalc's `tan 90°` shows a huge number; Glasslet reports "Result is undefined".
- After π, MR or MS, QCalc appends the next digit to the shown number; Glasslet starts a new number, as after any result.

Full feature inventory and phase plan: `docs/PORT-PLAN.md`.
- QCalc's record undo puts a record back at its old index, which lands in the wrong place when two deletes are undone out of order; Glasslet keeps each deleted record and restores it by id order.
- QCalc's radix prefixes were shifted by one (decimal showed `0x`, hex nothing); Glasslet uses `0b` `0o` `0x`.

## Glasslet Memo (memo-v0.1, 2026-11-29)
Design: MEMO-DESIGN.md (project files). Crates `glasslet-memo-core` (logic, tested) and `glasslet-memo` (windows).

Done: memo windows (band on focus/hover, + … ×, six tints shared with Calc (slate merged into grey), always on top, hide, delete to the trash with Undo), md source while typing and rendered otherwise (Ctrl+E), clickable checkboxes, list continuation, the selection bar (bold, code, link, checkbox), autosave after 500 ms, file renamed after its title, the list (grouped by board, instant search with initial consonants and typos, settings, trash, help), the cork board (drag, size, pan, zoom, search glow and fly), outside changes every 2 s (asks before overwriting typing), one instance (a second start shows the list), autostart (Linux .desktop, Windows Run key), ko/en from one table.

Sync (2026-12-03, docs/MEMO-SYNC-DESIGN.md): Google Drive app data folder (one file per memo, tombstones for deletes, conflict copies, safety stops, write lock shared with saves), "Move to a synced folder…", `glasslet-cli memo sync`. Shared Google OAuth moved to `glasslet-google` (Day uses it too). Not yet checked against a real Google account (needs the OAuth client file and the Drive API on). Fixed while there: `Store::save_board` could undo a board.json change made by another program (it now re-reads first); `write_atomic` now syncs to disk before the rename.

Left:
- [x] `glasslet-cli memo …`: new, import, ls, search, show, edit, mv, tint, open, rm, restore, trash, board (2026-12-13).
- Window places are saved and restored through X11 (XWayland, as Calc); headless sway ignores client moves, so restore and "new memo to the right" are unverified on a real desktop (GNOME, KDE, Windows).
- Dimmed md signs in the source view, Alt+↑/↓ line moves (need an own text widget). The margin that selects lines is done (0.3.0).
- ~~Dragging a memo off the board onto the desktop~~: done in 0.3.0 (boards are small desktops; drag onto or off the board's anchor).
- [x] Changing the data folder from the settings page (2026-12-13): "Change the data folder…" picks with the system's folder dialog (the XDG portal on Linux, else kdialog or zenity; the shell dialog on Windows), copies, checks and restarts; "Back to the default folder…". Packages remain. The light look and the Memo icon are done (0.3.0).
- Phase 2 per the design: lock, tag and filter syntax, board switcher thumbnails, card stacks.

MEMO-REVIEW.md (Antigravity, 2026-11-29): fixed the data-loss findings (outside rename/delete, failed saves, board.json from elsewhere, rename on leave not per keystroke), paths kept inside the data folder, Windows names, the shared atomic write, md (anchors, number tags, fences, HTML, strikes), views (Ctrl+click links in auto, the render setting, the card's view), board (wheel saves once at rest, search width, resize, other-boards chip), keys (CapsLock, F1, Ctrl+T), the collapsed title, an OS lock instead of a lock file touched every 2 s, Korean typos by letters, autostart (Flatpak host path, AppImage, no console on Windows, nothing shown at login when no memo is out). Second pass (2026-11-29): the folder walk runs on a thread (a walk begun before the app's own change is dropped); windows keep their monitor by name and a logical place there, and a place off every screen is pulled into the nearest one (checked on X11); Windows live resize for every window; a tray icon (list, new memo, show/hide all, quit; GNOME needs the AppIndicator extension); Snap autostart via $SNAP_USER_DATA (snapcraft.yaml must name `autostart: glasslet-memo.desktop`). Still open:
- A same-size edit within the same millisecond is not seen (no content hash).
- Flatpak uses a filesystem grant for autostart (the Background portal would need a D-Bus dependency).
- Unverified on real desktops: GNOME/KDE/Windows placement, the tray, Windows live resize.
- Design decisions for 기현님: file name = title vs a fixed id (SUITE-PLAN), light theme or not, the lock's KEK/DEK spec, modifier-free ways to every action (CLAUDE.md one-key rule).
