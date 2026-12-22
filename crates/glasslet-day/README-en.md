# Glasslet Day

[한국어](README.md)

A glass calendar with the views, keys and mouse of Google Calendar, part of the [Glasslet Suite](../../README-en.md). First version, in Suite 0.4.0.

Each event is a plain `.ics` file and each calendar is a folder, so khal, git or `cat` can read them without Glasslet.

## Features

- **Views.** Day, 4 days, week, month and a list. The month reads as a table. On the time grid you drag an event to move it, stretch its bottom edge to change its length, or drag on an empty spot to make a new one.
- **Side bar** as in Google Calendar: Create, a small month that marks days with events, and a checkbox per calendar. A narrow window folds it into a side panel, opened with the panel icon, and keeps the 1-day and 4-day grids.
- **Quick add.** One line such as `내일 3시 회의 1시간 @업무 #주간` or `12/24~12/26 여행` becomes an event. Text in quotes stays text.
- **Repeats with exceptions.** Change or delete one event of a repeat, or all of them. A deleted event goes to the trash, and `Z` undoes it.
- **Lunar dates and holidays.** Korean lunar dates and public holidays can be shown or hidden (`L`, `H`).
- **Reminders** ring in [Glasslet Clock](../glasslet-clock/README-en.md).
- **Todo tasks.** Tasks of [Glasslet Todo](../glasslet-todo/README-en.md) that have a due date show in the calendar and can be ticked there (`I` shows or hides them).
- **Sync** with Google Calendar or CalDAV (iCloud, Naver and others). Sign in to Google in your browser; the client is built in, so there is nothing to set up. Several Google accounts work, and each adds its own calendars. Passwords and Google sign-ins stay in the system keychain, never in Day's files.
- **Dialogs.** Settings, trash and help open inside the window. `F11` goes full screen. The square title bar button and a double click on the title bar maximize the window (panels and the task bar stay).
- **Scripts.** [`glasslet-cli day`](../glasslet-cli/README-en.md#day) lists, adds, quick-adds, syncs and more.
- **Android.** `mobile/day` builds it from the same code. A window 600 dp or wider gets the desktop layout.

## Keys

Every action has one key, two at most. The sticky keys of the desktop work. `F1` or `?` shows this list in the app.

| Key | |
|---|---|
| `1`/`D` `2`/`W` `3`/`M` `4`/`X` `5`/`A` | day, week, month, 4 days, list |
| `T` | today |
| `K` `P` · `J` `N` | previous, next period (also `,` `.` `PgUp` `PgDn`) |
| arrows | move the picked day (in grids `↑` `↓` move a 30-minute slot) |
| `Enter` | open the day's list, then the event |
| `C` | new event, a small card at the picked day and slot |
| `Q` | quick add line |
| `E`, `Ctrl+E` | the event's sheet (`Ctrl+S` saves and closes) |
| `O`, Menu key | the picked event's menu |
| `V` | move mode: arrows move, `Enter` keeps, `Esc` goes back |
| `Alt`+arrows | move the event a day or a week |
| `[` `]` | 30 minutes shorter, longer |
| `Space` | task done, not done |
| `Delete`, `Backspace` | to the trash |
| `Z` `U` `Ctrl+Z` `Ctrl+Y` | undo, redo |
| `G` | go to a date |
| `/` | search |
| `B` `L` `H` `I` | calendar list, lunar dates, holidays, task due dates |
| `+` | add a calendar |
| `-` `=` | hours lower, taller |
| `F5`, `R` | sync now |
| `Ctrl+C` `Ctrl+V` | copy an event, paste it on the picked day |
| `F1` `?` `Ctrl+,` `S` `Alt+D` | help, settings, light or dark |
| `F11` | full screen |
| `Esc` | closes the top thing first, and stops a drag |

## Where the data is

Events are in `~/.local/share/glasslet/day/` (`%APPDATA%\glasslet\day` on Windows; or the folder of `GLASSLET_DAY_DIR`, or the `data_dir` in `~/.config/glasslet/day/settings.json`, if set): one folder per calendar, one `.ics` file per event.

## Not checked yet

Checked on a headless Linux desktop, a Windows 11 VM and the Android emulator. Not yet: sign-in and sync with a real Google account (and with several), the Windows light look, GNOME on a real screen, Korean typing into the event card on Windows, and touch on a real tablet.

## Build

```sh
cargo run --profile fast -p glasslet-day
cargo build --release -p glasslet-day    # target/release/glasslet-day
```

The logic is in `glasslet-day-core` (files, repeats, quick add, sync), and the calendar (lunar dates, holidays) in `glasslet-cal-core`; both have no UI and are unit-tested. The design is [DAY-DESIGN.md](../../docs/DAY-DESIGN.md) (Korean), and [GCAL-PARITY.md](../../docs/GCAL-PARITY.md) lists what follows Google Calendar.
