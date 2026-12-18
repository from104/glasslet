# Glasslet Calc

[한국어](README.md)

A keyboard-first calculator that looks like a pane of glass, part of the [Glasslet Suite](../../README-en.md).

![Glasslet Calc in a wide window: unit mode beside the history](../../docs/screenshot.png)

Glasslet Calc is the successor of [QCalc](https://github.com/from104/qcalc). It does everything QCalc 0.13.7 does, with QCalc's layout and keys, in one native program written in Rust with a [Slint](https://slint.dev) interface. There is no web engine inside.

## Why Glasslet Calc

- **Everything from the keyboard.** Every key, mode, page and list has a one-key or short shortcut, because it was built for people with disabilities.
- **Precise.** Numbers keep 64 significant digits, so `0.1 + 0.2` is exactly `0.3`.
- **One file.** The release build is a single 15 MB executable.
- **Glass you can see through.** The window is frameless and translucent, with six tints (the same as Memo's) and an opacity slider. The glass is drawn by the app, so it looks the same on every desktop.
- **Your QCalc data.** Glasslet Calc reads and writes QCalc's settings JSON and history CSV.

## Features

### Five calculators

| Mode | What it does |
|---|---|
| Calculator | `+ − × ÷`, `%`, `x²`, `√x`, `1/x`, `±`, and on the shift layer `xⁿ`, `ⁿ√x`, `10ⁿ`, `x%y`, `x!`, `sin`/`cos`/`tan` (degrees), `int`, `frac`, π, φ, e, π/2, ln 10, ln 2 |
| Unit | QCalc's 16 categories and 175 units. Temperatures convert exactly. Quick keys `×2 … ÷1000`. |
| Currency | QCalc's 340 currencies. Rates come from Frankfurter, with fawazahmed0 (and its jsDelivr copy) as a fallback, at most every 12 hours. A built-in snapshot covers offline starts. Quick keys `+5 … −100`, `×10 … ÷1000`. |
| Radix | Bases 2, 8, 10 and 16, word sizes ∞/4/8/16/32/64, `<<` `>>` `AND` `OR` `XOR` `NOT` `NAND` `NOR` `XNOR`, and A–F on the shift layer. |
| Formula | A whole expression at once: `+ − × ÷ ^ % !`, parentheses, implied multiplication (`2pi`), `@` (the current number), `$` (memory), `deg`/`rad`, π e φ τ, and 26 functions (`sqrt`, `nthRoot`, `log`, `gcd`, `round`, `sin`, `asin`, …). `?` lists them. |

### Result fields
- The line above the number shows the calculation just done (`12 + 3 =`), or the first number while you type the second. The field keeps its height.
- The pending operator shows as an icon. A chip shows that memory is in use; a press on it shows the memory for 3 seconds.
- A click or right click on a field opens **Copy displayed result**, **Copy result number** and **Paste**. Pasting into the converted field converts back.
- Long numbers shrink to fit, and hovering shows the whole number.

### Keys
- **Shift:** `'` once shifts the next key, twice locks it. Shift functions show small above each key, or swap in when that is turned off.
- **Long press:** holding a key for 0.6 s runs the other layer's function, which then shows over the key for a second.
- **Hover:** after half a second a tooltip shows the key's shortcuts.
- A key that cannot be used in the current base says so.

### History
- Every calculation is kept with its local time (`2026-11-27 00:42:05.441`), up to 100.
- Each record has a menu (right click, long press or ⋮): copy the memo, the shown result, the bare number, the time or the formula; load it into the main field, the converted field or the formula field; delete it. A delete can be undone from the toast for 8 seconds.
- Memos, search over memo, calculation and time with the matches marked, a back-to-top button, and three text sizes.
- Export to CSV, import from CSV, and clear everything (each import or clear asks first).

### Everything else
- Toasts at the top for every result of an action: done, error, or warning with Undo.
- Short tips at start (QCalc's 15 tips), which can be turned off.
- A narrow layout and, from 660 px, a wide one with the history beside the keys.
- Screen transitions that can be turned off, and fades on menus, dialogs and tooltips.
- Korean and English, chosen from the system or in Settings.
- Screen readers: every key and field has a name, and a completed result is announced.
- Always on top.

## Keyboard shortcuts

### Everywhere

| Key | Action |
|---|---|
| `←` `→`, `Ctrl+PgUp` `Ctrl+PgDn`, `Ctrl+Tab` | previous / next mode |
| `Ctrl+1` … `Ctrl+5` | calculator, unit, currency, radix, formula |
| `F1` `F3` `F4` | help, settings, history |
| `F5` `F6` | sync now, tips |
| `Ctrl+,` | settings |
| `Esc` | close the page, list or menu |
| `y` | history |
| `o` | settings |
| `p` | next tint |
| `;` | show or hide the shift labels on keys |
| `,` | grouping on or off |
| `Alt+,` | 3 or 4 digits per group |
| `[` `]` | fewer or more decimal places |
| `Alt+t` | always on top |
| `Alt+i` | start at 0 |
| `Alt+n` | a number format per mode |

### Calculator

| Key | Action | Shift key | Action |
|---|---|---|---|
| `0`–`9` `.` | digits | `z` `x` `c` | π, φ, e |
| `+` `-` `*` `/` | operators | `a` `s` `d` | π/2, ln 10, ln 2 |
| `Enter` `=` | equals | `r` `t` | xⁿ, ⁿ√x |
| `Backspace` | delete a digit | `f` `g` `h` | 10ⁿ, x%y, x! |
| `Delete` | clear | `Q` `W` `E` | sin, cos, tan |
| `u` `i` `j` `k` `l` | x², √x, ±, %, 1/x | `v` `b` | int, frac |

`%` after `×` or `÷`: `a × b %` takes b percent of a, `a ÷ b %` gives a as a percent of b.

### Memory

| Key | Action |
|---|---|
| `Ctrl+Enter` | MS (save) |
| `Ctrl+Backspace` | MR (recall) |
| `Ctrl+Delete` | MC (clear) |
| `Ctrl++` `Ctrl+-` `Ctrl+*` `Ctrl+/` | M+ M− M× M÷ |

`'` then a key also reaches the shift key in its place, so `'` `Delete` is MC.

### Unit, currency and radix

| Key | Action |
|---|---|
| `#` | unit category / update rates / word size |
| `<` `>` | choose the source / target |
| `\` | swap (the converted value becomes the number) |
| `Alt+\` | show or hide the unit, symbol or base mark |
| `Ctrl+\` | base mark as prefix or suffix |
| `f g h`, `Q W E`, `a s d`, `z x c` | the quick keys on the shift layer (×2, ÷2, ×10, ÷10 …; +5, −5 in currency) |
| radix: `u` `i` `j` `k` `l` | x<<y, x>>y, AND, OR, XOR |
| radix shift: `r` `t` `f` `g` `h`, `Q` `W` `E`, `a s d z x c` | x<<1, x>>1, x<<4, x>>4, NOT, NAND, NOR, XNOR, D E F A B C |

In the lists, type to search, `↑` `↓` to move, `Enter` to choose, `*` to star a favourite and `Esc` to close.

### Formula

| Key | Action |
|---|---|
| `Space` | edit the formula |
| `Enter` | calculate |
| `↑` `↓` (while editing) | earlier formulas |
| `?` | functions and constants |
| `@` `$` | the current number, the memory |
| `Esc` | leave the editor |

### Clipboard

| Key | Action |
|---|---|
| `Ctrl+C`, `Ctrl+Insert` | copy the shown result |
| `Ctrl+V`, `Shift+Insert` | paste a number |
| `Alt+C`, `Alt+Insert` | copy the converted result |
| `Alt+V` | paste into the converted field |

### History

| Key | Action |
|---|---|
| `Ctrl+F` | search |
| `Ctrl+Z` | undo the last delete |
| Click, `Ctrl`+click, `Shift`+click, `Ctrl+A` | pick history records (`Delete` deletes them, `Esc` lets go); double click puts the number in |
| `Ctrl+[` `Ctrl+]` | smaller / larger text |
| `↑` `↓`, `PgUp` `PgDn`, `Home` `End` | scroll |

## Install

Calc comes in the Glasslet Suite packages on each GitHub release: deb and rpm (`glasslet-suite`), Flatpak and a Windows MSI. There is no macOS package. See [Packages](../../README-en.md#packages).

Or build and run it from source:

```sh
cargo run --profile fast -p glasslet-calc   # quick everyday build
cargo build --release -p glasslet-calc       # target/release/glasslet-calc
```

### From the command line

`glasslet-cli calc` gives the same engine, history and rates without a window: `glasslet-cli calc "2^64+1"`, `calc unit 10 km mi`, `calc cur 100 USD KRW`. See [glasslet-cli](../glasslet-cli/README-en.md).

On Linux you need the usual desktop libraries (fontconfig, freetype, xkbcommon, OpenGL). In a Wayland session Glasslet Calc runs through XWayland, so that always-on-top works; set `GLASSLET_WAYLAND=1` to run natively.

Settings, history and saved rates live in `~/.config/glasslet/calc` (`%APPDATA%\glasslet\calc` on Windows, `~/Library/Application Support/glasslet/calc` on macOS). `GLASSLET_CONFIG_DIR` moves the `glasslet` folder elsewhere. Exports go to your Downloads folder.

## Contributing

See [CONTRIBUTING-en.md](../../CONTRIBUTING-en.md) for translations, accessibility and bug reports, and [DEVELOP-en.md](../../DEVELOP-en.md) for building and the code layout. Changes are listed in [CHANGELOG-en.md](../../CHANGELOG-en.md), plans in [ROADMAP-en.md](../../ROADMAP-en.md).

## License

The Glasslet code is under the [MIT](../../LICENSE) license. Glasslet uses [Slint](https://slint.dev) under its Royalty-free License 2.0, so the About page shows "Made with Slint". The result font, Glasslet LCD, is made from [DSEG](https://github.com/keshikan/DSEG) and is under the SIL Open Font License 1.1. The other third-party works are in [docs/LICENSES.md](../../docs/LICENSES.md).
