# Changelog

[한국어](CHANGELOG.md)

All notable changes to Glasslet are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.4.8] 2026-12-29

Changes since 0.4.7. Fixed: on Windows, nothing started on a PC without the Visual C++ runtime. Clock is redesigned as glass tiles, with a page of world clocks and one more Android widget. Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: the ten lanes of the release test suite (`docs/REAL-DEVICE-TEST-en.md`). Upgrade from 0.4.7 and removal (Ubuntu and Fedora containers), the deb (Ubuntu container, Korean and English), the rpm (Fedora container, sway and KWin), the Flatpak in a separate installation, the MSI in a Windows 11 virtual machine without the Visual C++ runtime (new install, upgrade, first window place, maximize, tray), the five APKs on Android 15 phone and tablet emulators. The MSI on a real Windows PC: display scaling, several monitors, sync with a Google account. Not checked: a real phone or tablet, sync with a real Google account on Linux and Android.

Known limit: on Android, with notifications refused for Clock, an alarm on a locked phone sounds but the screen may stay dark. The power button shows Dismiss over the lock screen. With notifications allowed this does not apply.

### Added

- Clock: a page of world clocks. Each city is a tile with a small dial, the time and the difference from here. Its tile on the first screen, the `5` key and `--tab world` open it.
- Android home screen widget "Alarm and timer": the next alarm and a running timer as two tiles.

### Changed

- Clock is redesigned as glass tiles. In place of the tabs, the first screen holds the clock and four tiles (next alarm, timers, stopwatch, world clocks); a press on a tile opens its page. `Esc`, ← and Android's Back return to the first screen.
- Clock alarms: the whole tile switches the alarm. A tile that is on is solid tint, a pencil edits it. An alarm switched off keeps its place, and the arrow keys go from tile to tile.
- Clock timers: a tile is filled as high as the time left. Lap and Stop, and the timer presets, are large buttons at the foot.
- Clock's ringing screen is made of tiles. On a phone Dismiss takes all the room left.
- Clock: the date and the lunar date are off the dial, clear of the hands. The first window on a new PC is 400×740.
- Clock draws the sweeping hand and a running stopwatch 30 times a second, for less CPU.
- Clock: cards and words grow with a wide window.
- Clock: larger keypad and weekday buttons. The Android flip and analog widgets have the same tiles.

### Fixed

- Clock: the list to pick a city or a memo ran out of its window and did not scroll.
- Windows: no app nor the CLI started on a PC without the Visual C++ runtime (`VCRUNTIME140.dll` missing). The runtime is now inside the programs.
- Windows: a window opened for the first time could end under the taskbar. All five apps. On a PC where the window appears late, the place is checked again within a second.
- Windows: Calc, Memo and Clock, closed while maximized, opened again with the top 8 pixels off the screen. They open at the size and place they had before; a place already saved wrong is moved onto the screen.
- Linux: one D-Bus message from another program could cut off the tray and notifications (zbus 5.19.1, RUSTSEC-2026-0724).
- Clock: holding the left mouse button on a line from another app opened its menu, not the line.
- Clock (Android): Back left the app after a long-press menu was closed by a press outside it.
- Android: the Korean short tips showed raw emphasis marks (`**`).
- Clock: a one-time alarm whose date had passed looked on when switched on again but never rang. It now moves to the next day its time comes (today or tomorrow). The same goes for `glasslet-cli clock alarm on`.
- Android Clock: after an alarm or timer was dismissed, Back left the app from any page.

## [0.4.7] 2026-12-25

Changes since 0.4.6. Layouts for Android tablets and foldables (Clock and Memo in two panes; standing half open, Clock and Calc split into an upper and a lower half). Clock has a flip clock, two Android home screen widgets and a changed alarm over the lock screen. Fixed: folding or unfolding the device restarted Calc, Memo and Clock. Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: the deb in an Ubuntu container (Korean, English), the rpm in a Fedora container (sway, KWin), the Flatpak in a separate installation, the MSI in a Windows 11 virtual machine, the five APKs on Android 15 emulators (phone, tablet, foldable). An alarm shown and dismissed on a locked phone emulator. Not checked: a real phone, tablet or foldable, resizing the widgets, sync with a real Google account.

### Added
- Clock (Android): a digital (flip) clock widget and an analog clock widget, with the date and the next alarm.
- Clock (Android): Dismiss on the alarm notice, without unlocking.
- Clock (Android): when notifications or full-screen notifications are off, a row says why an alarm would not show on a locked screen, with Allow.
- Clock: in a window 600 or wider, the clock beside the alarms, timers and stopwatches; one above the other in a tall window.
- Memo (Android): on a tablet or an open foldable, the list and the memo side by side. The button at the top left of the memo folds the list away.
- Clock and Calc (Android): on a foldable standing half open, the clock or the result on the upper half, the alarms or the keys on the lower.

### Changed
- Day and Todo (Android): the side bar shows from a width of 840 (was 880), so also on an open foldable.
- Calc: in a wide window a key is at most 1.4 times as high as wide; the height left goes to the result.
- Calc (Android): a wide screen has the desktop's title row with the menu, the name and the colours.
- Day (Android): until a view is picked, a wide screen starts on the month, as the desktop does.
- Clock: the digital face is a flip clock; the hour, minute and second cards fold over as they change. The digital line under the hands is a small flip clock too. The segment-digit face is gone (its setting becomes the flip clock).
- Clock (Android): a ringing alarm shows over the lock screen from the app's first frame.

### Fixed
- Calc, Memo and Clock (Android): folding or unfolding the device restarted the app and closed the open memo or sheet.
- Android: in a tablet's floating window the system title bar covered the app's top buttons.
- Day, Todo, Clock and Memo (Android): on a wide screen the short tips described the phone layout.
- Day, Todo, Clock and Memo (Android): Back did not close open short tips.
- Memo (Android): Back in the dialog that shows the recovery key acted on the screen behind it.
- Clock: the rounded rectangle that showed behind the analog dial.

## [0.4.6] 2026-12-23

Changes since 0.4.5. Fixed: Esc and other keys lost right after a dialog opened, the 403 on moving an event between Google calendars, and accounts added outside the window not being seen, windows of all five apps freezing on a busy disk, text typed in Memo going nowhere, and Calc's first height on a low screen. Tab makes a subtask in Todo. Code cleanup (clippy pedantic, split modules). Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: packages from the release CI test build (aac971c), installed and driven (`docs/E2E-TEST.md`). deb in Ubuntu containers (Korean and English, 61/61 each; the first English run was 60/61: Clock's F6 tips were not seen once, not seen again in 45 repeats and a full rerun), rpm in Fedora containers (sway 61/61, KWin 21/21), Flatpak in a separate installation (five apps start, Calc 12×3=36, Todo N saves), MSI in a Windows 11 VM (install, five apps start, CLI, Todo typing saved with Korean input on), five APKs built with the release key in an Android API 35 emulator (no failure). Memo typing in a new memo, going on after a CLI change and after a visit to another window, and text typed right before the window closes: deb and MSI. Tab in Todo while Korean is composed: an earlier test build (2c4d23e), with UNIM in the Windows VM and fcitx5 in a Linux container. The built-in Google client is in all five formats. Not checked: sync and moving events between calendars on a real Google account, real phones and Windows PCs, real GNOME and KDE sessions.

