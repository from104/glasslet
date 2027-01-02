# Glasslet — notes for agents

This file is the one source; `CLAUDE.md` only imports it. Do not copy rules there.

The successor of QCalc (`~/work/qcalc`): a Rust and Slint glass-panel calculator.
Goals, in order: pretty, powerful, small, fast.

## 작업 규칙 (기현님, 2027-01-02)
아래 「Rules」나 다른 문서와 어긋나면 이 절이 우선한다.
- 로컬 폴더(`~/work/glasslet`)에서 작업한다. 병합하면 로컬 `devel`도 바로 최신으로 맞춘다.
- 기현님의 작업에는 PR을 만들지 않는다. 기현님이 승인하면 `devel`에 병합하고 푸시한다.
- 빌드는 이어서 하고, 시험은 바뀐 곳에 걸리는 것만 돌린다. 전체 CI는 릴리스 직전에만 돌린다.
- 커밋 전에 다른 AI 모델로 검증한다(보통 `agy`, 방법은 `docs/skills/glasslet-release/SKILL.md` 「교차 검증」).
- 설치, 삭제, 공개, 릴리스는 기현님이 그 일을 직접 말했을 때만 한다.
- 비밀 열쇠, 암호, 개인정보는 저장소, 로그, 대화에 남기지 않는다.

## Rules
- **Logic only in `glasslet-calc-core`.** It has no UI dependency and is unit-tested. The Slint view only shows state and sends key ids.
- **Glasslet Suite** (`docs/SUITE-PLAN.md`): one workspace, an app per binary. What every app shares goes in `glasslet-shell` (Rust: window, config folders, time) or `glasslet-ui` (Slint parts, imported as `"@glasslet-ui/…"`), never in an app crate.
- **QCalc is the oracle.** Port behaviour from `~/work/qcalc/src/core/calculator` and its `__tests__`. Where QCalc has a bug, fix it here, note it in ROADMAP.md and ROADMAP-en.md, and add a test.
- **Colours come from `Look`** (`glasslet-ui/ui/base.slint`, docs/LIGHT-THEME-DESIGN.md): ink and veils are `Look.fg.with-alpha(…)`, never `#ffffff`, so light and dark both work. Check new UI in both (`GLASSLET_SYSTEM_LOOK=light|dark`).
- **Design changes go to the design system first** (기현님, 2026-12-20): edit the claude.ai artifact https://claude.ai/artifact/HXqr7hEnSxgu5ihxb2btk7 (Design System type), then bring `docs/design-system/` and the code in line.
- **Glass is drawn.** Use translucent fills, gradients and radial light spots. Never depend on compositor blur.
- **Size matters.** Check `target/release/glasslet-calc` after adding a dependency or font.
- **Renderer.** FemtoVG (OpenGL) first, because the frameless window is truly see-through (alpha) and the software renderer cannot do that (softbuffer has no alpha); software stays as the fallback. Measured: +0.67 MB.
- **Keys are one character where possible.** The apps are built for people with disabilities, so avoid modifier combos.
- **System accessibility first.** The user relies on the desktop's sticky keys. Slint ignores a latched Ctrl/Alt; every app's winit event hook must call `glasslet_shell::window::OsModifiers::handle` (Calc and Memo do). Fix why a system feature does not reach the app; never add an in-app substitute.
- **Zero warnings.** No rustc, clippy, Cargo or Slint warning on any target (Linux, Windows check, each `mobile/*/rust`). Fix the cause; never `#[allow]`, `-A` or a lint-level setting to hide one. Run the sweep in DEVELOP.md "경고" (DEVELOP-en.md "Warnings") before committing.
- **Docs are Korean first.** A doc with two languages keeps Korean under the base name (`README.md`) and English beside it with `-en` (`README-en.md`). Change both together.

## Verify on a headless display
This does not touch the user's desktop and needs no screenshot consent:
**Always inside `tools/iso/iso.sh`** (a private bus that can activate nothing, no IM variables, a private runtime dir), never against the live session: a test session must never start or reach an input method (unim) on the user's desktop. After a run, stop its processes by PID and check none is left (`unim*` included).
```sh
tools/iso/iso.sh bash   # then, inside it:
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c docs/sway-headless.conf &
export WAYLAND_DISPLAY=wayland-1   # the new socket; check $XDG_RUNTIME_DIR
env -u DISPLAY target/release/glasslet-calc &
wtype -k Delete '12*3' -k Return     # put keys in ONE wtype call: each call drops its first key
grim shot.png
```
- Modifiers: `wtype -M ctrl` (state only) works where `OsModifiers` is wired (Calc, Memo); elsewhere press the key itself: `wtype -k Delete -P Control_L -k f -p Control_L` (same for `Alt_L`).
- Pointer: `tools/vp/build.sh`, then `tools/vp/vp W H m X Y d 272 s 80 u 272` (W H = output size, `swaymsg -t get_outputs`; 272 left, 273 right; `s` ms). It is a wlr virtual pointer in the headless sway only.
- Use a scratch `GLASSLET_CONFIG_DIR` so tests do not touch the user's history. It is the Suite's root: Calc reads and writes `calc/` inside it.
- A scratch run (any of `GLASSLET_CONFIG_DIR`, `GLASSLET_STATE_DIR`, `GLASSLET_DATA_DIR` set) never uses the OS keychain: secrets are files in `$GLASSLET_SECRETS_DIR`, else `<that dir>/secrets/` (`glasslet_shell::secrets`). So it holds no real Google token; still never press sign-in or sync in a test.
- Full screen (Day, Todo): `wtype -k F11`, or `glasslet-cli day fullscreen [on|off]` / `todo fullscreen`; check with `grim` that the output is filled and the corners are square.
- Memo: also a scratch `GLASSLET_MEMO_DIR` (the data folder of md files; else the real `~/.local/share/glasslet/memo/` is used). `target/debug/glasslet-memo --list` opens the list too. Headless sway centres windows and ignores X11 moves: test window places on a rootful `Xwayland :9` (no window manager) with `DISPLAY=:9`, `env -u WAYLAND_DISPLAY`.
- Stop the processes by PID, never by pattern.
- Set `GLASSLET_DEBUG_KEYS=1` to log the key text the app receives.
- A wtype call that ends takes the window's focus away, and the apps close their pop-ups on that: to see a pop-up, keep wtype alive (`wtype -k Menu -s 3000 &`, then `grim`).
- Screen reader tree: `tools/a11y/audit.sh` (AT-SPI dump and nameless nodes per app), `tools/a11y/tab-walk.sh <app>` (where Tab goes), `tools/a11y/slint-lint.py crates/*/ui`. They run in `tools/iso/iso.sh` with a private a11y bus.
