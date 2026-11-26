# Roadmap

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
- [x] Tints: Glasslet's 4 plus QCalc's 9 themes as glass (default, azalea, autumn, forest, ocean, amethyst, slate, grey, high contrast); QCalc `themes.currentTheme` imports
- [x] Settings (`o` or the header): tint, number format per mode (QCalc `numberFormatPerCalculator`), grouping, digits per group, decimal places, history text size, key letters on keys (QCalc `showButtonAddedLabel`), always on top (not on Wayland, as QCalc), start at 0 (QCalc `initPanel`; otherwise the last number comes back), export settings + history JSON, import from the clipboard, reset (choose twice)
- [x] History: copy the whole line (`=` button: expression = result, memo)
- [x] Settings → Keyboard shortcuts (current mode, from the tables) and About
- [ ] Theme editor (own tints) and QCalc `userThemes`
- [ ] Dark/light mode: Glasslet is always glass on dark; QCalc's `darkMode` is read but not used
- [x] Korean and English (기현님: these two first): every interface string, key names for screen readers, errors, help, and QCalc's unit, category and currency names; Settings → Language: system / 한국어 / English; QCalc `useSystemLocale`/`locale` import
- [ ] The other eight languages (ja zh hi de es fr pt ru): unit and currency names are in already; interface strings fall back to English

## Layout (기현님, 2026-11-26): QCalc's arrangement, Glasslet's look
- [x] Narrow window: ≡ menu, mode tabs, history and settings buttons; pages (history, settings, help, about) replace the calculator, ← goes back
- [x] Wide window (≥ 660px, as QCalc): calculator and a page side by side, history by default; ? ⓘ ⚙ ✕ in the page header
- [x] Compact result field with the expression above and QCalc's Digital-7 Mono for numbers (units, symbols, base marks in the normal font); converter selections and a second result field below
- [x] Keys show the shift label small on top (QCalc `showButtonAddedLabel`, `;`), lit while shifted
- [x] QCalc shortcuts: `,` grouping on/off, `[` `]` decimal places, `;` added labels, `q` quits, Alt+T/I/N; `,` is no longer a decimal point and `q w e` need Shift as in QCalc
- [x] Help and About pages written for Glasslet in Korean and English
- [x] Closer to QCalc (compared with QCalc 0.13.7 screenshots at 400 and 860px): header bands with QCalc's Material icons (tabs, history, settings, ? ⓘ, 🔍 ⤓ ⤒ 🗑), compact result field, select boxes with captions and a swap icon, settings page with toggles, selects, stepped sliders and the reset/export/import group in QCalc's order, history empty state and text-size button, help with three expandable sections and calculator buttons, about with developer/license/GitHub rows
- Digital-7 Mono (Style-7) is "freeware for personal use", as in QCalc; check before any commercial distribution

- [x] Transitions as QCalc (Settings → Screen transitions, on by default): modes slide 180ms in their direction, history fades and other pages slide in from the right 220ms, back in a narrow window the calculator comes in from the left, narrow ↔ wide eases the split
- [x] Lists (units, currencies, tints, functions) sit over the keypad only, so the result stays visible; wide: half the width, centered
- [x] ≡ is a drop-down menu (modes, history, settings, help, about; ↑ ↓ Enter Esc)
- [x] Select boxes show a list icon when they open a list and a loop icon when they cycle (bases, word size, opacity, language)
- [x] Mode change swipes both faces: the old one leaves as the new one comes; with transitions off nothing flashes

## Liquid glass (기현님, 2026-11-26; docs/slint-research.md §3)
- [x] An OpenGL underlay (glow, through Slint's rendering notifier) paints the background procedurally and bends it through each key and panel: rounded-rectangle height field, refraction at the rim, dispersion, Fresnel rim, top-left highlight, soft shadow, 1px antialiasing; Slint draws labels on top
- [x] Settings → Liquid glass (on by default); without a shader (software renderer) the drawn glass stays
- [ ] Refract the ghost face during a mode swipe, the page panel and the select boxes
- [x] KDE Plasma: ask KWin to blur behind the window (`_KDE_NET_WM_BLUR_BEHIND_REGION`); untested on KDE
- [ ] GNOME: the desktop behind the window is only seen through the opacity; GNOME gives apps no blur request (기현님 to choose: own small extension or Blur my Shell)
- [ ] Windows (explored, not built): blur behind via DWM Acrylic (Win11 22H2+) or `SetWindowCompositionAttribute` (Win10), e.g. the `window-vibrancy` crate on the winit handle; some Win11 builds stutter on drag/resize. Refracting the desktop itself would need capture with our window excluded (`WDA_EXCLUDEFROMCAPTURE`, Win10 2004+) fed to the shader: possible, heavy. macOS: vibrancy through the same crate
- Size: 14.6 MB

## Window (기현님, 2026-11-26)
- [x] In a Wayland session Glasslet runs on XWayland (always on top needs it; nothing else differs); `GLASSLET_WAYLAND=1` keeps native Wayland; the X11 scale leaves out GNOME's text scaling
- [x] Frameless, rounded (22px), truly translucent glass (window alpha, no blur); own title bar: drag, opacity slider (30–100%), tint drop-down with swatches, ◇ always on top, minimize, close; resize from edges and corners
- [x] FemtoVG renderer with software fallback (`SLINT_BACKEND` overrides)

## Accessibility (before 1.0)
- [ ] Have the screen reader announce each result. Slint has no live region, so check AccessKit announcements or a platform fallback such as ATK `announcement`, which is what QCalc uses on Linux.
- [ ] Verify every key and the display with Orca and NVDA.
- [ ] Respect reduced-motion.

## Distribution
- [ ] Windows installer, deb/rpm, Flatpak (`io.github.from104.glasslet`), Snap, winget
- [ ] Android, which Slint supports
- [ ] Choose the Slint license: royalty-free (attribution in About) or GPLv3

## Known follow-up from QCalc
- QCalc 0.13.7 deletes an unrelated history record on `5 × %`. Glasslet already fixes this: `percent()` only replaces a record it just made.
- QCalc returns NaN for odd roots of negatives (`-8 ⁿ√ 3`); Glasslet gives −2.
- QCalc's `tan 90°` shows a huge number; Glasslet reports "Result is undefined".
- After π, MR or MS, QCalc appends the next digit to the shown number; Glasslet starts a new number, as after any result.

Full feature inventory and phase plan: `docs/PORT-PLAN.md`.
- QCalc's radix prefixes were shifted by one (decimal showed `0x`, hex nothing); Glasslet uses `0b` `0o` `0x`.