### Fixed
- All five apps: right after the short tips, a menu, a confirmation or a sheet opened, the keyboard focus could be lost, so Esc and other keys did nothing (nearly always in Day when the tips were opened with F6 right after closing the search).
- Todo: Tab did not make a subtask. Tab now puts the picked task under the task above and Shift+Tab returns it to the top level, also while its title is typed. With nothing picked (Esc), Tab moves between buttons as before.
- Day, Memo: the keys shown in the ≡ menu match the other apps: Settings Ctrl+, (Day showed `S`, Memo nothing), Day's Sync now F5 and Help F1. `S`, `R` and `?` still work in Day.
- Memo: choosing "Open N memos" from the menu with several memos picked in the list crashed the app.
- Memo: the message for a sync setting that could not be changed was not translated into Korean.
- Day: closed in week, 4-day or day view, it opened in month view the next time. It now opens in the last view.
- Calc: the key named at "Radix display" in the settings is corrected (Ctrl+Alt+\ → Ctrl+\).
- Memo: after the CLI or the sync changed an open memo, text typed in its window went nowhere. It goes in now, and the cursor stays where it was.
- Memo: with a busy disk a new memo's window came late, and what was typed before it was lost.
- Memo: after a visit to another window, a memo being typed in took no keys, not even Ctrl+N. Typing now goes on where it was.
- Memo: after a visit to another window, text typed in a new, still empty memo went nowhere. It goes in now.
- Memo, Day, Todo, Clock: with a busy disk the window froze for seconds. Settings, window places and Memo's autosave now have their own thread. Quitting still waits for them.
- Calc: with a busy disk the window froze for 2 to 3 seconds after a key. The save that runs for nearly every key now has its own thread. Quitting still waits for it.
- Calc: on a screen under 1020 px high the window opened at 680 and then shrank to 604 or stayed at 680 (seen on Linux Wayland). It now opens at the height that fits the screen. With several screens of different heights it opens within the limit of the largest (before, it could take the limit of another screen).
- Day: moving an event to another calendar of a Google account failed every sync with 403 "Forbidden". It now moves with Google's `events.move` instead of creating a new event with the same iCalUID. When the move fails on the way, nothing is created or deleted and the next sync moves it. A change made on Google before the move comes down with it.
- Day: an event Google will not move, or a move to or from a read-only calendar, is put back in its calendar and reported as an error. Before, moving to a read-only calendar deleted the event on Google and left it on this device only.
- Day: moving an event to another calendar counted as a change of its text, which could leave a needless conflict copy.
- Day: an account added or reconnected elsewhere (`glasslet-cli day account add`, another window) while the window was open was not seen, so nothing synced until Day was reopened. The window now checks accounts.json every 5 seconds and syncs a new or reconnected account at once.
- Day: the screen reader always read the search, calendar-rename and CalDAV lines as "Quick add". It now reads what the line is for. The ⌫ of the time keypad has its Korean name.
- Clock: with the short tips open, after the window lost and regained the focus, keys went nowhere and Esc did not close the tips (since 0.4.4).

### Changed
- Development: versions of dependencies shared by several crates are set in the root `[workspace.dependencies]`. Dependencies updated (jiff 1.1, windows-sys 0.61, ureq 3.6 and others), unused ones removed. CI runs `cargo deny` (security advisories, licenses, sources; `deny.toml`); `tools/deny.sh` runs it locally. The stated Rust version is now 1.95, which Slint 1.19 needs.
- Development: clippy `pedantic` is on in every crate and Android workspace, with zero warnings. Number conversions live in the new crate `glasslet-num`. The big `main.rs` files of Memo, Todo, Calc and Day are split into modules by feature.

## [0.4.5] 2026-12-20

Changes since 0.4.4. One shortcut scheme across the five apps (F5 sync now, F6 tips, Ctrl+, settings, Ctrl+F search, Ctrl+N new, `?` help), and shortcuts no longer act behind an open dialog or menu. Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: packages from the release CI test build (505cbae), installed and driven (`docs/E2E-TEST.md`, with the new `shortcuts` scenario). deb in Ubuntu containers (Korean and English, 55/55 each), rpm in Fedora containers (sway 55/55, KWin 16/16), the CI Flatpak bundle in a separate installation (0.4.5, five apps start, Calc 12×3=36, Todo N saves), the five APKs built with the release key on an Android emulator API 35 (21/21, all 0.4.5). MSI on a Windows 11 VM (install, five apps start, CLI 12×3=36, Todo N then typing saves, 13/13). The built-in Google client is in the deb, Flatpak and APKs. The shortcut fixes went through three agy review rounds (no finding in the last). On gofu, with this deb installed, 기현님 pressed F5 in Day, Todo and Memo on a real Google account: no error (2026-12-20). Not checked: Google sign-in and sync on a real phone, real GNOME and KDE sessions, the screen-reader name of the Day search bar (read as "Quick add").

### Changed
- Shortcuts unified across the five apps (docs/SHORTCUTS.md). F5 syncs now, F6 shows the short tips. Calc, Memo and Clock moved tips from F5 to F6.
- Calc: F2 (About) and `q` (quit) removed. About opens from the menu.

### Added
- Calc, Memo: Ctrl+, settings.
- Day, Todo: Ctrl+F search, Ctrl+N new. Clock: Ctrl+N add.
- Memo list and boards, Clock: `?` help.
- Memo memo window: the Menu key (or Shift+F10) opens the right-click menu.
- Help tables list keys they missed (Clock F5, F6, Ctrl+C, Menu; Memo list Ctrl+N, F5, F6, Menu).

### Fixed
- App shortcuts (F5, F6, `?`, Ctrl+N, Ctrl+F, Ctrl+, and others) no longer act behind an open confirm, list, menu or password dialog (Calc, Clock, Day, Memo list, boards and memo windows, the Android Todo sheet). F12 hide-now still works at any time.
- Clock: Ctrl+N added a row over the settings or help page and over an open sheet, and a held Ctrl+N made several stopwatches. Day Ctrl+N also acts once per press.
- Day: Ctrl+F and Ctrl+N no longer replace the open quick bar (CalDAV password, rename).
- Memo: F5, Ctrl+, and Alt+D did nothing in a read-only memo window.
- Calc help no longer lists `q` to quit.

## [0.4.4] 2026-12-18

Bug fixes after 0.4.3. Editing a Google Calendar event in Day made sync fail (since 0.4.0). Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: install tests of the packages from the release CI test build (20b8815), per `docs/E2E-TEST.md`. deb in an Ubuntu container (39/39), rpm in a Fedora container under KWin (16/16), Flatpak from the CI bundle in a separate installation (five apps start, Calc 12×3=36, Todo N saves), MSI in a Windows 11 VM (install, Calc, Clock, Day and Todo start, CLI 12×3=36, Todo input saved), five APKs built with the release key on an Android emulator API 35 (21/21, all 0.4.4). Every package carries the Google client. The Day fix synced a real Google account without error on gofu from a deb of the same code with the 0.4.3 version string (2026-12-18). Not checked: Windows Memo, Google sign-in and sync on a real phone, real GNOME and KDE sessions, a Google PATCH that turns an all-day event into a timed one.

