# Glasslet Todo

[한국어](README.md)

A to-do list with the look, keys and mouse of Google Tasks, drawn as glass. It is part of the [Glasslet Suite](../../README-en.md). First version, in Suite 0.4.0.

Tasks are kept in plain files on your PC, and Google Tasks is a mirror you can switch on.

## Features

- **Lists and tasks.** Many lists, each with a tint. A task has a title, a note (two lines show in the row), a due date and time, a reminder and a star. Subtasks go one level deep.
- **Rows as in Google Tasks.** The due date is a chip with a clock (overdue ones turn red: "6 days ago"). A press on the chip opens the date picker, as in Google Tasks; a right press opens the row's menu. A *Create* button, *All tasks*, *Starred tasks* and the filters (today, upcoming, overdue, finished) sit in the side bar, with a checkbox per list.
- **Sort orders.** In a list's `⋯` menu: my order, date, starred first, recently added, title. Drag a row to reorder it, and drag right to make it a subtask.
- **Quick add.** Type `보고서 내일 3시 @업무 #보고 !` and the due, list, tag and star are read from the sentence. Put the title in quotes to keep it as text.
- **A wide window is a board.** Every ticked list is a column, and you drag a task from one column to another (its subtasks go along). Filters and search apply to every column.
- **A narrow window shows one list.** The panel button at the top left (or `L`) slides in the lists and filters; picking a list closes it.
- **Share in.** "Todo" in the Android share sheet and over selected text, and `glasslet-todo --add [-|TEXT] [--title T]`. Shared text becomes one task at once (title = the share's subject or the first line, note = the rest or the link), in the list on screen or else the default list, with its details open. Undo works. Received under a filter view (Today and others), the filter is cleared and the list shows.
- **Reminders ring in [Glasslet Clock](../glasslet-clock/README-en.md).** `B` sets one for a task with a due time.
- **Trash with Undo.** A deleted task goes to the trash for 30 days. `U` or `Ctrl+Z` takes it back, 20 steps.
- **Search.** `/` searches the lists shown, with Hangul initials too.
- **Google Tasks mirror.** Lists, titles, notes, dates, done, subtasks and order show in Google Tasks, Calendar and Gmail, from one or more Google accounts. Google keeps only the date of a due. Tags, stars, repeat rules, reminders and due times stay here. Asking for the Google Tasks permission is done only by Todo, so the other apps' sign-in stays free of it.
- **Drive sync.** Todo's own data syncs through Google Drive's app data folder between your PCs, with merge rules for edits made on two of them. `F5` syncs now.
- **Day shows what is due.** Tasks with a due date appear in [Glasslet Day](../glasslet-day/README-en.md) and can be ticked there.
- **Repeats** keep one open occurrence, and finishing it rolls the task to the next date. For now they are set from the command line (`glasslet-cli todo add --repeat`); a sheet for it in the app comes in a later version.
- **Settings, trash and help** open as dialogs inside the window. `F11` goes full screen. The square title bar button and a double click on the title bar maximize the window (panels and the task bar stay).
- Six tints, light or dark, Korean and English.

## Keys

| Key | Does |
|---|---|
| `N` | new task |
| `/` | search |
| `L` | lists and filters panel (narrow window) |
| `1` … `6` | today, upcoming, overdue, finished, all, starred |
| `↑` `↓` `Home` `End` | pick a task |
| `Enter`, `F2` | edit the title; `Enter` again adds one below |
| `E` | details |
| `Space` | done / not done |
| `Delete` | to the trash |
| `Tab` `Shift+Tab`, `]` `[` | make a subtask, back to the top level (while typing a title: `Tab` `Shift+Tab`) |
| `A` | add a subtask |
| `Ctrl+↑↓` | move one place; `Ctrl+Shift+↑↓` to the top or bottom |
| `D`, `B`, `S` | due, reminder, star |
| `M`, `G` | move to a list, go to a list |
| `U`, `Ctrl+Y` | undo, redo |
| `?`, `F1` | help |
| `Ctrl+,` | settings |
| `F11`, `F5`, `Esc` | full screen, sync now, close the top thing |

Every action has one key. Sticky keys work: press Alt or Ctrl, then the key. `F1` lists them all.

## Run

```sh
cargo run --profile fast -p glasslet-todo
```

Tasks live in `~/.local/share/glasslet/todo/` (a file per list under `lists/`, the trash under `trash/`); `GLASSLET_TODO_DIR` or Settings move them. Settings are in `~/.config/glasslet/todo/`. [`glasslet-cli todo`](../glasslet-cli/README-en.md#todo) adds, lists, edits, ticks and syncs the same tasks from a script.

On Android it is `mobile/todo` ([MOBILE-BUILD.md](../../docs/MOBILE-BUILD.md)): a phone gets one list, and a window 600 dp or wider (a tablet, an open foldable) gets the desktop layout.

## Not checked yet

Checked on a headless Linux desktop, a Windows 11 VM and the Android emulator. Not yet: sign-in and sync with a real Google account (Drive and Google Tasks, and with several accounts), dragging by touch on a real tablet, and Todo on GNOME, KDE and a real Windows PC.

## Build

```sh
cargo build --release -p glasslet-todo    # target/release/glasslet-todo
```

The logic is in `glasslet-todo-core` and the sync in `glasslet-todo-sync`; both have no UI and are unit-tested. The design is [TODO-DESIGN.md](../../docs/TODO-DESIGN.md) and [TODO-SYNC-DESIGN.md](../../docs/TODO-SYNC-DESIGN.md) (Korean).
