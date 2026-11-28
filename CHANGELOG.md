# Changelog

[한국어](CHANGELOG-ko.md)

All notable changes to Glasslet are recorded here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed
- Glasslet is now **Glasslet Calc**, the first app of the Glasslet Suite: the command is `glasslet-calc`, the app id `io.github.from104.glasslet.calc`, and the packages are named `glasslet-calc` (the deb and rpm replace `glasslet`; `/usr/bin/glasslet` stays as a link for one release). A taskbar pin or autostart entry made for the old id may need to be made again. The Flatpak and Snap are new apps beside the old ones and keep their own config folders, so they start without the 0.2 settings and history (export them from 0.2 and import them).
- Settings, history and rates now live in `calc/` inside the config folder (`~/.config/glasslet/calc/`, `%APPDATA%\glasslet\calc\`). The first start copies the 0.2 files there and leaves the originals, so 0.2 still opens them.
- Inside, the window's parts (title bar, menus, glass bar, dialogs, toasts) and the platform code moved into the shared crates `glasslet-ui` and `glasslet-shell`. Nothing looks or works differently.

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
