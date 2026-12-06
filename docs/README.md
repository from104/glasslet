# Glasslet docs

Design notes, plans and reviews for the [Glasslet Suite](../README.md). Most are written in Korean. How to build and the code rules are in [DEVELOP.md](../DEVELOP.md) ([한국어](../DEVELOP-ko.md)).

설계, 계획, 검토 문서 모음이에요. 대부분 한국어로 썼어요. 빌드와 코드 규칙은 [DEVELOP-ko.md](../DEVELOP-ko.md)에 있어요.

## Suite

| Document | What | Status |
|---|---|---|
| [PHILOSOPHY.md](PHILOSOPHY.md) | What the Suite stands for and the rules every app follows. Read this first | Rule |
| [SUITE-PLAN.md](SUITE-PLAN.md) | The Suite: app names and ids, shared crates, config folders, `glasslet-cli`, the one `glasslet-suite` package, moving old users | Plan; the workspace split is done |
| [PACKAGING-PLAN.md](PACKAGING-PLAN.md) | Packages for 0.3.0: one Suite package per format on GitHub releases (no stores), auto-update in the apps, MSI, deb, rpm, Snap, Flatpak; AppImage dropped | Plan, decided |
| [UX-GUIDELINES.md](UX-GUIDELINES.md) | UX rules for every Suite app and why: pop-ups, pointer, keys and sticky keys, tints and light/dark, boards | Rule |
| [UI-CHECKLIST.md](UI-CHECKLIST.md) | What every window, page and pop-up must have before it is called done | Rule |
| [UI-AUDIT-2026-11-30.md](UI-AUDIT-2026-11-30.md) | Memo, Calc and the shared crates checked against the checklist | Audit; P1 and P2 fixed, then P3 polish |
| [LIGHT-THEME-DESIGN.md](LIGHT-THEME-DESIGN.md) | The light look: auto, light or dark, colour tokens | Built; light or dark is per app |
| [slint-research.md](slint-research.md) | Slint, glass and blur: what is possible | Research notes |

## Calc

| Document | What | Status |
|---|---|---|
| [PORT-PLAN.md](PORT-PLAN.md) | Porting QCalc 0.13.7 to Glasslet, step by step | Done |

Calc's help and tips (`crates/glasslet-calc/docs/`) are compiled into the app.

## Memo

| Document | What | Status |
|---|---|---|
| [MEMO-DESIGN.md](MEMO-DESIGN.md) | Glasslet Memo: windows, list, boards, search, files | Design; first version built (Suite 0.3.0), some parts changed (memos are ids, live view, boards are small desktops) |
| [MEMO-BOARD.md](MEMO-BOARD.md) | The board as a small desktop: its memos are real memo windows kept inside it | Built |
| [STICKY-NOTES-ANALYSIS.md](STICKY-NOTES-ANALYSIS.md) | How Microsoft Sticky Notes behaves, as a reference | Analysis |
| [MEMO-REVIEW.md](MEMO-REVIEW.md) | An outside review of the design and the first build | Review; findings fixed |
| [MEMO-RENDER-ANALYSIS.md](MEMO-RENDER-ANALYSIS.md) | Why rendered text cannot be selected, and whether WYSIWYG is possible in Slint | Analysis; S1, S3, S5(a) built |

## Clock

| Document | What | Status |
|---|---|---|
| [CLOCK-DESIGN.md](CLOCK-DESIGN.md) | Glasslet Clock: clock, alarms, timers in the tray | Design; first version built (Suite 0.3.0), changes in §15 |
| [CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md) | An outside review of the Clock design | Review; folded into the design |

Clock's own page: [crates/glasslet-clock/README.md](../crates/glasslet-clock/README.md).

## Other files

- `screenshot.png`: the picture in the README.
- `sway-headless.conf`: a sway config for testing on a headless display (see [DEVELOP.md](../DEVELOP.md#check-it-on-screen-without-touching-your-desktop)).
