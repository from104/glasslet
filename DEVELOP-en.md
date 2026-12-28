# Glasslet development guide

[한국어](DEVELOP.md)

## Tech stack

### Core
- **Rust** 2024 edition, Rust 1.95 or newer
- **Slint 1.19**: the interface, with the winit backend. The FemtoVG (OpenGL) renderer comes first, because it gives the frameless window real see-through alpha. The software renderer is the fallback.

### Main crates
| Crate | Why |
|---|---|
| `bigdecimal` | 64-digit decimals for every number |
| `arboard` | the clipboard (Wayland data-control and X11) |
| `ureq` + `native-tls` | exchange rates over HTTPS with the system's TLS (smaller than rustls) |
| `x11rb`, `raw-window-handle` | the KDE blur hint on X11 |
| `libc` | local time for history timestamps (Unix) |

There is no web engine, no JavaScript and no async runtime. The rate fetch runs on a plain thread.

## Getting started

```sh
cargo run -p glasslet-calc                 # debug build (name the app: -p glasslet-memo, -p glasslet-cli)
cargo run --profile fast -p glasslet-calc  # optimized, rebuilds in seconds (target/fast/)
cargo test             # engine, key map, i18n and formatting tests
cargo clippy --all-targets
cargo build --release  # every app in target/release/ (glasslet-calc, glasslet-memo, glasslet-cli)
```

On Linux you need fontconfig, freetype, xkbcommon and OpenGL headers (`libfontconfig-dev libfreetype-dev libxkbcommon-dev libgl-dev` on Debian/Ubuntu).

### Environment variables
| Variable | Effect |
|---|---|
| `GLASSLET_CONFIG_DIR` | the Suite's config root (default `~/.config/glasslet`); Calc saves settings, history and rates in `calc/` inside it |
| `GLASSLET_WAYLAND=1` | run natively on Wayland instead of through XWayland |
| `GLASSLET_DEBUG_KEYS=1` | print every key text the app receives |
| `SLINT_BACKEND` | force a Slint backend, e.g. `winit-software` |

## Project structure

