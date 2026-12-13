# glasslet-cli

[한국어](README.md)

One command-line tool for the [Glasslet Suite](../../README-en.md), with a subcommand per app. It has no UI dependency and uses the same core crates and files as the apps, so a script and a window see the same history and settings.

| Subcommand | Status |
|---|---|
| `calc` | Works: formulas, units, currency, radix and bit operations, history, memory |
| `clock` | Works: the time, lunar dates and holidays, alarms, timers, stopwatches, reminders |
| `day` | Works: list, add (also from a sentence: `day quick`), edit, move and delete events, calendars, import, Google Calendar and CalDAV sync |
| `todo` | Works: add (also from a sentence with `--parse`), list by view, edit, done, subtasks, star, trash, Google Tasks sync |
| `memo` | Works: new, import, list, search, show, edit, move, tint, delete and restore memos, boards, lock, the trash, Drive sync |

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

## clock

```sh
glasslet-cli clock now --tz Europe/Paris --lunar   # the time here and elsewhere, with the lunar date
glasslet-cli clock lunar --to-solar 10.12          # a lunar date to a solar one (1900–2050)
glasslet-cli clock alarm add 07:30 --days mon-fri --skip-holidays
glasslet-cli clock alarm add 08:00 --lunar 03-15   # every year on a lunar date
glasslet-cli clock alarm next --count 5            # the coming ringings
glasslet-cli clock timer start 25m --label tea     # needs a running Clock (exit code 3 if not)
glasslet-cli clock remind "take medicine" --in 30m
glasslet-cli clock face flip                       # the clock face: analog, digital, flip, next (cycles); no word shows it
glasslet-cli clock doctor                          # is Clock running, folders, tray, sound
```

Times can be `07:30`, `7:30pm`, `0730` or `오후 7시 30분`; lengths `25m`, `1h30m`, `90s` or `1:30:00`. The start of an id is enough. `glasslet-cli clock --help` lists everything.

## day

```sh
glasslet-cli day ls --week                          # this week's events
glasslet-cli day quick "내일 3시 회의 1시간 @업무"      # one line, read like the app's quick add
glasslet-cli day add "Dentist" --at "2026-12-10 15:00" --for 1h --remind -30m
glasslet-cli day sync                               # Google Calendar or CalDAV, now
```

`glasslet-cli day --help` lists everything (calendars, repeats, lunar dates, the trash).

## todo

```sh
glasslet-cli todo add "보고서 내일 3시 @업무 #보고 !" --parse   # due, list, tag and star from the title
glasslet-cli todo ls --view today
glasslet-cli todo done <ID>
glasslet-cli todo sync                              # Google Tasks, now
```

`glasslet-cli todo --help` lists everything (subtasks, order, repeats, the trash).

## memo

```sh
echo "minutes" | glasslet-cli memo new - --title Meeting --board Work --tint forest
glasslet-cli memo ls --board Work --search meeting   # newest first; --search ranks as the app does (초성 too)
glasslet-cli memo show Meeting --raw                 # the text only
glasslet-cli memo edit Meeting "more" --append
glasslet-cli memo rm Meeting                         # to the trash; --purge deletes for good
```

| Command | Does |
|---|---|
| `new TEXT\|-` | A new memo. `--title`, `--board`, `--tint`, `--open`. `-` reads standard input |
| `import FILE...` | One memo per file (`.md`, `.markdown`, `.txt`). `--board`, `--tint` |
| `ls`, `search Q` | List and search. `--board`, `--limit`, `--conflicts`; `--search` on `ls` only |
| `show ID`, `edit ID [TEXT\|-]` | Show (`--raw`) and change (`--append`). With no text, `$EDITOR` |
| `mv ID... BOARD`, `tint ID... T` | Move to a board (`""` or `/` = the desktop); colour (autumn, forest, azalea, amethyst, ocean, grey) |
| `open [ID]` | Show it in Glasslet Memo; no ID opens the list |
| `rm ID... [--purge]`, `restore ID...` | To the trash; back from the trash |
| `trash ls`, `trash empty [--yes]` | List the trash and empty it |
| `board list\|new NAME [--in B]\|rename B NAME\|delete B [--yes]` | Boards. A board that holds memos needs `--yes` to delete; without it, the command says what it holds and exits with 3 |
| `lock ID... [--set]`, `unlock ID...` | Lock (encrypt) and unlock for good. `--set` makes the first password and prints the recovery key once |
| `lock --board B`, `unlock --board B` | Lock a board: its memos and new ones are locked |
| `lock --change-password` | A new password. Standard input: the current password on the first line, the new one on the next |
| `sync [now\|status\|google\|off\|folder PATH|default]` | Drive sync, its status, sign-in, the data folder |

- An ID is the start of a memo's id (its file name without `.md`), its path (`Work/20261213-0130.md`) or its title. Several matches exit with 2 and list the candidates. A board is its path (`Work/Meetings`) or as the app shows it (`Work › Meetings`).
- Locked memos: `show`, `edit`, `lock` and `unlock` read the password from the first line of standard input with `--password-stdin` (never from an argument). The rest of standard input is the text for `edit ID -`. `new` and `mv` into a locked board need `--password-stdin` too.
- `--data-dir DIR` (or `GLASSLET_MEMO_DIR`) picks another data folder. Exit code `3`: stopped by a safety check; `4`: a locked memo with no or a wrong password.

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