### Fixed
- Day: editing an event that came from Google Calendar made sync fail with 400 "Required". The PATCH sent null for extended-property keys Google did not have; it now clears only leftover pieces Google holds. A PATCH of one occurrence of a recurring event is sent without a GET first; a PATCH of a whole event takes `If-Match` from the etag of that GET.

## [0.4.3] 2026-12-17

Bug fixes after 0.4.2: one event in several Day calendars syncs, Day settings account row, Android Google sign-in failing on return (five apps), Android Memo memo sync, Android Memo and Clock sync permission, Android Calc display, select boxes and top bar, Android build warnings. Packages: deb, rpm, Flatpak, MSI, one Android APK per app.

Checked on: install tests of the packages from the release CI test build (0d022e9), per `docs/E2E-TEST.md`. deb in an Ubuntu 26.04 container (Korean and English 39/39), rpm in a Fedora 44 container (sway 39/39, KWin 16/16: the first run got 15/16 as the Calc accessibility tree came up late; a rerun passed), Flatpak in a separate installation (five apps start, Calc 12×3=36, Todo first run N), MSI in a Windows 11 VM (install, version 0.4.3, Calc, Clock, Day and Todo start, CLI 12×3=36, all 15 keys typed right after N saved in Todo; the VM input method was in Hangul mode, so the text came out as jamo), five APKs built with the release key on an Android emulator, API 35 (21/21), `INTERNET` in the Memo and Clock manifests. Built-in Google client checked in every package. Day: one UID imported into two calendars gives two events, and editing or removing one leaves the other (CLI). Day sync with a real Google account on the gofu 0.4.3 deb (including one event in several calendars) checked by the owner; sync state v2, no error. The Android fixes after the test build (a9fa397 to c4e6482) were checked on the emulator only: Calc display, select boxes and top bar at 320, 360 and 384 dp, font 1.0 and 2.0. Install tests of packages with these fixes are run again on the tag build. Not checked: Memo on Windows (already running in the VM, left alone) and Memo, Clock and Day keys there, real Google account sync in the other apps, Google sign-in and Memo and Clock sync on a real phone, real GNOME and KDE sessions.

### Added
- Android Memo memo sync: the desktop's Google Drive sync (same folder, conflict copies, safety stops), so phone and PC share memos. Settings get "Sync memos" and its status. Syncs on start and on return to the app, 5 s after an edit, every 3 min and on "Sync now". A network cut while in the background is retried 30 s later. Sync errors show in a few words; the raw text goes to the error log.

### Changed
- Android Calc: a settings (gear) button right of the history button in the top bar, placed as on the desktop and in QCalc. On narrow phones, where it was dropped, the tabs narrow instead so it shows at every width.
- Two Android build warnings removed: Android Gradle Plugin 8.13.0 to 9.2.0, Gradle 8.14.3 to 9.4.1 (reads SDK XML v4). Screen size changes are watched with a `DisplayListener` instead of `ComponentCallbacks`, whose `onLowMemory` is deprecated since API 34. `android.builtInKotlin=false` keeps out the kotlin-stdlib AGP 9 adds by default, so APK sizes stay the same.

### Fixed
- Android Calc: the main display's digits sat 3 px lower than on the desktop, close to the field's bottom edge. The phone-only offset, left from before the expression-line clipping was fixed, is gone, so the digits sit where the desktop puts them.
- Android Calc: the unit, currency and base select boxes spilled into the converted field below, or cut their names to "…", when the phone's font size was raised. The row grows with the text, and narrow boxes shrink their text to fit.
- Android Calc: the display's unit and base marks sat off the digits' baseline, and dropped further (with the expression line clipped) when the phone's font size was raised. The display's text keeps the desktop's size whatever the phone's font size, and the marks are placed by their own font's metrics.
- Day cloud sync: an event with the same iCalUID in two calendars of one account was refused ("already in another calendar here; not synced") and the account showed "Failed" for good. Google gives an invited or copied event one iCalUID in every calendar it is in. Events are now identified by (calendar, UID): each calendar gets its own copy, and an edit or deletion of one leaves the other alone. Only two files with one UID in one calendar are a conflict. Sync state v2 lists everything once, so events skipped while the change token moved on come down.
- Day and `glasslet-cli day`: for a UID in several calendars the key is `<calendar id>/<UID>[@rid]`. A change or deletion by the bare UID is refused with the candidates. Moving or restoring into a calendar that already holds the UID is refused. Links between apps keep the UID alone. Import looks for the same UID in the target calendar only.
- Day settings: a long error on an account row pushed the row wider than the page, so the account name and other rows' values and buttons showed as blank grey boxes. A select box is cut short at 260px. Sync errors show as a short sentence by kind (for example "Could not reach the network"); the full text stays in the error log.
- Android Google sign-in: coming back from the browser ended in "Google sign-in failed: network…". Android blocks the network of an app in the background (APP_BACKGROUND), so the request that trades the code for tokens failed. It is now sent again until the person is back in the app (within the sign-in wait, cancellable). All five apps.
- Google sync block in settings: sign-in and sync errors in a few words by kind instead of the raw text (for example "Google sign-in failed: could not reach the network"). The raw text goes to the error log.
- Android Memo and Clock sync failed: `INTERNET` permission missing from the manifest. Calc, Memo and Clock get the same backup exclusion as Day and Todo (`allowBackup="false"`, `dataExtractionRules`): the Google sign-in token stays out of cloud backup and device-to-device transfer.

## [0.4.2] 2026-12-16

Memo passwords per memo and password boards, a `glasslet-cli` cleanup, fixes from a memory leak and security review. Packages: deb, rpm, Flatpak, MSI and one Android APK per app.

Checked on: packages of the release CI test build (dc514f4), installed and driven (`docs/E2E-TEST.md`). deb on an Ubuntu 26.04 container (Korean and English 39/39), rpm on a Fedora 44 container (sway 39/39, KWin 16/16), Flatpak in its own installation (five apps start, Calc 12×3=36, Todo first-run N), MSI on a Windows 11 VM (install, five apps start, Calc 12×3=36, CLI `--json`), five APKs built with the release key on an Android emulator, API 35 (21/21). The built-in Google client checked in every package. A GLK1 memo locked by the 0.4.1 CLI opens and saves in 0.4.2 and opens again in 0.4.1. After the Todo key fix, checked again with the CI test build a01cadf: the MSI on the Windows 11 VM (the full run, and N then typing at once 4/4), the deb 39/39. Not checked: Memo, Clock and Day keys on Windows, sign-in and sync with a real Google account, real GNOME and KDE sessions, a real phone.

Two breaking changes:
- Every `glasslet-cli` list `--json` is `{"v": 1, "items": [...]}`. Scripts that read clock lists with `jq '.[]'` need `jq '.items[]'`; other lists' keys (`records`, `boards`, `accounts` …) are now `items` (see "Changed").
- Memos locked with a key made in 0.4.2 (a first password, a second password, a board password) use the new format GLK2. Apps up to 0.4.1 take them for damaged and keep them read-only. Update every device that syncs to 0.4.2 before locking memos. Memos locked with a password set in 0.4.1 or older stay GLK1.

