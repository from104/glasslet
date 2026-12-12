# Licenses

Glasslet's own code is under the [MIT License](../LICENSE). The apps also
carry other people's work, each under its own license. The full texts and the
list of every Rust crate are in [THIRD-PARTY-LICENSES.txt](../THIRD-PARTY-LICENSES.txt),
which every package and APK ships (Linux `/usr/share/doc/glasslet-suite/`,
Flatpak `/app/share/licenses/io.github.from104.glasslet/`, Windows next to the
programs, macOS in the app's `Resources`, Android in the APK's assets).

## What is in the apps

| Work | Where | License |
|---|---|---|
| [Slint](https://slint.dev) 1.19 (desktop), 1.20 (Android) | every app | [Slint Royalty-free 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md): each app shows "Made with Slint" where it tells about itself (Calc's About page, the bottom of the other apps' settings), and the README carries the badge |
| Slint's "Made with Slint" logo, © SixtyFPS GmbH | `crates/glasslet-ui/ui/logo.slint` | [CC-BY-ND-4.0](https://creativecommons.org/licenses/by-nd/4.0/), not MIT; the SVG's paths drawn as Slint paths, unchanged |
| Slint sources, patched | `vendor/slint`, `vendor/slint-android` | their own (`LICENSES/` in each crate); see each folder's README for the patch |
| winit, patched | `vendor/winit` | Apache-2.0 (`vendor/winit/LICENSE`) |
| Glasslet LCD, Calc's result font and Clock's digital face | `crates/glasslet-ui/ui/fonts/` | SIL OFL 1.1 ([OFL.txt](../crates/glasslet-ui/ui/fonts/OFL.txt)): made from [DSEG](https://github.com/keshikan/DSEG) by keshikan by `tools/fonts/make-lcd.py`; "DSEG" is a Reserved Font Name, so the changed font has its own name |
| Inter, Slint's fallback font | inside Slint | SIL OFL 1.1 with Reserved Font Name |
| Google's [Material Icons](https://github.com/google/material-design-icons) path data | `crates/glasslet-ui/ui/icons.slint`, each app's `ui/parts.slint` | Apache-2.0 |
| Pictogrammers' [Material Design Icons](https://github.com/Templarian/MaterialDesign) path data (`chip`, `op-*`) | `crates/glasslet-ui/ui/icons.slint` | Pictogrammers Free License: the icons are Apache-2.0 |
| Korean lunar table, from [korean_lunar_calendar](https://github.com/usingsky/korean_lunar_calendar_py) (KASI data) | `crates/glasslet-cal-core/src/lunar_table.rs` | MIT (notice in the file) |
| Rust crates (about 550, desktop and Android) | linked into the apps | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, BSL-1.0, Unlicense, CDLA-Permissive-2.0 (webpki-roots, Android) |

The app icons are Glasslet's own (MIT).

## Linked or bundled by a package

- **Qt 6** (LGPL-3.0): Linux builds draw through Slint's Qt backend and link
  the system's Qt (`.deb` and `.rpm` depend on it) or the KDE runtime's
  (Flatpak). No package carries its own copy of Qt.
- **Flatpak** also builds [libsecret](https://gitlab.gnome.org/GNOME/libsecret)
  (LGPL-2.1-or-later) and [UNIM](https://github.com/from104/unim)'s Qt module
  (MIT); flatpak-builder copies their license files to
  `/app/share/licenses/io.github.from104.glasslet/<module>/` (checked 2026-12-10).

## Only in the source tree

These are build or test tools, not in any package:

- `mobile/*/android/gradle/wrapper/gradle-wrapper.jar`: the Gradle wrapper
  (Apache-2.0, [Gradle](https://gradle.org)).
- `tools/vp/vp.xml`: shortened from wlroots' `wlr-virtual-pointer-unstable-v1.xml`
  (MIT, notice in the file).

## Updating

After adding or updating a Rust dependency, run `tools/licenses/gen.sh`
(it needs `cargo install --locked cargo-about --features cli`) and commit the
new `THIRD-PARTY-LICENSES.txt`. `about.toml` lists the licenses Glasslet
accepts; cargo-about stops on any other. A new font, icon set or data file
gets a row above and a part in `tools/licenses/merge.py`.
