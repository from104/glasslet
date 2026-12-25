# Glasslet Memo on Android — what the phone build has

2026-12-04. 기현님: Calc's way for Memo; release key from the first build,
memos on the phone only at first. 2026-12-17 (0.4.3), 기현님: memo Drive sync on
the phone too, the desktop engine as is.

**How:** `mobile/memo` builds `crates/glasslet-memo/src/main.rs` as its
library root (`android_main` there, behind `cfg(target_os = "android")`),
with its windows from `ui/`. `platform.rs` maps the window calls to
`glasslet_mobile_shell::desktop` (one full-screen window: nothing to move,
place or keep on top). Slint is `vendor/slint-android` (the upstream a11y
series + Glasslet patches): a window's `show()` makes it the screen again,
and the switch rebuilds the accessibility tree and drops the old focus.

Signed with the Suite release key (cert SHA-256 9b410d72…d7b70a, the same as
QCalc's); `mobile/memo/build.sh` reads `MY_JKS_*` from `~/work/qcalc/.env`.

| Area | Phone | Status (emulator) |
|---|---|---|
| List, search, new memo, menu, trash, settings, help | same; a tap opens a memo, a long press opens its menu | 확인 (list, menu, settings, trash page) |
| Memo: live/source/rendered, typing, md, tint | full screen, or beside the list from 600 dp (ADAPTIVE-DESIGN.md); Back saves and returns to the list | 확인 (Korean composition, kept after force-stop) |
| Boards | the list groups memos by board and opens them directly; the board window (memos laid out on a desktop) is desktop only | 확인 |
| Back | pop-ups first, then the memo → list, then the app goes | 확인 |
| Light or dark | follows the phone, live | 확인 |
| Not on a phone | tray, start at login, data folder choice, always on top, window places, show/hide all, reminders (Glasslet Clock rings them; not on phones yet) | — |
| Drive sync | the desktop's: same Drive folder, conflict copies and safety stops, so phone and PC share memos. Settings: Google account, "Sync memos", its status in a few words. Syncs when the app starts or comes back from the background, 5 s after an edit, every 3 min, and on "Sync now". Android cuts the network of an app in the background: a network failure there is retried 30 s later, and a gap in the 1 s tick (timers stop in the background) syncs at once on return | 미확인 (needs a real account) |
| A35 | layout, Samsung keyboard, TalkBack | 미확인 |
