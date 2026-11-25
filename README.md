# Glasslet

A small, fast calculator that looks like a pane of glass.

![Glasslet in its four tints: aurora, ember, lagoon and dusk](docs/screenshot.png)

Glasslet is the successor of [QCalc](https://github.com/from104/qcalc).
It is written entirely in Rust, and its UI is built with [Slint](https://slint.dev).

- **Small:** one 11.6 MB executable (4.5 MB compressed) and no web engine.
- **Fast:** about 24 MB of memory, and the software renderer needs no GPU.
- **Precise:** decimals keep 64 significant digits, so `0.1 + 0.2` is exactly `0.3`.
- **The same everywhere:** the glass is drawn by the app, not by the desktop. It looks the same on every OS.

## Status

This is an early version. It has QCalc's basic calculator:
- `+ − × ÷`, `%` after `×` or `÷`, `x²`, `√x`, `1/x`, `±`
- backspace, clear, and the last three calculations

Radix, unit, currency and formula modes are still to come. See [ROADMAP.md](ROADMAP.md).

## Keys

| Key | Action |
|---|---|
| `0`–`9`, `.` | type a number |
| `+ - * /` | operators |
| `Enter`, `=` | equals |
| `Backspace` | delete one digit |
| `Delete`, `Esc` | clear |
| `u` `i` `j` `k` `l` | x², √x, ±, %, 1/x |
| `t` | next tint |

## Build

```sh
cargo run                    # debug
cargo test                   # engine and key-map tests
cargo build --release        # target/release/glasslet
```

You need Rust 1.88 or newer. On Linux you also need fontconfig and freetype; most desktops already have them.

## Layout

| Path | What it is |
|---|---|
| `crates/glasslet-core` | The engine: number entry, operations, history and display rounding. It has no UI dependency. |
| `crates/glasslet` | The app: `ui/app.slint` is the view, and `src/main.rs` connects it to the engine. |

## License

The Glasslet code is under the [MIT](LICENSE) license.
Slint has its own licenses: GPLv3, royalty-free with attribution, or commercial. Which one Glasslet ships under is not decided yet.
