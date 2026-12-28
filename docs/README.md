# Glasslet docs

Design notes, plans and reviews for the [Glasslet Suite](../README-en.md). Most are written in Korean. How to build and the code rules are in [DEVELOP-en.md](../DEVELOP-en.md) ([한국어](../DEVELOP.md)).

설계, 계획, 검토 문서 모음. 대부분 한국어로 썼다. 빌드와 코드 규칙은 [DEVELOP.md](../DEVELOP.md)에 있다.

## Suite

| Document | What | Status |
|---|---|---|
| [PHILOSOPHY.md](PHILOSOPHY.md) | What the Suite stands for and the rules every app follows. Read this first | Rule |
| [SUITE-PLAN.md](SUITE-PLAN.md) | The Suite: app names and ids, shared crates, config folders, `glasslet-cli`, the one `glasslet-suite` package, moving old users | Plan; the workspace split is done |
| [PACKAGING-PLAN.md](PACKAGING-PLAN.md) | Packages since 0.3.0: one Suite package per format on GitHub releases (no stores), auto-update in the apps, MSI, deb, rpm, Flatpak; AppImage dropped, Snap dropped after 0.4.0 | Plan, decided |
| [UX-GUIDELINES.md](UX-GUIDELINES.md) | UX rules for every Suite app and why: pop-ups, pointer, keys and sticky keys, tints and light/dark, boards | Rule |
| [UI-CHECKLIST.md](UI-CHECKLIST.md) | What every window, page and pop-up must have before it is called done | Rule |
| [UI-AUDIT-2026-11-30.md](UI-AUDIT-2026-11-30.md) | Memo, Calc and the shared crates checked against the checklist | Audit; P1 and P2 fixed, then P3 polish |
| [LIGHT-THEME-DESIGN.md](LIGHT-THEME-DESIGN.md) | The light look: auto, light or dark, colour tokens | Built; light or dark is per app |
| [slint-research.md](slint-research.md) | Slint, glass and blur: what is possible | Research notes |
| [WINDOW-SNAP.md](WINDOW-SNAP.md) | Every Suite window snaps to screen edges and to the other Suite windows, on move and resize | Built |
| [QT-BACKEND.md](QT-BACKEND.md) | Linux on Slint's Qt backend, winit on Windows; what was checked | Built |
| [WINDOWS-BUILD.md](WINDOWS-BUILD.md) | Building the Windows MSI on Linux and a Windows VM; what bit us | How-to |
| [FONT-FALLBACK.md](FONT-FALLBACK.md) | Symbols that showed as boxes on Windows, and the fallback fix | Fixed; Windows render not checked by eye |
| [ERROR-LOGS-DESIGN.md](ERROR-LOGS-DESIGN.md) | Where and how every app should keep an error log (all platforms), privacy rules, panic hook | First part built (2026-12-08) |
| [TEST-REPORT-2026-12-06.md](TEST-REPORT-2026-12-06.md) | Every app on Linux, a Windows VM and the Android emulator: what passed, what was fixed | Report |
| [PLAN-0.4.1.md](PLAN-0.4.1.md) ([English](PLAN-0.4.1-en.md)) | The 0.4.1 plan: accessibility, the five apps made alike, short tips | Done (0.4.1) |
| [REAL-DEVICE-TEST.md](REAL-DEVICE-TEST.md) ([English](REAL-DEVICE-TEST-en.md)) | The release test suite `tools/e2e/suite.sh`: ten lanes in Docker, the Android emulator and a Windows VM, run on the final packages | How-to |
| [E2E-TEST.md](E2E-TEST.md) | Hands-on tests on installed packages: deb and rpm in containers, Android emulator, Windows VM; rules and scripts in `tools/e2e/` | How-to |
| [TEST-REPORT-2026-12-13.md](TEST-REPORT-2026-12-13.md) | Hands-on run on locally built pre-0.4.1 packages: deb and rpm in Ubuntu 26.04 and Fedora 44 containers, Flatpak, the MSI in a Windows 11 VM, the Android emulator; findings and fixes | Report |

## Sync and sign-in

| Document | What | Status |
|---|---|---|
| [SUITE-SYNC-DESIGN.md](SUITE-SYNC-DESIGN.md) | What syncs where: Drive's app data folder, Google Calendar and Tasks, what stays on one PC | Design; built |
| [GOOGLE-SIGN-IN.md](GOOGLE-SIGN-IN.md) | The built-in Google OAuth client, scopes and the consent screen | Built |
| [GOOGLE-ACCOUNTS-DESIGN.md](GOOGLE-ACCOUNTS-DESIGN.md) | Several Google accounts: one carries Drive sync, each adds its calendars and Tasks lists | Built; real accounts not checked |
| [MEMO-SYNC-DESIGN.md](MEMO-SYNC-DESIGN.md) | Memo through Drive: rules, conflicts, deletes | Built; real account not checked |
| [TODO-SYNC-DESIGN.md](TODO-SYNC-DESIGN.md) | Todo through Google Tasks | Built; real account not checked |

## Calc

| Document | What | Status |
|---|---|---|
| [PORT-PLAN.md](PORT-PLAN.md) | Porting QCalc 0.13.7 to Glasslet, step by step | Done |

Calc's help and tips (`crates/glasslet-calc/docs/`) are compiled into the app.

## Memo

