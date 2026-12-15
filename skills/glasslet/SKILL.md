---
name: glasslet
description: Drive the Glasslet Suite (Calc, Clock, Day, Todo, Memo) through glasslet-cli. Use to calculate or convert units and currency, read or add calendar events, add, list or finish tasks, write or search sticky memos, set alarms, timers and reminders, or check Korean lunar dates and holidays, on a computer where Glasslet is installed. 트리거 - 글래슬릿, 계산, 단위 변환, 환율, 일정, 캘린더, 할 일, 투두, 메모, 알람, 타이머, 리마인더, 음력, 공휴일.
---

# Glasslet Suite CLI

`glasslet-cli` is the scripting interface of the Glasslet Suite. It uses the same files as the
apps, so what it writes shows up in the open windows, and synced data goes to Google like an
edit in the app. Treat it as the user's real calendar, tasks and notes.

## Find the binary

Try in this order and keep the first that prints a version:

1. `glasslet-cli --version` (deb, rpm, tar, Windows MSI put it on the PATH)
2. `flatpak run --command=glasslet-cli io.github.from104.glasslet --version` (Flatpak)
3. `target/release/glasslet-cli` or `target/debug/glasslet-cli` inside a source checkout

Android has no CLI. Below, `glasslet-cli` stands for whichever one worked.

## Rules

- **The installed help is the truth.** Run `glasslet-cli <app> --help` or
  `glasslet-cli <app> <command> --help` before using a command you have not used in this
  session. From 0.4.2 `-h`/`--help` anywhere prints help and runs nothing (a text
  that is `--help` goes in by standard input, `-`); in 0.4.1
  and older some commands took `--help` as an argument and acted (`day quick --help` added an
  event), so read the app help instead there. `references/` holds a snapshot of the help of the
  source tree; an older install may lack some commands (memo writing commands came after
  0.4.0; `memo hide`, `memo key`, `memo lock --new-key|--key|--new-recovery|--titles`,
  `memo import --jsonl`, `--created`, `clock timer rm`, `day|todo maximize` and `sync pause`
  in 0.4.2; a key made in 0.4.2 locks memos as GLK2, which 0.4.1 and older cannot open). An unknown command exits 2: check `glasslet-cli --version`.
- **Use `--json`** and read fields from it, not from the text output. It goes before or after
  the app name (`glasslet-cli --json todo ls`, `glasslet-cli todo ls --json`).
  From 0.4.2 every list is `{"v": 1, "items": [...]}`: read `.items[]`
  (`glasslet-cli clock alarm ls --json | jq '.items[]'`). In 0.4.1 and older clock lists were
  bare arrays and other lists used named keys (`records`, `boards`, `accounts` …).
- **Ids:** the start of an id is enough. Several matches exit with code 2 and list the
  candidates; pick one and run again, do not guess.
- **Dates and times:** prefer `2026-12-24 15:00` (24-hour). An hour alone (`3시`) is read by a
  rule and prints a note to stderr; `--strict` (day, todo) makes that exit 2. Korean phrases
  (`내일`, `다음주 월`, `오후 3시`) work.
- **Check before writing:** `day add`, `day quick`, `day import`, `todo add`, `clock alarm add`
  take `--dry-run`. Use it when the input came from free text, then show the user what will be
  made.
- **Deletes go to the trash.** `rm` is undone by `restore`. Report the id so it can be restored.
- **Exit codes:** 0 ok, 1 error, 2 usage or ambiguous id, 3 depends on the app: for `clock
  timer` and `clock stopwatch` the Clock app is not running (start it, or `--start-app`); for
  `memo`, `sync`, `todo sync` a safety check stopped it. 4: a locked memo without its password.
  Read stderr and tell the user; do not retry with a bypass flag.
- **Locked memos:** `ls` shows `"locked": true` and only the title. Never ask for, store or guess
  the password. Only when the user gives it for this task, pass it on standard input with
  `--password-stdin` (the first line), never as an argument.
- **A locked memo's first line is not secret.** Its `# title` line stays plain text on disk and
  on Google Drive unless titles are hidden (`memo lock --titles hide`). Never put a password,
  card number or key in a title or first line. A write that leaves a title plain warns on
  stderr and in JSON `"warnings"`; stop and tell the user. Board names and memo ids are plain
  too.