### Added
- Memo: a password per memo (docs/MEMO-LOCK-KEYS-en.md). Locking asks which password: one open already, a new one (with an optional name), or one other memos use. A password opens only its own memos; one recovery key opens them all. New lock format GLK2 (X25519 recovery seal, key name, the title line in the AAD). Old GLK1 memos open and save as before. Apps up to 0.4.1 see GLK2 memos as damaged and keep them read-only, without rewriting them.
- Memo password boards: the board menu's "Lock board" sets that board's own password. A shut board window covers the whole board with blurred lines and the password card, and draws no memo frame. Memos put on the board lock with the board's password and keep no title line. `board.json` holds `lockKey` (a check text) and `locked` for older apps.
- Memo lock screen redesign: a glass card in the middle (an icon in a ring of light, a password field holding the show and open buttons, the error as one line under it, the icon breathing while it opens). A locked memo, choosing a password, a new password, the recovery key and the board cover use the same card. No blurred lines behind the card.
- `glasslet-cli memo key ls|split|merge|passwd|rename`: list keys, split memos off to a new password, merge them under one key, a new password per key, rename. `memo lock --new-key [--name N]|--key PREFIX`, `--board B --new-key` (a password board). `--password-file F`: several keys' passwords (`PREFIX<TAB>password` or the password alone, 32 tries at most). `mv --reseal`: move another key's memo into a password board, sealed again with the board's key.
- Memo *Hide locked memos*: in a memo window's … menu and right-press menu (a window showing a locked memo), key `F12` (memo window, list, board), `glasslet-cli memo hide`. Every open locked memo hides and the keys leave memory; unsaved text is written first.
- A hidden locked memo shows blurred lines of text instead of a blank sheet: drawn at random each time it hides, nothing of the real text, with a clear band for the password.
- Memo: a show/hide button for the memo list, right of the palette in a memo window's band and right of minimize in a board window's. Not on a board's frames or on a phone. A board window's band reads `+`, pin, name, search … hidden memos, palette, list, `⋮` (the board's menu), `–`, maximize, `×`, in a memo's places. Maximize is the window manager's; a double-click on the bare header does it too.
- `glasslet-cli sync pause [--for 1h]` and `sync resume` (also `memo sync pause|resume`): pause the automatic sync of Memo, Todo, Day and the settings on this PC. 1 minute to 24 hours; it ends by itself. A `sync now` by hand still runs. `sync status` and `memo sync status` show it.
- `glasslet-cli memo import --jsonl`: one memo per line of standard input (`text`, `title`, `board`, `tint`, `created`). Every line is checked before any write; a bad line makes nothing (exit code 2). A locked board takes one `--password-stdin` for all. File `import` takes `--password-stdin` too.
- `glasslet-cli memo new|import --created WHEN`: the memo's id and file time take that date. File `import` keeps the source file's time by default (`--created now` for the old behaviour).
- `glasslet-cli memo lock --titles hide|show`: sets `hideLockedTitles` and seals every locked memo again. A running Memo takes the setting in from settings.json and seals again too.
- CLI writes that leave a locked memo's `# title` line plain (`new`, `import`, `edit`, `mv`, `lock`) warn on stderr and in JSON `warnings`. The help and the agent skill say that the title line stays plain on disk and on Drive.
- `glasslet-cli <app> <command> --help` prints that command's lines. `ls` and `list`, and `rm`, `remove` and `delete`, mean the same in every command (except `todo list`, which manages lists). The top help lists exit codes 3 and 4.
- `glasslet-cli clock timer rm ID` (`remove`, `delete`) removes a timer.

### Changed
- Every `glasslet-cli` list prints one shape with `--json`: `{"v": 1, "items": [...]}` (breaking). clock lists (alarm, timer, stopwatch and reminders ls; alarm next, on, off, rm, restore; history; holidays; now) were bare arrays (`jq '.[]'` becomes `jq '.items[]'`). Other lists' old keys became `items`: calc history ls `records`, history trash `entries`, unit `categories`, cur `currencies`, memo board ls `boards`, memo key ls `keys`, google accounts `accounts`. Side fields such as `root`, `source`, `fetchedAt` and `drive` stay. The fields of each item are unchanged.
- `clock timer stop` removed the timer. It now keeps it, stopped at its full length, like the stopwatch's stop. `timer rm` removes it.
- Memo: a memo window's least height is 144 px (title and about two lines) instead of 276 px. The lock panel scrolls in a short window.

### Fixed
- Todo: the first key typed right after N was lost, and the keys after it acted as list commands (seen on Windows; 0.4.1 does the same). A key that came before a frame was drawn found the new row still growing from 0 px, and its clipped field counted as hidden. A row opened for typing now has its full height at once and fades in.
- Todo: editing a new row or a task title ended when the window went behind another for a moment. Focus leaving the window now keeps the edit; it ends only when the focus moves inside the window.
- Memo: closing a locked memo window whose key was shut (×, Alt+F4, hide from the list) took it for an empty memo and moved it to the trash, with no undo toast.
- Memo: a closed memo window stayed as a hidden window holding its renderer and buffers. Opening and closing 40 memos once each kept 196 MB. A window that is saved and asks nothing is now freed when closed; opening the memo makes a new one.
- Memo: a memo or board just locked stayed readable until the auto-lock time (5 minutes by default). Locking now hides it at once; a first lock hides it after the recovery key.
- With Memo running, a memo changed by the CLI or an editor waited for the 3-minute sync instead of syncing 5 s after the write. Changes a sync downloads are left out (3 s after it ends).
- `glasslet-cli clock timer|stopwatch` could print the state from before the command (`pause` then "running"). It took a state file Clock wrote on its own as the answer; it now waits (up to 2 s) for a state where that item changed.
- `glasslet-cli` took `--help` as an argument and acted: `day quick --help` added an event named "--help", `clock resume-all --help` and `calc memory clear --help` ran, `day import --help` and `google remove --help` read it as a file or an account. `-h` or `--help` anywhere now prints help only. A test checks that no subcommand changes a file.
- `glasslet-cli memo board --help` printed the sync help, memo subcommands printed the whole memo help, and todo, day, clock, sync and google subcommands exited with 2 on `--help`.
- `glasslet-cli memo new|import` with `--password-stdin` and no locked board wrote plain text; now exit code 2. `--created` takes 1970 to 9999 only and refuses ten-digit numbers (seconds) and zone names.
- `memo lock --titles` also seals locked memos in the trash again. With `--data-dir` it exits 2 (the setting is Memo's own).
- During `sync pause` an app's "Sync now" runs the settings sync too. Todo's sync on window focus waits for the pause.
- `glasslet-cli memo ls` showed a locked memo with a hidden title as "(empty)"; now "(locked)".
- The square button in the Day and Todo title bar, and a double click on the title bar, went full screen and covered the panels and the task bar. They now use the window manager's maximize, which stops at the work area (KDE, GNOME, Windows). The button shows maximize and restore-down icons and names; `F11` still goes full screen. A window closed maximized opens maximized. `glasslet-cli day|todo maximize [on|off]`, app argument `--maximize`.
- `write_atomic` temporary names carry a per-process token. Two processes with the same pid (each Flatpak sandbox) could remove each other's temporary file and spoil a save; a name taken is now skipped, never removed.
- `write_atomic`: a stale temporary file left with the same pid made the save fail, a failed write left its temporary file, and a folder that takes no chmod failed the save.
- Windows: "access denied" while creating the write lock file (`.lock`) no longer fails the save; it is tried again until the lock wait ends. It is the error for a lock file another process has just removed and that is still being deleted (seen in the CI concurrent-write test, not reproduced on a VM). Day, Todo, Memo and the CLI.

### Security
- Locked memos: new keys were sealed to the recovery public key of the header opened last. Someone with one key's password and write access to the sync folder could swap in their own recovery wrap and open later keys and password changes. It is now pinned in the device's state folder (`memo/recovery-pin`); a memo naming another recovery key has its key's header wrapped again for the pinned one, and a warning shows on the opened memo and as a toast. `memo lock --new-recovery` makes a new recovery key and replaces the pin even when one is kept; a first lock no longer promises a new recovery key when one is kept.
- A v2 recovery wrap with a small-order X25519 ephemeral key is refused as damaged: its shared secret is zero, which anyone can compute. Sealing refuses such a recovery public key too.
- The Argon2 cost a locked memo's header may ask for is capped at twice what the app writes (128 MiB, 6 passes, 4 lanes) instead of 1 GiB and 16 passes, so a synced or planted file cannot exhaust a phone's memory on each password try.
- New data files (memos, sync state, settings) were created with the umask's mode, readable by other users; they are now 0600, and a file written again keeps its mode. Files chmodded to 0600 afterwards no longer have a readable window between write and chmod.

## [0.4.1] 2026-12-14

Accessibility, the five apps made alike and short tips (`docs/PLAN-0.4.1-en.md`); Memo lock (ciphertext inside the same `.md`); Clock's digit and flip-card faces and its Android home-screen widget; `glasslet-cli memo`; Todo share in. The Snap is gone. Packages: deb, rpm, Flatpak, MSI and an Android APK per app.

An app of 0.4.0 or older shows a locked memo as a block of text, and an edit there breaks the ciphertext. Update every device that syncs to 0.4.1 before locking a memo.

Checked: hands-on tests on the packages of a release CI test build (9b8608d), installed (`docs/E2E-TEST.md`): the deb in an Ubuntu 26.04 container (Korean and English, 39/39), the rpm in a Fedora 44 container (sway 39/39, KWin 16/16), the Flatpak in a separate installation (five apps start, Calc 12×3=36, Todo first-run N), the MSI in a Windows 11 VM (install, five apps start, Calc), and the five APKs built with the release key on the Android emulator (API 35, 21/21). Every package carries the built-in Google client. Google sign-in was checked with a real account (sync as a whole was not). Not checked yet: keys in Memo, Clock, Day and Todo on Windows, the UNIM input method inside Flatpak, real GNOME and KDE sessions, the widget's next alarm and an alarm ringing on a phone, touch and fingerprint on a real phone, every kind of sync with a real Google account.

### Added
- Memo lock: **Lock** and **Unlock for good** in a memo's menu. One app password (Argon2id); the text is stored as XChaCha20-Poly1305 ciphertext inside the same `.md`, only the title line shows. The first lock asks the password twice and shows a recovery key once. A locked memo's window is covered by the password field, the list shows a lock and the title, search finds the title only. Setting **Locked memos close after** (1, 5, 15, 60 minutes, or when Memo quits). `glasslet-cli memo lock|unlock` (`--set`, `--password-stdin`); `show` and `edit` of a locked memo exit 4 without the password. Design in `docs/MEMO-LOCK-DESIGN-en.md`. On a narrow phone screen the recovery key shows on two lines.
- Memo lock, stage 2: lock a whole board (memos moved into it or made in it are locked too), change the password (the recovery key stays), hide locked memos' titles, lock when the screen locks (GNOME, freedesktop, logind, Windows, Android screen off), open with the phone's fingerprint or PIN (a Keystore key; the phone's PIN opens it too). `glasslet-cli memo lock --change-password`, `lock|unlock --board`.
- Memo settings **Change the data folder…**: picks with the system's folder dialog (`glasslet_shell::pick`: the XDG portal on Linux, else kdialog or zenity; the shell dialog on Windows), copies, checks and restarts. **Back to the default folder…** while another folder is in use. Replaces "Move to a synced folder…" and shows on Windows too.
- Android Memo: several files shared at once (`SEND_MULTIPLE`, a memo per file, the first 10). **Share as a file** in the memo menu and the list menu hands a .md file to the share sheet (the app's own `ShareFiles` provider, read-only, granted to the picked app only).
- Memo: a board's heading in the list (arrow, icon and name) is one piece. A press folds or unfolds it, a double press opens the board window. An eye button at the row's end (tooltip "Open board") opens it too and replaces the "Open board ›" text. The eye shows and takes presses only while the pointer is on the row (a phone has none; a tap on the row opens the board).
- Clock faces: hands, digits (segment font, the seconds as an arc on the rim) and flip cards (they fold over on a change; at once with reduced motion). The **Face** setting, the face menu, F on the clock tab, `glasslet-cli clock face [analog|digital|flip|next]`. The `face` setting syncs between PCs. The Glasslet LCD font moved to `glasslet-ui/ui/fonts/`, shared with Calc.
- Clock home-screen widget on Android: the time, the date and the next alarm (with its name). A tap opens Clock. Glass look, light and dark, resizable.
- Todo **share in**: the Android share sheet and text-selection menu, `glasslet-todo --add [-|TEXT] [--title T]`. Shared text becomes one task at once (title = the share's subject or the first line, note = the rest or the link), in the list on screen or else the default list, with its details open. Undo works. The rule is `glasslet_todo_core::share`; the ways in are Memo's (`Share.java` tells the apps apart by activity meta-data). Received under a filter view (Today and others), the filter is cleared and the list shows.
- Todo: a press on a task row's due-date chip opens the date picker (Google Tasks). A right press still opens the row's menu.
- `glasslet-cli memo` handles memos themselves: `new` (standard input, `--title`, `--board`, `--tint`, `--open`), `import`, `ls` and `search` (the app's ranking, 초성 too), `show` (`--raw`), `edit` (text, standard input, `--append`, `$EDITOR`), `mv`, `tint`, `open`, `rm` (`--purge`), `restore`, `trash ls|empty`, `board new|rename`, `--data-dir`. An ID is the start of an id, a path or a title. The same `Store`, write lock and cards as the app.
- Agent skill `skills/glasslet/`: how Claude Code, Codex and Gemini CLI drive the five apps through `glasslet-cli` (Agent Skills format). The command reference is generated from the CLI help (`tools/agent-skill/gen.sh`); `tools/agent-skill/install.sh` installs it.
- Eight short tips each in Memo, Clock, Day and Todo (Korean and English). They open once on the first start, then from "Short tips" in the ≡ menu and F5 (Memo, Clock; F5 is sync in Day and Todo). Showing them at start is each app's `showTips` setting. Calc's tips dialog is the shared `TipsDialog` now.
- "About" in the ≡ menu of all five apps: one About page (version, description, developer, license, links, Made with Slint).
- Accessibility: the screen reader's focus follows the key cursor (Clock alarm rows, Memo list, Todo rows, Day month cells and time slots). Lists show as named groups.
- Accessibility: the Menu key and Shift+F10 open the right-press menu in all five apps.
- Accessibility: the desktop's high contrast is followed (portal `contrast`, Windows high-contrast theme): solid glass and strong inks.
- Accessibility: Calc's result and toasts are spoken (live-region announcements on the Qt backend). A toast is spoken once, when it comes.
- Android: the phone's font size setting is applied at start (1.3 × the system scale).
- `tools/e2e/`: hands-on tests on installed packages. Linux installs the deb or rpm in a Docker container (Ubuntu 26.04, Fedora 44; sway, KWin) and drives the five apps with wtype, a virtual pointer and AT-SPI; Android uses uiautomator on the emulator; Windows installs the MSI in a VM. Procedure in `docs/E2E-TEST.md`.
- `tools/a11y/`: AT-SPI dump and check (`audit.sh`), Tab path (`tab-walk.sh`), static Slint check (`slint-lint.py`), contrast maths (`contrast.py`), contrast measured on a screenshot (`pixel-contrast.py`). `tools/warnings.sh`: the warning sweep in one run.

### Fixed
- Desktop Todo: N (new task) did nothing on a first run. The default list is now created when the first task is saved.
- Todo: some actions under a filter (Today, Starred and others) still checked the list screen, left over from §25 where the filter stays apart from the list. A task added with N under Today now gets today's date, under Starred a star, so it stays in view. Reordering and indenting are refused under a filter (they moved tasks among hidden ones). The linger after ticking in the Done filter follows the filter.
- Calc: a result too long even at the smallest size (a radix-mode fraction, up to 128 digits) was cut at the field's edge and hid the base mark. The end now elides and the base mark stays.
- deb and rpm now depend on the Qt Wayland platform plugin (`qt6-wayland`, `qt6-qtwayland`). Installed without recommended packages, the apps did not start in a Wayland session without XWayland or with `GLASSLET_WAYLAND=1`.
- Korean wording: "할일" is now "할 일", "별표표시됨" is "별표 표시됨". The Calc `=` key is named "등호" instead of "계산" (the tab's name). The stored default list name "할일" is kept for sync.
- Phones showed desktop shortcut tips. Each app now has phone tips (`docs/tips-phone-{ko,en}.md`), used on Android (`glasslet_shell::tips::pick_here`).
- Calc result digits looked white on every tint in the dark look. Accent inks (`Look.ink`, `Look.lift`) now keep the accent's hue and raise only its OKLCH lightness as far as contrast needs, instead of `brighter` (whose value overflows) and a mix with white. The result fields are a dark well instead of a white sheen, and the converted result follows the accent too.
- Tooltips drawn away from their button. `KeyTooltip` used window coordinates as its parent's, so inside a parent not at the window's origin (a memo frame on a board) it was off, and every frame on a board drew one more tooltip. It now converts them, and a board shows only its own tooltip. A long tooltip wraps at 360 px.
- A button's tooltip showed once and never again on that button (shared window and icon buttons, Calc history memo and long number). Setting the timer's `running` dropped its binding.
- Secondary text (dates, counts, inactive tabs) fell under 4.5:1 on solid glass. `Look.soft` keeps the design's order of faintness with a floor. Accent text on dark glass (forest, ocean) keeps its hue and is lifted in lightness to reach 4.5:1.
- The plate under text on thin glass got thinner near 65%. Below 80% it now tops the glass up to 80%.
- The screen reader read captions inside buttons on their own, and closed pop-ups and menus (the Qt backend now marks hidden items invisible). Rows, fields and menu items have names and shortcut descriptions.
- Focus taken before a screen reader connected was never announced (Qt backend).
- Tab left Calc's tips dialog for the calculator behind it. "Show tips on start" takes the keyboard focus.
- Korean text in the formal 합쇼체 style throughout.
- Calc's opacity step button stopped at 50% (the shared steps went down to 30%, Calc clamps at 50%).
- Memo's and Clock's top bars on a phone were desktop size (30 px). At 200% text, Memo's search field and Clock's tab labels were cut off.
- Android TalkBack read a nameless whole-window node in Calc.
- Clock's Back closed the page before its confirm dialog. A press on Calc's confirm backdrop did not close it.

### Changed
- Phone top bar buttons follow Day's look: a 44 px circle with a soft fill at rest, an 18 px icon, 2 px apart, an accent fill while what it opens is open. Todo, Memo and Clock use Day's shared `HeadButton` and `PhoneButton`. The panel button of a narrow desktop Todo window is Day's 28 px button too.
- Default glass opacity raised to 0.9 in all five apps (was 0.78–0.88). Secondary and accent text grows stronger with the glass's transparency and keeps 4.5:1 over a white desktop.
- The five desktop apps show one toast at a time; a new one takes the place of the last. Memo shows it in one window, the one last used, instead of the list and every board. Phones keep up to three.
- Memo on Android: a board is called "메모 묶음" in Korean (`strings-android.tsv`). The desktop keeps "보드".
- Korean is the default language of the docs. A doc in two languages keeps Korean under the base name (`README.md`) and English with `-en` (`README-en.md`). Release notes come from `CHANGELOG.md`; the deb and rpm also ship `README-en.md`.
- Five apps alike (docs/UX-GUIDELINES.md §11): the phone top bar (48 px, shared `PhoneButton` and `PhoneTitle`), finger-size phone menus, Calc's colour bar is the shared `ColourBar`, Day's sync icon is the cloud, one About page in the ≡ menu (`glasslet_shell::about`), one toast kind for undoing a deletion.
- Wording: shortcuts as `Ctrl+1`; "Follow the desktop"; "Quit" in Korean as 종료; "The trash is empty." with a full stop.

### Removed
- Snap package. The 0.4.0 Snap did not start (its Qt packages carried jammy's harfbuzz and Mesa, which shadowed gnome-42-2204's), and a strict Snap cannot reach the UNIM input method (Korean and voice input). The release, `packaging/build.sh` and the update check no longer have a Snap. Move a 0.4.0 Snap's data as README-en.md says.

## [0.4.0] 2026-12-11

Glasslet Day and Glasslet Todo join the Suite. The Suite syncs through Google with one or more accounts, every app keeps an error log, and all five apps run on Android from the desktop code (an APK per app on the release, signed with the Suite's key). There is no macOS package; macOS builds from source.

0.3.0 had no GitHub release of its own, so coming from 0.2.1 read its notes in [CHANGELOG-en.md](CHANGELOG-en.md) too: Memo and Clock, Calc's new name and folder, and the `glasslet-suite` packages.

Checked on a headless Linux desktop, a Windows 11 VM and the Android emulator; Google sign-in on Windows was checked with a real account. Not checked yet: every kind of sync with a real Google account (and with several), Korean typing while clicking from one board memo to another, board memos on Windows, Memo's "Open with" in Flatpak and on Windows, touch on a real phone or tablet, and the Snap's window on a real desktop.

### Added

- **Glasslet Day** (`glasslet-day`): a calendar with the views, keys and mouse of Google Calendar
  - Month, week, 4-day, day and list views. The month reads as a table; on the time grid an event is dragged to move it or stretched to change its length
  - A side bar as in Google Calendar: Create, a small month that marks days with events, and a checkbox per calendar. A narrow window folds it into a panel and keeps the 1-day and 4-day grids
  - Repeats with exceptions, quick add, Korean lunar dates, and reminders that ring in Clock
  - Sync with Google Calendar or CalDAV. Todo's tasks with a due date show in the calendar and can be ticked there
- **Glasslet Todo** (`glasslet-todo`): a to-do list with the look, keys and mouse of Google Tasks
  - Lists, subtasks one level deep, sort orders, starred tasks, reminders that ring in Clock, and a trash with Undo. Repeats are set from `glasslet-cli todo` for now; the app shows and rolls them
  - A wide window shows every ticked list as a column of one board, and tasks are dragged between them. A narrow window shows one list with a side panel
  - Filters and search work on the lists shown
  - A two-way mirror of Google Tasks, and Todo's own data synced through Drive
- Day and Todo open settings, trash and help as dialogs inside the window, and go full screen with F11. The button for the side panel is a panel icon. `glasslet-cli day` and `glasslet-cli todo` drive them from scripts.
- **Google sync** for the Suite: memos and every app's settings go to Drive's app data folder. Sign-in needs only the browser, since the client is built in, and every app's settings have the same Google block. The page the browser shows after sign-in is a glass card in the app's language, look and motion.
- **Several Google accounts**: one of them carries Drive sync, and each adds its own calendars to Day and its own lists to the Google Tasks mirror.
- **Memo shares**
  - Android: "To memo" in the share sheet and in the menu over selected text makes a new memo; a memo's ⋮ menu shares it to another app
  - Linux: Memo is in the file manager's "Open with" for `.md` and `.txt` files, and `command | glasslet-memo --new -` makes a memo from a pipe (also into a Memo that is already running)
  - Windows: Memo is offered in "Open with" for `.md` and `.txt` files
  - Only text and Markdown in UTF-8 are taken; the file you shared from is never changed
- **Delete a board** in Memo, from the board's menu or the list. A board that holds memos asks twice; the memos go to the trash with the board, and Undo brings them back. `glasslet-cli memo board list|delete` does it from scripts.
- **Error log** in every app: errors, sign-in and sync failures and crashes go to `logs/<app>.log` on this PC (`%LOCALAPPDATA%\glasslet\logs`, `~/.local/state/glasslet/logs`), at most 1 MB an app, with tokens, codes and e-mail addresses masked. Settings has "Open the log folder", and shows when the last run ended unexpectedly.
- **Android**: Calc, Memo, Clock, Day and Todo, built from the desktop code. A window 600 dp or wider (a tablet, an open foldable) gets the desktop layout of Day and Todo.
- **Snapping**: moving or resizing a Suite window pulls its edges to the screen and to the Suite's other windows, first to a 10 px gap, then flush.
- Every app says "Made with Slint" where it tells about itself.
- [docs/PHILOSOPHY.md](docs/PHILOSOPHY.md): what the Suite stands for and the rules every app follows.

### Changed

- Memo boards: a board's memos are now frames inside the board window, so a board is one window in the taskbar and in Alt+Tab. A click anywhere on a memo, its top band too, brings it forward.
- Only Todo asks Google for Tasks. Calc, Memo and Clock ask only for Drive's app data folder, so their sign-in asks for less.
- Linux runs on Slint's Qt backend; Windows stays on winit.
- Title buttons are in the usual order: minimize, full screen, close.
- License: the apps use Slint under its Royalty-free License 2.0 (see the README).
- Android Calc is signed with the Suite's release key like the other apps. A Calc installed from an earlier test build has to be uninstalled first, which drops its history.
- The release has no macOS dmg any more.
- Calc's result font is now Glasslet LCD, made from DSEG (SIL Open Font License 1.1) to the same size and spacing. Digital-7 Mono, free only for personal use, is gone. The digits are placed from the new font's metrics, so they sit at the same height as before.
- Every package and APK ships THIRD-PARTY-LICENSES.txt with the notices of the fonts, icons, data and Rust crates the apps carry ([docs/LICENSES.md](docs/LICENSES.md)). Calc's About page links to it.

### Fixed

- Windows: Google sign-in, Calc's exchange rates and the update check reach their servers again. The system TLS had been told to trust only a bundled root list, and Windows refused every host ("unable to find any user-specified roots").
- Windows: installing an MSI of the same version now replaces the installed one; before, both stayed and the old programs kept running.
- Flatpak: Google sign-in keeps its token (the Secret Service is allowed and `secret-tool` is in the bundle).
- Every Suite package (deb, rpm, Flatpak, Snap, MSI) now holds Day and Todo; before, they were left out.
- Memos brought back at start take their keys (Ctrl+N, Ctrl+E…) without a click first, also those on a board.
- Linux: a click commits the Korean syllable being composed before it lands, and a frameless window resizes from its border.
- Windows: signs no longer show as boxes, and links open in the default browser.
- Android: signs and Hangul no longer turn into boxes after an app is closed with Back and opened again, and reopening no longer takes about 30 MB more memory each time.
- A settings label keeps its line beside a long value.
- A window last placed on a screen that is gone comes back on the nearest one, and Memo, Day, Todo and Clock start when OpenGL fails.

## [0.3.0] 2026-12-02

The first Glasslet Suite release. Glasslet becomes **Glasslet Calc**, and **Glasslet Memo** and **Glasslet Clock** join it as first versions. Every package holds the whole Suite (Calc, Memo, Clock and `glasslet-cli`), and Clock looks for a new release once a day.

Checked on a headless Linux desktop. Not checked yet: Clock on X11 (tray, always on top, the ringing window), real sounds and notifications, the apps following a live change of GNOME's light/dark or reduced-motion setting, and Memo and Clock on Windows.

### Added

- **Glasslet Memo** (`glasslet-memo`): glass sticky notes on the desktop, each one a plain `.md` file
  - Live view: a memo shows rendered md and you edit it in place, line by line; `Ctrl+E` shows the source. Headings, lists, checkboxes, quotes, code, links and tables are drawn as glass; *Insert table* in the right-press menu, and `Enter` at a table row's end adds a row
  - Select rendered text across lines; the source's left margin selects whole lines
  - The list: every memo, newest first, with a search that finds part of the text, Hangul initials (`ㄱㅎ` finds `기현`) and small typos; pick several and open or delete them together
  - Boards: a board is a sub-folder shown as a small desktop, and its memos are real memo windows kept inside it. Several boards open at once, each in its own window, with its own tint, opacity and always on top. Drag a memo onto a board's anchor to put it in, or out to the desktop; hidden memos are one button away; board menus open in their own window over the board's memos
  - A trash with Undo, a tray icon (closing every window leaves Memo there), autostart, and safe with other editors: Memo never rewrites a file it did not change
  - *Remind me* in a memo's `…` menu: the reminder rings in Glasslet Clock, which opens the memo
- **Glasslet Clock** (`glasslet-clock`): a glass analog clock in the tray
  - Alarms without a limit: days of the week, every n days or weeks, monthly, yearly, Korean lunar dates (1900–2050), and skipping public holidays
  - Several timers and stopwatches at once, with laps
  - A ringing window and system notifications; alarms missed while the computer was off or asleep are shown when it comes back
  - A trash for alarms with Undo, Korean and English
- **`glasslet-cli clock`**: the time in several zones, lunar dates and holidays, alarms, timers, stopwatches and one-off reminders from scripts
- **Updates**: Clock looks for a new release once a day (settings: *Look for updates every day*, *Look for updates now*). After a yes the MSI updates in place (Calc and Memo close and open again), and the deb and rpm too (Linux asks for the password; Clock starts again, Calc and Memo take the new version when opened again); the Flatpak and Snap show the file and the command to install it. A no is not asked again for that version. The download is checked against the release's `SHA256SUMS`
- **Light look** for every app: follow the desktop's light or dark, or set light or dark for each app (`Alt+D`, or the settings page)
- **Motion**: every change of state animates, short and smooth, with timings shared by all apps. When the desktop asks for reduced motion, moves and slides stop and only fades are left
- **Keyboard**: `Tab` reaches every button and shows a focus ring; `Esc` and `F1` work in every window; every menu shows its keys; right-press menus; Calc's Back has a history; scroll bars
- Icons for Memo and Clock (and for the planned Day and Todo) in the Suite's tints

### Changed
- Glasslet is now **Glasslet Calc**, the first app of the Glasslet Suite: the command is `glasslet-calc` and the app id `io.github.from104.glasslet.calc` (`/usr/bin/glasslet` stays as a link for one release). A taskbar pin made for the old id may need to be made again.
- Packages: one Suite package per format, only on the GitHub release (no stores): deb and rpm `glasslet-suite` (replacing `glasslet`), Flatpak `io.github.from104.glasslet` and Snap `glasslet` (the 0.2 names, so they install over 0.2 and keep its settings), and a Windows MSI that replaces 0.2's. AppImage and the Windows setup.exe are gone. The packages are not signed: Windows warns about an unknown publisher the first time.
- Settings, history and rates now live in `calc/` inside the config folder (`~/.config/glasslet/calc/`, `%APPDATA%\glasslet\calc\`). The first start copies the 0.2 files there and leaves the originals, so 0.2 still opens them.
- Inside, the window's parts (title bar, menus, glass bar, dialogs, toasts) and the platform code moved into the shared crates `glasslet-ui` and `glasslet-shell`. Nothing looks or works differently.
- Calc and Memo share six tints: autumn, forest, azalea, amethyst, ocean and grey. A saved older tint moves to the nearest of the six; the high-contrast tint is gone.
- No three-key chords: Calc's converted number is copied and pasted with `Alt+C`, `Alt+V` and `Alt+Insert`, the base mark's place moves with `Ctrl+\`, and `Ctrl+PgUp`/`Ctrl+PgDn` change the mode; Memo's checkbox is `Ctrl+L`.
- A press on the title bar closes every pop-up, and `Esc` closes a pop-up before it ends an edit or a search. Only Clear and Reset have a red Yes.
- Toasts say what was done and move out of the way; buttons are at least 28 px and have tooltips.
- Calc: clearing the history can be undone, an unsent formula is kept, dates follow the language, and its title and SHIFT/LOCK are translated. The glass's opacity is at least 50 %.
- Super is no longer taken for Alt.

### Fixed

- The desktop's sticky Ctrl and Alt now reach every app (the apps have no sticky keys of their own).
- Linux (XIM): Korean being composed shows in the line, also after the first word, and Enter, Tab, the arrows and other keys typed right after 한글 reach the app.
- Windows with UNIM: letters that are not 한글 reach the app; they were dropped, and typing stopped.

## [0.2.2] 2026-11-29

### Changed

- Window size limits as QCalc: at least 400 × 604, at most half the screen's width and two thirds of its height (portrait: two thirds × one third)
- History: a record's ⋮ and memo buttons show only while the pointer is on it

### Fixed

- Windows: the system language was never detected (it sets no `LANG`), so it always started in English; now it reads the user locale
- Windows: history times were in UTC; now local time
- Windows: ⌫, ⇧, ⇪, ✕ and the favourite stars were missing (the fonts lack them); they are drawn now
- Linux (XWayland): resizing the window no longer flickers; the window manager now waits for each new frame (X11 frame sync added to a vendored winit)
- The window comes back at the size and place it had when the app closed; they are also kept every two seconds when they change, so a crash or logout loses little (place: not on native Wayland)
- Windows: the narrow ↔ wide transition plays while the window's edge is dragged (a 16 ms tick keeps animations running inside Windows' size loop)

## [0.2.1] 2026-11-28

### Changed

- The icon is QCalc's four keys (+, M², $, C) on tinted glass
- ≡ sits at the far left of the title bar and opens a window menu: Minimize and Close window first, then modes, pages, tips, help and about, one line each
- Tint and opacity moved into a small bar under one title-bar button; the tint list opens under it as a submenu
- Always on top is a pin next to Minimize, in the tint colour while on; it no longer shows a toast

### Added

- Drag any empty part of the window, or the title bar, to move it; the cursor is a closed hand while dragging

### Fixed

- The short tips failed to load from a Windows checkout (CRLF line ends)

## [0.2.0] 2026-11-27

Everything of QCalc 0.13.7, rebuilt in Rust and Slint.

### Added

- Packages: deb, rpm, AppImage, Flatpak, Snap, Windows MSI and setup.exe, macOS dmg, built by `packaging/build.sh` and the release workflow; the app icon
- Five calculators: calculator, unit (16 categories, 175 units), currency (340 currencies; Frankfurter with fawazahmed0 and jsDelivr as fallbacks; built-in rates offline), radix (bases 2/8/10/16, word sizes, bit operations) and formula (own parser, 26 functions, `@` and `$`)
- QCalc's shift layer (`'` once, twice to lock), constants, memory (MS MR MC M+ M− M× M÷) and quick keys (×10, +5 …)
- History of 100 calculations with local time, memo, search with marked matches, a record menu (copy memo, result, number, time, formula; load into a field; delete with Undo), CSV export and import
- Result fields as QCalc's: the last calculation above the number, the pending operator icon, a memory chip that shows the memory for 3 s, a copy and paste menu on each field, Ctrl(+Shift)+C/V and Insert keys
- Keys: long press runs the other layer, a tooltip shows what ran, hover tooltips show shortcuts, keys that are off say so
- Toasts for done, error and warning with Undo; yes/no dialogs before clearing, importing or resetting
- Settings: tint, number format (grouping, 3 or 4 digits, decimal places) per mode or shared, shift labels on keys, start at 0, screen transitions, language, always on top, export, import, reset
- Short tips at start (QCalc's 15 tips), F1 help, F2 about, F3 settings, F4 history, F5 tips, Esc closes the page
- Frameless translucent window with its own title bar, 13 tints (Glasslet's 4 and QCalc's 9 themes as glass) and an opacity slider
- Narrow and wide (660 px and up) layouts, QCalc's screen transitions, fades on menus, dialogs, tooltips and toasts
- Korean and English; unit and currency names in ten languages
- Screen reader names on every control, and the completed result announced through a live region
- Reads and writes QCalc's settings JSON and history CSV

### Changed (from QCalc)

- Esc closes the page as in QCalc and does not clear; Delete clears
- Key labels grow with the keys
- The main number is in the tint colour and the converted number in white
- Wayland sessions run through XWayland so that always on top works (`GLASSLET_WAYLAND=1` for native Wayland)

### Fixed (QCalc bugs not carried over)

- `5 × %` no longer deletes an unrelated history record
- Odd roots of negative numbers (`-8 ⁿ√ 3`) give −2 instead of NaN
- `tan 90°` reports "Result is undefined" instead of a huge number
- Radix prefixes are `0b` `0o` `0x` (QCalc's were shifted by one)
- Undoing two deletes out of order puts each record back in its place