```
crates/
  glasslet-calc-core/       the engine: no UI dependency, unit-tested
    src/lib.rs              Calculator: typing, operators, memory, history records
    src/keys.rs             keypads as data tables (per mode, base and shift layer) and key ids
    src/formula.rs          the formula parser and evaluator (no mathjs)
    src/math.rs             transcendental functions on 64-digit decimals
    src/radix.rs            bases, word sizes, bit operations
    src/units/              unit table (generated from QCalc) and conversion
    src/currency/           currency table, built-in rates, rate merging
    src/format.rs           number format and Prefs (QCalc settings JSON + "glasslet" extras)
    src/history.rs          history CSV (QCalc columns + expression)
    src/i18n/               strings.tsv (interface), names.tsv (units, currencies), t()/tf()
    tests/shift_layer.rs    keys → result tests (arithmetic, memory, history undo)
  glasslet-calc/            Glasslet Calc, the app (binary glasslet-calc)
    src/main.rs             glue: key ids → engine, engine state → view, files, clipboard,
                            toasts, menus
    ui/app.slint            AppWindow and CalcFace (result fields, keypad, the calculator's overlays)
    ui/parts.slint          Txt (the calculator's words), structs, GlassKey
    ui/history.slint        the history page
    ui/fonts/               Glasslet LCD (the result digits; DSEG, OFL 1.1, tools/fonts/make-lcd.py)
    docs/                   help and tips (ko, en), compiled in
  glasslet-cli/             the Suite's command line (binary glasslet-cli, no UI dependency)
    src/main.rs             a subcommand per app, global options (`--json`, `--config-dir`), exit codes
    src/cli.rs              shared option parsing, stdin, JSON output, the UTF-8 console on Windows
    src/calc.rs             the `calc` subcommand (formulas, units, currency, radix, history, memory)
    src/clock.rs            the `clock` subcommand (time, lunar dates, alarms, timers, stopwatches, reminders)
    tests/cli.rs            CLI integration tests
  glasslet-memo-core/       Memo's logic, no UI: md files in folders, boards, search, trash
    src/store.rs            the data folder (boards are folders, memos are .md files)
    src/board.rs            a board's card layout (.glasslet/board.json)
    src/md.rs               rendered md, line by line
    src/search.rs           part of the text, Hangul initials, small typos
    src/prefs.rs            settings and window places (memo/settings.json)
  glasslet-memo/            Glasslet Memo, the app (binary glasslet-memo)
    src/main.rs             glue: windows, list, boards, trash, tray, keys
    ui/                     memo window, list, board (Slint)
  glasslet-cal-core/        the shared calendar, no UI: Korean lunar dates (1900–2050), holidays, repeat rules
  glasslet-clock-core/      Clock's logic, no UI: alarms, timers, stopwatches, reminders, its files
  glasslet-clock/           Glasslet Clock, the app (binary glasslet-clock)
    src/main.rs             glue: the window, tray, ringing, keys
    src/ring.rs, sound.rs   the ringing window and the alarm sounds
    src/update.rs           the daily update check and its dialog
    ui/                     the face, tabs, sheets (Slint)
  glasslet-shell/           shared by every Suite app, no Slint markup
  glasslet-num/             number conversions (`to_int` saturates, `to_index`, `to_f32`, `to_f64`), used instead of `as`
    src/lib.rs              display server choice (XWayland), open_url
    src/window.rs           KDE blur, X11 frame keeping, size limits, position, Windows live resize
    src/drag.rs             moving a frameless window by a drag on its glass
    src/paths.rs            config root and app folders (calc/, memo/), copying 0.2 files, atomic saves
    src/pick.rs             the system folder dialog (XDG portal, kdialog or zenity, Windows shell)
    src/time.rs             local time without a time crate
    src/instance.rs         one running copy per app, and an inbox other processes write to
    src/reminders.rs        the reminders folder Memo writes and Clock rings
    src/desktop.rs          notifications with buttons, whether a tray host is there (D-Bus)
    src/look.rs             light or dark per app, and the desktop's reduced motion
    src/tint.rs             the six shared tints, and old tint names
    src/update.rs           the release check, SHA-256, installing an update (feature `update`, Clock only)
  glasslet-ui/              the shared glass UI, imported as "@glasslet-ui/…"
    ui/shell.slint          GlassPanel, TitleBar, WindowMenu, PopupMenu, GlassBar, TintList,
                            ConfirmDialog, KeyTooltip, ToastStack, Picker, buttons, MoveHandle
    ui/base.slint           UiTxt (the shell's words), Tip, Tint, Tints, PickItem, Motion, Ease
    ui/pages.slint          settings, help and about pages, Icon, IconButton
    ui/icons.slint          Material icon paths
    ui/glass.slint          ColourBar, SearchField
    ui/time.slint           ClockFace, Ring, TimeKeypad, Chip, Switch
docs/                       design notes, the port plan, the headless sway config
tools/vp/                   a virtual pointer for clicks in headless tests
```

## How it fits together

- **The engine decides, the view shows.** `glasslet-calc-core` holds every rule. The Slint view only shows state and sends key ids (`"add"`, `"ms"`, `"page:settings"`, `"rec-del:12"` …).
- **One way in.** Keys, buttons, menu entries and the keyboard all end in `press(app, ui, id)` in `main.rs`. It changes the `App` state and returns a notice or an error.
- **One way out.** `refresh(ui, app, error, notice)` writes the whole state to the view: fields, keys, history, pages. Errors and notices become toasts.
- **Keys are data.** A keypad is a table of `KeyDef { id, label, spoken, kind, keys }` in `keys.rs`, with a base layer and a shift layer per mode. The keyboard map, the hover tooltips and the long press all come from the same table.
- **Overlays live in AppWindow.** Toasts (`toast()`), pop-up menus (`MenuEntry`), the yes/no dialog (`show_confirm`), the tips dialog and every tooltip (the `Tip` global) are drawn above everything else, so nothing clips them.

## Rules

1. **Logic only in `glasslet-calc-core`**, with a unit test.
2. **QCalc is the oracle.** Port behaviour from `~/work/qcalc/src/core/calculator` and its tests. Where QCalc has a bug, fix it here, note it in `ROADMAP-en.md` ("Known follow-up from QCalc") and add a test.
3. **Glass is drawn.** Use translucent fills, gradients and light spots. Never depend on compositor blur.
4. **Size matters.** Check `target/release/glasslet-calc` after adding a dependency, a font or data.
5. **Keys are one character where possible.** The apps are built for people with disabilities, so avoid modifier combinations.
6. **Every visible string goes through `t()`** and has a Korean row in `strings.tsv`.
7. **Zero warnings.** No rustc, clippy, Cargo or Slint warning on any target. Fix the cause, never `#[allow]`/`-A`/a lint setting, and check before every commit (see "Warnings").

