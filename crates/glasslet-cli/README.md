# glasslet-cli

[한국어](README-ko.md)

One command-line tool for the [Glasslet Suite](../../README.md), with a subcommand per app. It has no UI dependency and uses the same core crates and files as the apps, so a script and a window see the same history and settings.

| Subcommand | Status |
|---|---|
| `calc` | Works: formulas, units, currency, radix and bit operations, history, memory |
| `memo`, `todo`, `day`, `clock` | Come with their apps; today they answer that they are planned |

## calc

```sh
glasslet-cli calc "2^64+1"              # 64-digit formula
glasslet-cli calc unit 10 km mi         # unit conversion (`unit ls` lists them)
glasslet-cli calc cur 100 USD KRW       # currency (`cur update` refreshes the rates)
glasslet-cli calc radix ff --to 2       # bases; `radix bit and 12 10` for bit operations
glasslet-cli calc history ls            # history, trash and restore (`--purge` deletes for good)
glasslet-cli calc memory set 42         # the memory Calc's MS/MR use
echo "sin(30)+cos(60)" | glasslet-cli calc --json
```

`-s` saves a calculation to the history, `-m <text>` adds a memo, `--lines` evaluates each line from stdin. `glasslet-cli calc --help` lists everything.

## Common to every subcommand

- `--json` for machine-readable output, `--config-dir <DIR>` for another Suite config root.
- Input can come from stdin (`-` or a pipe).
- Exit codes: `0` ok, `1` error, `2` wrong usage.
- A delete moves to the trash and `restore` brings it back; only `--purge` deletes for good.

## Build

```sh
cargo run --profile fast -p glasslet-cli -- calc "1/3"
cargo build --release -p glasslet-cli    # target/release/glasslet-cli
```
