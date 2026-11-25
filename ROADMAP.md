# Roadmap

Glasslet takes over from QCalc (Quasar/Tauri, `github.com/from104/qcalc`).
Each item is checked against QCalc's behaviour and tests, which are the oracle.

## 0.1: basic calculator (now)
- [x] Engine port: entry, `+ − × ÷`, `%`, `x²`, `√x`, `1/x`, `±`, history
- [x] 64-digit decimals, overflow guard, display rounding
- [x] Glass UI with four tints, keyboard shortcuts
- [ ] Copy the result (Ctrl+C) and paste a number (Ctrl+V)
- [ ] Remember the tint and window size

## 0.2: QCalc parity
- [x] Shift layer in the engine: `n!`, `10ˣ`, `int`, `frac`, `sin`/`cos`/`tan`, `xʸ`, `ʸ√x`, `mod`, constants π π/2 e φ ln2 ln10, quick `×10`-style keys (engine only, for the unit/currency modes)
- [x] Memory in the engine: MS, MR, MC, M+, M−, M×, M÷
- [x] Shift key `'` (twice = lock), QCalc letters work directly (`q w e` = sin cos tan), `'` + base key reaches the key in the same place (`'` Delete = MC), Ctrl memory shortcuts kept; tint moved to `p` and the header
- [ ] Scrollable history panel
- [ ] Radix mode (2/8/10/16, word size, bit operations)
- [ ] Unit and currency conversion
- [ ] Formula mode (expression parser in Rust)
- [ ] 10 languages, the same as QCalc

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