## Common tasks

### Add a key
1. Add a `k(id, label, spoken, kind, &[keys])` entry to the mode's table in `keys.rs` (base or shift layer, same place).
2. Handle the id in `keys::press` (engine keys) or in `press` in `main.rs` (app keys).
3. Add the spoken name to `strings.tsv`.
4. Add the keyboard text to the `keyboard` test in `src/keys.rs`. For a key that calculates, also add its result to the table in `tests/shift_layer.rs`.

### Add a setting
1. Add the field to `Prefs` in `format.rs`, with its default, JSON read (`merge_json`) and write (`to_json`). QCalc's keys go where QCalc keeps them; Glasslet's own go under `"glasslet"`.
2. Add a row in `setting_rows` and its action in `setting` in `main.rs`.

### Add a string
Add a line to `crates/glasslet-calc-core/src/i18n/strings.tsv`: the English text, a tab, the Korean text, then 8 tabs for the other languages. `{}` marks a value. A line break in a toast is written as `\n`. The `tables_are_complete` test fails when a row lacks Korean.

### After a CLI change
When a `glasslet-cli` command or its help changes, run `tools/agent-skill/gen.sh` to rebuild the agent skill's `skills/glasslet/references/`. `--check` only compares. Add a new command's use and cautions to `skills/glasslet/SKILL.md` by hand (`skills/README-en.md`).

## Check it on screen without touching your desktop

A headless sway shows the app without a monitor and needs no screenshot permission:

```sh
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 env -u DISPLAY sway -c docs/sway-headless.conf &
export WAYLAND_DISPLAY=wayland-1          # the new socket in $XDG_RUNTIME_DIR
GLASSLET_CONFIG_DIR=/tmp/gl-test env -u DISPLAY target/release/glasslet-calc &
wtype -k Delete '12*3' -k Return          # one wtype call; each call drops its first key
grim shot.png
```

- **Ctrl and Alt:** `wtype -M ctrl` works only in apps wired to `OsModifiers` (Calc, Memo); elsewhere press the key itself: `wtype -k Delete -P Control_L -k f -p Control_L`.
- **Clicks:** `tools/vp/build.sh`, then `tools/vp/vp 420 720 m 200 170 d 272 s 80 u 272` (output size, move, button down/up; 272 left, 273 right; `s` sleeps in ms). Get the output size with `swaymsg -t get_outputs`.
- **Window size:** `swaymsg output HEADLESS-1 resolution 900x720` and `swaymsg '[app_id="io.github.from104.glasslet"] resize set 860 690'`.
- Use a scratch `GLASSLET_CONFIG_DIR` so tests leave your history alone, and stop the processes by PID.

## Packages

`packaging/build.sh <targets>` writes packages to `dist/`. A tag `v*` runs `.github/workflows/release.yml`, which builds them all on CI and attaches them to the GitHub release.