| Document | What | Status |
|---|---|---|
| [MEMO-DESIGN.md](MEMO-DESIGN.md) | Glasslet Memo: windows, list, boards, search, files | Design; first version built (Suite 0.3.0), some parts changed (memos are ids, live view, boards are small desktops) |
| [MEMO-BOARD.md](MEMO-BOARD.md) | The board as a small desktop: its memos are kept inside it | Built; since 0.4.0 the memos are frames in the board window ([MEMO-BOARD-FRAMES-PLAN.md](MEMO-BOARD-FRAMES-PLAN.md)) |
| [MEMO-LOCK-DESIGN.md](MEMO-LOCK-DESIGN.md) ([English](MEMO-LOCK-DESIGN-en.md)) | Memo lock: one app password, ciphertext inside the same `.md`, recovery key, board lock, auto relock, fingerprint on Android | Built (0.4.1); real phone not checked |
| [MEMO-SHARE-PLAN.md](MEMO-SHARE-PLAN.md) | Taking shares into Memo and sending memos out: Android, Linux, Windows | First step built (2026-12-10); later steps in ROADMAP |
| [MEMO-BOARD-ONE-WINDOW.md](MEMO-BOARD-ONE-WINDOW.md) | How a board and its memos can be one window in the taskbar and Alt+Tab | Research |
| [MEMO-BOARD-FRAMES-PLAN.md](MEMO-BOARD-FRAMES-PLAN.md) | Board memos as frames inside the board window, step by step | Done; Korean typing across frames not checked |
| [STICKY-NOTES-ANALYSIS.md](STICKY-NOTES-ANALYSIS.md) | How Microsoft Sticky Notes behaves, as a reference | Analysis |
| [MEMO-REVIEW.md](MEMO-REVIEW.md) | An outside review of the design and the first build | Review; findings fixed |
| [MEMO-RENDER-ANALYSIS.md](MEMO-RENDER-ANALYSIS.md) | Why rendered text cannot be selected, and whether WYSIWYG is possible in Slint | Analysis; S1, S3, S5(a) built |

## Clock

| Document | What | Status |
|---|---|---|
| [CLOCK-DESIGN.md](CLOCK-DESIGN.md) | Glasslet Clock: clock, alarms, timers in the tray | Design; first version built (Suite 0.3.0), changes in §15 |
| [CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md) | An outside review of the Clock design | Review; folded into the design |

Clock's own page: [crates/glasslet-clock/README-en.md](../crates/glasslet-clock/README-en.md).

## Day and Todo

| Document | What | Status |
|---|---|---|
| [DAY-DESIGN.md](DAY-DESIGN.md) | Glasslet Day: views, events as .ics, quick add, sync | Design; first version built |
| [TODO-DESIGN.md](TODO-DESIGN.md) | Glasslet Todo: lists, subtasks, views, quick add | Design; first version built |
| [DAY-TODO-CONTRACT.md](DAY-TODO-CONTRACT.md) | How Day and Todo link to each other without sharing a core | Rule |
| [GCAL-PARITY.md](GCAL-PARITY.md) | Day and Todo matched to Google Calendar and Google Tasks: keys, mouse, full screen | In progress |

## Phone (Android)

| Document | What | Status |
|---|---|---|
| [MOBILE-DESIGN.md](MOBILE-DESIGN.md) | Five separate Android apps built from the desktop code | Design |
| [MOBILE-BUILD.md](MOBILE-BUILD.md) | How to build them and what bit us on the way | How-to |
| [LICENSES.md](LICENSES.md) | Third-party works in the apps and their licenses; how to update THIRD-PARTY-LICENSES.txt | Reference |
| [MOBILE-CALC.md](MOBILE-CALC.md), [MOBILE-MEMO.md](MOBILE-MEMO.md), [MOBILE-CLOCK.md](MOBILE-CLOCK.md) | What each phone app has and lacks | Built (Calc, Memo, Clock) |
| [MOBILE-DAY.md](MOBILE-DAY.md), [MOBILE-TODO.md](MOBILE-TODO.md) | What Day and Todo have on a phone and how they differ from the desktop | Built; real phone not checked |
| [ADAPTIVE-DESIGN.md](ADAPTIVE-DESIGN.md) | Tablets and foldables: window sizes, folding without losing the screen, wide Clock and Memo | Design |

## New apps

| Document | What | Status |
|---|---|---|
| [CLIP-RESEARCH.md](CLIP-RESEARCH.md) | Clipboard manager research: Wayland data-control, GNOME limits, X11, Windows listener and exclusion formats, Android 10+ limits, secrets, crates | Research (2026-12-13); app dropped (2026-12-17) |
| [TRANSCRIBE-RESEARCH.md](TRANSCRIBE-RESEARCH.md) | Local transcription/dictation app research: KR/global competitors, Cohere Transcribe 2.0 Nano license/size, Korean CER and CPU RTF from UNIM, UNIM engine reuse, CLI and Memo fit | Research (2026-12-16) |
| [SCRIBE-DESIGN.md](SCRIBE-DESIGN.md) | Glasslet Scribe design (pseudo-code level): unim-asr split, inputs/decoders, resume, live pipeline, language ID, base time, 4 export formats, CLI, adversarial review log | Design (2026-12-17); next app candidate |

## Other files

- `screenshot.png`: the picture in the README.
- `sway-headless.conf`: a sway config for testing on a headless display (see [DEVELOP-en.md](../DEVELOP-en.md#check-it-on-screen-without-touching-your-desktop)).
