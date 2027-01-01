# Glasslet Suite

[한국어](README.md)

Small desktop apps that look like panes of glass, made to be used from the keyboard.

![Glasslet Calc in a wide window: unit mode beside the history](docs/screenshot.png)

Glasslet is a family of native programs written in Rust with a [Slint](https://slint.dev) interface. There is no web engine inside. Each app is its own small executable, and they share one look, one config folder and one set of glass parts.

## Why Glasslet

- **Everything from the keyboard.** Every action has a one-key or short shortcut, because the apps are built for people with disabilities. The desktop's own sticky keys reach the apps.
- **Glass you can see through.** Frameless, translucent windows with tints and an opacity slider. The glass is drawn by the app, so it looks the same on every desktop.
- **Small and fast.** No web engine and no JavaScript.
- **Your files stay plain.** Calc reads and writes QCalc's JSON and CSV; Memo keeps each note as an ordinary `.md` file.
- **Korean and English**, chosen from the system or in Settings.

## Apps

| App | Binary | What it is | Status |
|---|---|---|---|
| [Glasslet Calc](crates/glasslet-calc/README-en.md) | `glasslet-calc` | The successor of [QCalc](https://github.com/from104/qcalc): five calculators (basic, unit, currency, radix, formula) with 64-digit precision and a history | Works, QCalc 0.13.7 parity |
| [Glasslet Memo](crates/glasslet-memo/README-en.md) | `glasslet-memo` | Glass sticky notes on the desktop, kept as md files, with a list, boards, shares in and out, a trash and locked (encrypted) memos | In 0.3.0; lock in 0.4.1 |
| [glasslet-cli](crates/glasslet-cli/README-en.md) | `glasslet-cli` | One command-line tool for scripts, a subcommand per app | `calc`, `clock`, `day`, `memo` and `todo` work |
| [Glasslet Clock](crates/glasslet-clock/README-en.md) | `glasslet-clock` | A glass clock in the tray (hands or flip-clock face): alarms (also lunar dates), timers, stopwatches, world clocks and Android home-screen widgets | In 0.3.0; flip clock and two widgets in 0.4.7; glass tile screens and one more widget in 0.4.8 |
| [Glasslet Day](crates/glasslet-day/README-en.md) | `glasslet-day` | A calendar with Google Calendar's keys and mouse: day, 4-day, week, month and agenda views, lunar dates, two-way sync with Google Calendar or CalDAV | First version, in 0.4.0 |
| [Glasslet Todo](crates/glasslet-todo/README-en.md) | `glasslet-todo` | A to-do list with Google Tasks' keys and mouse: lists, subtasks, due dates, two-way sync with Google Tasks | First version, in 0.4.0 |

## Build and run

You need Rust 1.95 or newer. On Linux the apps use Qt 6, so you also need its headers and the fontconfig, freetype, xkbcommon, OpenGL and OpenSSL ones (`qt6-base-dev qmake6 libfontconfig-dev libfreetype-dev libxkbcommon-dev libgl-dev libssl-dev` on Debian/Ubuntu).

The workspace has several programs, so name the one to run with `-p`:

```sh
cargo run --profile fast -p glasslet-calc    # everyday runs: a change rebuilds in seconds
cargo run --profile fast -p glasslet-memo
cargo run --profile fast -p glasslet-clock
cargo run --profile fast -p glasslet-day
cargo run --profile fast -p glasslet-todo
cargo run --profile fast -p glasslet-cli -- calc "2^64+1"
```

The `fast` profile is optimized but skips whole-program LTO, and its builds go to `target/fast/`. The `release` profile makes the small binaries that go into packages:

```sh
cargo build --release      # every app, in target/release/
cargo test                 # every crate
```

See [DEVELOP-en.md](DEVELOP-en.md) for the code layout, the rules and how to test on a headless display.

## Where things are kept

| What | Linux | Windows | macOS |
|---|---|---|---|
| Settings (each app in its own folder: `calc/`, `memo/`, …) | `~/.config/glasslet/` | `%APPDATA%\glasslet\` | `~/Library/Application Support/glasslet/` |
| Memo's notes (md files) | `~/.local/share/glasslet/memo/` | `%APPDATA%\glasslet\memo\` | `~/Library/Application Support/glasslet/memo/` |
| Day's events (.ics files) and Todo's tasks | `~/.local/share/glasslet/day/`, `…/todo/` | `%APPDATA%\glasslet\day\`, `…\todo\` | `~/Library/Application Support/glasslet/day/`, `…/todo/` |
| Error logs (`<app>.log`) | `~/.local/state/glasslet/logs/` | `%LOCALAPPDATA%\glasslet\logs\` | `~/Library/Logs/glasslet/` |

`GLASSLET_CONFIG_DIR` moves the settings folder; `GLASSLET_MEMO_DIR`, `GLASSLET_DAY_DIR` and `GLASSLET_TODO_DIR` (or each app's settings) move that app's data. Google sign-ins and CalDAV passwords are in the system keychain, never in these folders.

## Packages

Each GitHub release has one package per format with the whole Suite inside: deb and rpm (`glasslet-suite`), Flatpak and a Windows MSI. The Windows MSI is also in winget; there is no other store. Clock looks for a new release once a day and updates the MSI, deb and rpm in place. There is no macOS package, and the macOS build is not checked: nobody here can test it. `packaging/build.sh <targets>` builds them yourself; see [DEVELOP-en.md](DEVELOP-en.md#packages) and [PACKAGING-PLAN.md](docs/PACKAGING-PLAN.md).

### One-line install

```sh
curl -fsSL https://glasslet.atit.app/install.sh | sh      # Linux x86_64
```

```powershell
irm https://glasslet.atit.app/install.ps1 | iex           # Windows 10, 11 (PowerShell)
```

It downloads the package of the latest release, checks it against that release's `SHA256SUMS` and installs it. On Linux it keeps the format already installed; otherwise deb where apt is, rpm where dnf or zypper is, else Flatpak (`--user`). deb and rpm ask for sudo, the MSI for admin rights, once. The same version is left as is, and a newer installed version is never replaced by an older one. `GLASSLET_FORMAT=deb|rpm|flatpak` picks the format, `GLASSLET_VERSION=0.4.0` the version. The scripts are in [tools/install/](tools/install/).

### winget (Windows)

```powershell
winget install from104.GlassletSuite
```

It installs the MSI of the release. Microsoft approves each new version, so it can appear in winget later than on GitHub.

### Packages by hand

```sh
sudo apt install ./glasslet-suite_0.4.8_amd64.deb
sudo dnf install ./glasslet-suite-0.4.8-1.x86_64.rpm
flatpak install --user GlassletSuite-0.4.8-x86_64.flatpak
```

Install the Flatpak once, either `--user` or system-wide. With both, Flatpak runs the `--user` copy and its menu entries win, so an older copy there hides a newer system one; `flatpak list --app` shows both, and `flatpak uninstall --user io.github.from104.glasslet` removes the user copy (your notes and settings stay).

Each package keeps its own settings and notes, because Flatpak moves an app's folders into its sandbox: deb and rpm use `~/.config/glasslet` and `~/.local/share/glasslet`, Flatpak `~/.var/app/io.github.from104.glasslet/config/glasslet` and `…/data/glasslet`. Use one package on a computer. To move, turn on Google sync in both, or copy the folders while the apps are closed.

There is no Snap after 0.4.0. The 0.4.0 Snap did not start, and a strict Snap cannot reach the UNIM input method (Korean and voice input). Its settings and notes are in `~/snap/glasslet/current/.config/glasslet` and `…/.local/share/glasslet`; copy them to the deb or Flatpak folders above, then `sudo snap remove glasslet`.

Calc, Memo, Clock, Day and Todo also build for Android, each as its own app ([MOBILE-BUILD.md](docs/MOBILE-BUILD.md)). Each release carries one APK per app (`GlassletCalc-0.4.8-android.apk` …), all signed with the same key; there is no store.

The packages are not signed. On Windows, SmartScreen warns about an unknown publisher the first time: choose *More info*, then *Run anyway*.

## Crates

| Crate | What it holds |
|---|---|
| [glasslet-shell](crates/glasslet-shell/README.md) | What every app shares in Rust: display server choice, window helpers, config folders, atomic saves, local time, sticky modifiers |
| [glasslet-ui](crates/glasslet-ui/README.md) | The shared glass UI in Slint: window shell, menus, dialogs, toasts, tints, icons, settings and help pages |
| [glasslet-calc-core](crates/glasslet-calc-core/README.md) | Calc's engine: 64-digit arithmetic, units, currency, radix, formulas, history. No UI |
| [glasslet-memo-core](crates/glasslet-memo-core/README.md) | Memo's logic: md files in folders, boards, search, trash. No UI |
| glasslet-clock-core | Clock's logic: alarms, timers, stopwatches, reminders, its files. No UI |
| glasslet-cal-core | The shared calendar: Korean lunar dates (1900–2050), public holidays, repeat rules. No UI |
| glasslet-day-core, glasslet-todo-core | Day's events (.ics files) and Todo's lists and tasks. No UI |
| glasslet-google, glasslet-drive | Google sign-in and Drive's app data folder |
| glasslet-memo-sync, glasslet-settings-sync, glasslet-day-sync, glasslet-todo-sync | Sync: memos and settings through Drive, events through Google Calendar or CalDAV, tasks through Google Tasks |

## Documents

What the Suite stands for, and the rules every app follows, are in [docs/PHILOSOPHY.md](docs/PHILOSOPHY.md) (Korean). Design notes, plans and reviews are in [docs/](docs/README.md). Changes are listed in [CHANGELOG-en.md](CHANGELOG-en.md), plans in [ROADMAP-en.md](ROADMAP-en.md).

## Contributing

See [CONTRIBUTING-en.md](CONTRIBUTING-en.md) for translations, accessibility and bug reports, and [DEVELOP-en.md](DEVELOP-en.md) for building and the code layout.

## License

The Glasslet code is under the [MIT](LICENSE) license. The apps use [Slint](https://slint.dev) under its [Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md): each app shows "Made with Slint" where it tells about itself (Calc's About page, the bottom of the other apps' settings), and the badge is here. Other people's fonts, icons, data and crates keep their own licenses: see [docs/LICENSES.md](docs/LICENSES.md) and [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), which every package ships.

[![#MadeWithSlint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png "#MadeWithSlint")](https://slint.dev)
