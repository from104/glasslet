# Contributing to Glasslet

[한국어](CONTRIBUTING.md)

Thank you for helping. Start with [DEVELOP-en.md](DEVELOP-en.md) for building, testing and the code layout.

## Translations

Glasslet is in Korean and English. Japanese, Chinese, Hindi, German, Spanish, French, Portuguese and Russian already have unit and currency names; their interface strings are still missing and fall back to English.

### Where the text lives

| File | What |
|---|---|
| `crates/glasslet-calc-core/src/i18n/strings.tsv` | every interface string: the English text is the key, then one column per language (`en ko ja zh hi de es fr pt ru`) |
| `crates/glasslet-calc-core/src/i18n/names.tsv` | unit categories, units and currency names, by id (`cat.length`, …) |
| `crates/glasslet-calc/docs/help-<lang>.md` | the help page |
| `crates/glasslet-calc/docs/tips-<lang>.md` | the short tips, one per `%%` block |

Both tables are tab-separated text; keep the tabs. `{}` stands for a value and must stay in the translation as often as in the English. `\n` is a line break in a toast.

### Change a translation
1. Find the English text in the first column of `strings.tsv`.
2. Edit the cell in your language's column.
3. Run `cargo test`; `tables_are_complete` checks that every row has Korean and that the `{}` count matches.

### Add a language
1. Fill the language's column in `strings.tsv` (and check `names.tsv`).
2. Add `help-<lang>.md` and `tips-<lang>.md`, and register them in `HELP` and `TIPS` in `crates/glasslet-calc/src/docs.rs`.
3. Add the code to `OFFERED` in `main.rs` so Settings → Language lists it.
4. Build and look at every page; some languages need more room.

## Accessibility

Glasslet is built for people with disabilities who use screen readers, switches and the like. Keep it that way:

- Every interactive element has `accessible-role` and `accessible-label` (and `accessible-action-default` when it can be pressed). Keys speak their function (`spoken` in `keys.rs`), not their glyph.
- Results that change by themselves are live regions: the completed result and the toasts use `accessible-live-region`.
- Every feature works from the keyboard, and one key is better than a combination. Do not break existing shortcuts; add tests (Calc keyboard text: `crates/glasslet-calc-core/src/keys.rs`).
- Dialogs take the keyboard focus when they open and give it back when they close; `Esc` closes them.
- Motion follows Settings → Screen transitions: animations use the window's `fade`/`motion` values, so turning it off stops them.
- Check contrast on every tint, including High contrast.

## Bugs and feature requests

Please open an issue in the project's tracker with:
- what you did, step by step, and which keys you pressed,
- what you expected and what happened,
- your system (OS, desktop, Wayland or X11) and the Glasslet version or commit.

If QCalc behaves differently, say so; QCalc's behaviour is the reference unless it is a bug.
