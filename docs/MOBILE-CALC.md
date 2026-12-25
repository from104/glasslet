# Glasslet Calc on Android — what the phone build has

2026-12-04. 기현님: "원래 calc의 기능 100% 구현해라. QCalc의 apk 버전도 참고해라."

**How:** the phone build *is* the desktop app. `mobile/calc` compiles
`crates/glasslet-calc/src/main.rs` and `ui/app.slint` for Android; what
differs is in `crates/glasslet-calc/src/platform.rs` (desktop and Android
sides) and behind `#[cfg(target_os = "android")]` for the window code. The
view gets `mobile: true`. Shared Android plumbing (Hangul font, Java calls)
is `mobile/shared` (glasslet-mobile-shell + `Helper.java`).

Status words: **확인** = seen working on the emulator (Android 15, x86_64),
**미확인** = not yet seen (needs the A35).

## Desktop features

| Area | Phone | Status |
|---|---|---|
| Five modes (calc, unit, currency, radix, formula), mode tabs, menu | same; menu (≡) in the header band, as QCalc's phone app | 확인 |
| Keys, shift, shift lock, long press = shift-layer key with its tooltip | same | 확인 |
| Memory keys and the memory line | same | 확인 (MS by long press, memory line shown) |
| Unit/currency/base pickers with search and favourites | same; the list opens without the keyboard over it (search is a tap away) | 확인 |
| Currency rates (two sources, 12 h) | same, over rustls; `INTERNET` permission | 확인 (rates of 12-04 fetched) |
| Formula mode, its history ↑↓ | typing with the phone keyboard | 확인 (2*(3+4)=14) |
| Field menu: copy shown / copy number / paste (main and sub) | Android clipboard through Java | 확인 |
| History page: search, export, import, clear, font size | export goes to the **share sheet** (QCalc's phone app) instead of Downloads | 확인 (share sheet with the CSV) |
| Record menu (copy line/number/time/expression, use in main/sub, memo, delete + undo) | long press, or the ⋮ button, which stays visible (no hover on phones) | 확인 (menu, copy, delete + undo) |
| Picking several records (Ctrl/Shift-click, Ctrl+A) and acting on them | a tap adds or drops a record; long press on a picked one: copy or delete them all. **Fixed a desktop bug on the way:** a click on a record never reached the app, so picking by mouse did nothing | 확인 (two picked, deleted, undo toast) |
| Settings page, every row; reset/export/import | same, plus **Haptics mode** (QCalc `hapticsMode`, saved in settings JSON) | 확인 (page; a toggle kept over a restart). Reset/import 미확인 |
| Light or dark (auto/light/dark) | "Follow the system": the phone's dark theme, live | 확인 |
| Tints | menu item "Change tint" (the glass bar is a desktop part) | 확인 |
| Tips (at start), Help, About, links | same; links open the browser | 확인 (tips, help, about); links 미확인 |
| Toasts, confirm dialogs, screen-reader announcements | same | 확인 (toasts) |
| Language: system or chosen | system = the phone's language | 확인 (ko) |
| Saving: settings, history, memory, the number | same files under the app's private folder (`files/calc/`); saved every 2 s when changed and when the app leaves; 0.1.0's history is moved in | 확인 |

## Phone-only (QCalc's phone app)

| Feature | Status |
|---|---|
| Android Back closes, in order: pop-ups and menu, tips, confirm, a list, a field being typed in, the page; with nothing open the app goes | 확인 |
| Edge to edge: glass under the status bar, content clear of the bars and the keyboard | 확인 |
| Narrow phones: the header keeps menu, five tabs, history and settings (QCalc's bar, 기현님); the tabs share the width left, 32 to 48 dp | 확인 (320, 360, 384 dp) |
| Leaving with Back and coming back (the same process runs `android_main` again), Home and back | 확인 (clipboard and theme still work) |
| Haptics on copy and paste (setting) | 미확인 (an emulator has no motor) |
| Portrait on phones, free on tablets (600 dp+) | 미확인 |
| TalkBack: keys, tabs, fields named (accessibility series, pinned fork) | uiautomator 확인; TalkBack itself 미확인 |

## Not on a phone (window things)

Always on top (pin), minimize, close button, moving and resizing the window,
the window's saved size and place, glass opacity (the phone window is
opaque), hover tooltips and key letters. Keyboard shortcuts work when a
keyboard is attached (미확인).

## Half-open screens

Standing half open, the result and history sit above the bend and the keys
below it. See ADAPTIVE-DESIGN.md.

## Not done yet

- QCalc's swipe actions on history cards. The same actions are in the
  record menu (long press or ⋮).
- Release signing (D14 key) and a release build; this build is debug-signed.
