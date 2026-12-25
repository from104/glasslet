# Glasslet Clock on Android — what the phone build has

2026-12-04. 기현님: "이 기준으로 clock 모바일 앱 구현" (MOBILE-BUILD.md).

**How:** the desktop app itself. `mobile/clock/rust` makes
`crates/glasslet-clock/src/main.rs` the library root; the differences are in
`crates/glasslet-clock/src/platform.rs`, `update_off.rs` (no update checks)
and the views' `mobile` property. Alarms that ring while the app is closed
are `mobile/shared/android/java/.../Alarms.java`, `AlarmReceiver`,
`BootReceiver`.

Status words: **확인** = seen on the emulator (Android 15, x86_64),
**미확인** = not yet seen (needs the A35).

| Area | Phone | Status |
|---|---|---|
| Clock face, world clocks, alarms, timers, stopwatches, trash, help, settings | same screens, one window, edge to edge | 확인 (face, tabs, new alarm, timers, menu, settings) |
| Ringing | the ring fills the screen: large face, title, big Snooze / Dismiss; Dismiss gives the clock back; Back = Snooze | 확인 |
| Sound | the app's WAV through MediaPlayer at **alarm volume**, growing louder | 확인 (alarm-usage playback from the app) |
| App closed or killed | next alarms (a week of each), timers and snoozes go to AlarmManager; at the time an alarm notice sounds and opens the app, which takes the ring over | 확인 (timer and every-day alarm, app killed; a week of entries handed over) |
| Screen off, app in the background | the screen wakes, the ring screen comes up, one sound | 확인 (no lock screen set on the emulator) |
| Over a **lock screen** (PIN) | the screen turns on and the ring shows over it from the first frame (`ClockActivity`); Dismiss there gives the lock screen back | 확인 |
| Dismiss on the notice | silent without unlocking; the app drops the ring too (`Alarms.dismiss`, `takeDismissed`) | 확인 |
| Notices or full-screen notices refused | a row under the tabs says why a locked phone would stay dark; a tap opens the system's page | 확인 |
| Home-screen widgets | digital (flip clock), analog (dial), text; date and next alarm on each | 확인 |
| After a reboot | BootReceiver sets the alarms again | 미확인 |
| Notification permission (Android 13+) | asked at first start; **if denied, alarms ring only while the app runs** | 확인 (prompt shown, app kept running) |
| Late alarms | rings late within "Ring late alarms up to"; past that the notice goes when the app opens | 확인 (late 0) |
| Light or dark | "Follow the system" | 확인 (word) |
| Colour | the tint row only (opacity is a desktop thing) | 확인 |

## Not on a phone

Always on top, minimize, close, moving and sizing, opacity, Quit, start at
login, update checks, opening the data folder, desktop notifications for
other apps' reminders (Memo/Todo/Day on the phone are not wired to Clock
yet).

## Wide and half-open screens

Two panes from 600 dp; standing half open, the clock above the bend and the
tabs below it. See ADAPTIVE-DESIGN.md.

## Known limits

- An alarm notice nobody opens stops after ten minutes, as the app's ring
  does. A repeating alarm keeps its next eight days scheduled.
- Not checked on the A35: sound level, Samsung's battery limits on exact
  alarms, lock screen (Samsung).