| Target | Tool | Notes |
|---|---|---|
| `deb` | `dpkg-deb` | `glasslet-suite`; Linux binaries: build on the oldest distribution you support (CI: Ubuntu 22.04). `BIN_DIR=` uses built binaries |
| `rpm` | `rpmbuild` | `glasslet-suite` |
| `flatpak` | `flatpak-builder`, KDE 6.10 runtime, SDK and `rust-stable` extension | `io.github.from104.glasslet`, five apps and the CLI, builds from source (`packaging/flatpak/`) |
| `msi` | WiX 4+ (`dotnet tool install --global wix`, `WixToolset.UI.wixext`) on Windows, after a release build | `packaging/windows/glasslet-suite.wxs`; keep its UpgradeCode (0.2's) |
| `sums` | `sha256sum` | `SHA256SUMS` of what is in `dist/`, which the update check needs |
| macOS dmg | `packaging/macos/make-dmg.sh` on macOS | Calc only; not on the release |

The file names are fixed (`glasslet-suite_<v>_amd64.deb`, `GlassletSuite-<v>-x86_64.msi` …): the update check (`glasslet-shell::update`) looks for them on the release. Each package leaves a marker saying how it was installed (`/usr/share/glasslet/package`, `package.txt` beside the exes); a copy without one (a zip, a build from source) is only told about a release, never updated.

The Windows (MSVC) programs carry the C runtime (`crt-static` in `.cargo/config.toml`). A new Windows has no `VCRUNTIME140.dll`, so `packaging/build.sh msi` refuses programs that need it. Test an install on a clean Windows without the redistributable.

A Windows build from Linux: `cargo build --release --target x86_64-pc-windows-gnu` (mingw-w64). The icon (`packaging/icons/`, from `glasslet.svg`) goes into every package and, through `build.rs`, into `glasslet.exe`. Android APKs are built by `release-apks.sh` in the release steps below (docs/MOBILE-BUILD.md).

### Release

The release carries the deb, rpm, Flatpak, MSI and five Android APKs, one per app. No Snap, no macOS dmg. Do these in order; with any step missing, make no tag.

1. **Warnings and tests.** `tools/warnings.sh` prints `warnings: 0` (see "Warnings"); `cargo test --workspace` passes.
2. **Version.** `version` in the root and `mobile/{calc,memo,clock,day,todo}/rust` `Cargo.toml` and each `Cargo.lock` (`cargo update -w --offline`, also in `mobile/shared/rust`, or `cargo deny` fails in CI), `versionName` and `versionCode` (plus one) in those five apps' `android/app/build.gradle`, a `<release>` in every `packaging/*.metainfo.xml`, the examples in the `glasslet-suite.wxs` and `release-apks.sh` comments. Remake `THIRD-PARTY-LICENSES.txt` with `tools/licenses/gen.sh`.
3. **Docs.** Move `[Unreleased]` in both changelogs under `## [X.Y.Z] date` and write what was checked and what was not. The release notes come from that section of `CHANGELOG.md`. The package file names in the README, the ROADMAP. If the date slips, fix it in the changelogs and the metainfo together.
4. **Secret.** The repository secret `GLASSLET_GOOGLE_CLIENT_JSON` (`gh secret list`). Without it release.yml stops. The machine that builds the APKs needs `.secrets/google-client.json` (or `GLASSLET_GOOGLE_CLIENT`); without it the APKs build silently with no Google client ([GOOGLE-SIGN-IN.md](docs/GOOGLE-SIGN-IN.md)).
5. **Test build.** Run release.yml by hand (`gh workflow run release.yml --ref devel`). The packages stay as that run's artifacts; no release is made. If the tag of step 8 is on the same commit, the release carries these very packages. The APKs: `sh mobile/<app>/build.sh` on the machine with the release key.
6. **Install test.** Put the packages and APKs of 5 in one folder, those of the last release in another, and run the release test suite: `tools/e2e/suite.sh NEW OLD OUT` ([REAL-DEVICE-TEST-en.md](docs/REAL-DEVICE-TEST-en.md)). Its ten lanes cover new installs and upgrades of the deb, rpm, Flatpak, MSI and APKs; the single scripts are in [E2E-TEST.md](docs/E2E-TEST.md). In each package also check the version and the built-in Google client (the `client_id` in the binaries). If code changes, start again from 5. A green CI is not enough.
7. **Google sign-in.** Sign in and sync once with a real account in an installed package. The account's owner does this; a test session never presses sign-in or sync.
8. **Tag and publish.** After approval, push the tag `vX.Y.Z`. release.yml makes a draft release from the packages of that commit's test build (step 5), or builds them when there is none. On the machine with the release key run `packaging/android/release-apks.sh vX.Y.Z` (`--no-build` for the APKs tested in 6): it checks the key and the version, adds the APKs and their `SHA256SUMS` lines, and publishes the release. Then check the release's assets and `SHA256SUMS`.
9. **One-line install.** `tools/install/install.sh` and `install.ps1` find the latest release themselves; nothing to change. Check in a clean container that `curl -fsSL https://glasslet.atit.app/install.sh | sh` installs the new version. If the skill changed, `tools/install/pin-skill.sh vX.Y.Z` rewrites the pin and hashes in `skill.sh` and `skill.ps1`; commit that. Copy the four scripts into `public/` of the glasslet.atit.app site and deploy it (`npx wrangler deploy`).

## Files and compatibility

| File | Format |
|---|---|
| `settings.json` | QCalc's settings export shape; Glasslet's own keys under `"glasslet"` |
| `history.csv` | QCalc's CSV columns plus `expression` for formula records |
| `rates.json` | the last fetched rates and when |

Import accepts a QCalc or Glasslet CSV or JSON, as text, as a path, or as a `file://` URI copied from a file manager.

## Warnings

The build is warning-free: rustc, clippy, Cargo's manifest lints and the Slint compiler, on Linux (Qt), the Windows check (`--target x86_64-pc-windows-gnu`) and each Android workspace (`mobile/*/rust`). Keep it so, and fix the cause rather than adding `#[allow]`.

- Check each app on its own too (`cargo check -p glasslet-day --all-targets`): `--workspace` unifies features, so it can hide a warning an app's own build has.
- clippy runs with `pedantic` (`[workspace.lints]` in the root `Cargo.toml`, the same in each Android manifest). Numbers convert through `glasslet-num`, not `as`. Saved files name their keys apart from the fields, so grouping a settings struct leaves the format as it was.
- Android: `cargo ndk -t arm64-v8a -P 30 check --all-targets` (and `clippy`) in `mobile/<app>/rust` needs `JAVA_HOME` (21), `ANDROID_JAR` and `ANDROID_BUILD_TOOLS_VERSION` set as in `build.sh`; `cargo ndk` rejects `--message-format`.
- `glasslet-ui` is a **build-dependency** whose `ui_dir()` the build script calls. Cargo's `unused_dependencies` lint cannot see a `links`/`DEP_*` variable read, so that older way was reported as unused.
- A fix must build on every target: code shared with Android sees the phone's stand-in types (`mobile/shared/rust/src/desktop.rs`, `Clipboard` in Calc's `platform.rs`). Stand-ins for types with fields are braced (`pub struct Mover {}`) so `Mover::default()` is right on both; `clippy --fix` on Android once rewrote it to a unit literal that broke Windows.
- Known clippy false positive: on Android only, `missing_const_for_thread_local` fires on `thread_local!` blocks whose initializers are already `const { … }` (Calc, Day, Clock, Todo). It is not in our code; leave it, do not `allow` it.
- A Slint deprecation (e.g. `viewport-y` → `content-y`) or binding-loop warning is printed by the build script as `warning: <crate>@<version>: …`.