- **Bulk writes:** run `glasslet-cli sync pause --for 1h` first and `glasslet-cli sync resume`
  after checking the result, so the automatic sync does not upload a half-done state. Make
  many memos with one `memo import --jsonl` (one password for all lines, `"created"` keeps the
  original date); it checks every line before writing and makes nothing on a bad line.
- **Testing on your own:** point `GLASSLET_CONFIG_DIR`, `GLASSLET_STATE_DIR`,
  `GLASSLET_DATA_DIR` and `GLASSLET_MEMO_DIR` at an empty folder. Memo does not follow
  `GLASSLET_DATA_DIR`; without `GLASSLET_MEMO_DIR` it reads and writes the user's real memos.
  `<app> doctor` prints the folders in use.

### Ask the user first

Never run these without the user's explicit yes for that action:

- Permanent deletion: `--purge`, `trash empty`, `history clear`.
- Bypassing a safety stop: `--allow-deletes`, `--join-account`, `--yes` on `memo board delete`.
- Anything that opens a browser sign-in or changes accounts: `sync google`, `memo sync google`,
  `google add|again|remove|drive`, `day account add|rm`, `todo sync tasks on`, `sync off`,
  `memo sync off`, `memo sync folder`.
- `clock snooze-all` (silences every alarm).
- `memo lock`, `memo unlock` (unlock writes the plain text back to disk).

Reading (`ls`, `show`, `search`, `status`, `doctor`, `next`) and ordinary adds and edits the
user asked for need no extra confirmation.

## Tasks by app

### calc (64-digit precision)

```sh
glasslet-cli calc --json "2^64+1"             # {"expression":…,"result":"18446744073709551617"}
glasslet-cli calc unit 10 km mi               # `calc unit ls` lists units
glasslet-cli calc cur 100 USD KRW             # rates may be old: `calc cur update` refreshes
glasslet-cli calc radix ff --to 2             # bit ops: `calc radix bit and 12 10`
printf '1+1\n2*3\n' | glasslet-cli calc --lines --json
```

Use calc for exact arithmetic instead of computing in your head. Do not add `-s` (saves to the
user's history) unless asked.

### day (calendar) and agenda

```sh
glasslet-cli day ls --week --json                     # also --today, --month, --from/--to
glasslet-cli agenda --today --json                    # events and Todo due dates together
glasslet-cli day quick "내일 3시 회의 1시간 @업무" --dry-run
glasslet-cli day add "Dentist" --at "2026-12-20 15:00" --for 1h --remind -30m
glasslet-cli day mv ID --at "2026-12-21 10:00"
glasslet-cli day rm ID                                # a repeat: ID@OCCURRENCE --scope this|all
```

`@name` in quick add is a calendar, `#name` a tag. JSON `end` is exclusive.

### todo

```sh
glasslet-cli todo ls --view today --json              # today|upcoming|overdue|done|starred|all
glasslet-cli todo add "보고서 내일 3시 @업무 #보고 !" --parse --dry-run   # due, list, tag, star
glasslet-cli todo add "Buy milk" --due 2026-12-14 --list 개인   # the list must exist: todo list ls
glasslet-cli todo done ID
glasslet-cli todo edit ID --due "+3d"
```

Without `--parse` the title is taken as written. `-` reads one task per line from stdin.

### memo (sticky notes, Markdown files)

```sh
glasslet-cli memo ls --json                            # newest first
glasslet-cli memo search "회의" --json                 # 초성 works too
glasslet-cli memo show ID --raw
glasslet-cli memo new "text" --board 업무              # "-" reads stdin
glasslet-cli memo edit ID "more" --append
```

A memo id is its file name without `.md`; its title or path also works. Never call
`memo edit` without TEXT or `-`: it opens `$EDITOR` and waits.

### clock

```sh
glasslet-cli clock now --tz Europe/Paris --lunar
glasslet-cli clock lunar 2026-12-01                    # solar → lunar (1900–2050)
glasslet-cli clock holidays --year 2027 --json
glasslet-cli clock alarm add 07:30 --days mon-fri --skip-holidays --dry-run
glasslet-cli clock remind "take medicine" --in 30m
glasslet-cli clock timer start 25m --label tea         # exit 3: Clock is not running
```

### sync

`glasslet-cli sync status` and `<app> sync status` only read. `sync now` sends local changes to
Google; run it when the user asks.

## Commands not covered above

Read the matching file in `references/` (overview, calc, clock, day, todo, memo, sync), then
confirm with the installed `--help`.