After adding or updating a dependency, run `tools/deny.sh` (cargo-deny, `deny.toml`): security advisories, licenses and sources, for the desktop workspace and the Android apps' lock files. Keep the allowed licenses the same as in `about.toml`.

## HTTPS roots

Every desktop HTTPS client (Google sign-in and sync in `glasslet-google`, Calc's rates, the CLI's rates, the update check in `glasslet-shell`) uses ureq on the system TLS (`TlsProvider::NativeTls`) **with `RootCerts::PlatformVerifier`**, so it trusts the system's own roots.

- ureq's default roots are `RootCerts::WebPki`: with native-tls that turns the system's roots off and trusts only a bundled copy. On Windows, Schannel builds the chain to a root from the Windows store, and native-tls then wants that exact certificate among ours; Google's chain did not match, so 0.4.0 test builds failed every sign-in with "native-tls: unable to find any user-specified roots in the final cert chain" (rates and update checks failed quietly the same way). Linux and macOS passed, so only a Windows run shows it.
- The manifests ask for `ureq/native-tls-no-default`, which leaves the bundled roots out (smaller). A client that forgets `PlatformVerifier` then panics at its first handshake on every platform; `glasslet-google`'s `tls_setup_reaches_a_handshake` test catches that offline.
- Android uses rustls with its bundled web roots (`tls-rustls`): there is no system store to link, and rustls matches roots by key, so the problem above does not arise. Never set `PlatformVerifier` on rustls: without ureq's `platform-verifier` feature it panics.
- Checked 2026-12-08 on the win11 VM: the old setup reproduced the error, the new one reached Google.

## Test secrets and /tmp

A scratch run (`GLASSLET_CONFIG_DIR` and friends) keeps sign-in tokens as files in `<that folder>/secrets/`, not in the keychain (`glasslet_shell::secrets`). On Ubuntu with systemd 258+, `/tmp` is a tmpfs with a **per-user quota of 80%** of its size (`usrquota`, set by logind). When builds or scratch folders in `/tmp` pass it, every write there fails with "Disk quota exceeded (os error 122)", and a scratch run's sign-in failed with "keychain: Disk quota exceeded" (2026-12-09). It was never the keychain: the error now names the test secrets folder, and a failed store leaves no empty file. Free `/tmp` or keep scratch folders under `~`. Check the quota with `quotactl_fd` (or `quota -vs` where installed).

## Notes

- **Wayland:** there is no "always on top" request on Wayland, so Glasslet starts through XWayland and scales by `Xft.dpi` (GNOME's text scaling is taken back out).
- **Blur behind the window:** only KDE (X11 hint). GNOME needs a Shell extension; see `ROADMAP-en.md`.
- **Screen readers:** AccessKit joins AT-SPI only while a screen reader is on (`org.a11y.Status IsEnabled`).
