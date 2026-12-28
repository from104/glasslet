# Glasslet Clock

[한국어](README.md)

A glass clock (hands or flip-clock face) that lives in the tray, part of the [Glasslet Suite](../../README-en.md). The first screen holds the clock and four tiles (next alarm, timers, stopwatch, world clocks); a press on a tile opens its page. First version, in Suite 0.3.0.

## Features

- **The clock.** A dial with the date, the lunar date and a digital line. World clocks have a tile for each city. The face is hands or the flip clock (digital). The digital line under the hands is a small flip clock too. Change it with the *Face* setting, the face menu, `F` on the first screen or `glasslet-cli clock face`. Flip cards fold over on a change, and at once with reduced motion.
- **Android home-screen widgets.** The time, the date and the next alarm (with its name). Four kinds: digital (flip), analog, text, and the next alarm with the next timer (time left). A tap opens Clock. Glass look, light and dark, resizable.
- **Alarms without a limit.** A tile for each alarm; a press switches it on or off. Days of the week, every n days or weeks, monthly (`15`, `last`, `3rd tue`), yearly, Korean lunar dates (1900–2050, leap months too), and skipping Korean public holidays. Deleted alarms go to a trash with Undo.
- **Timers and stopwatches**, several at once, with laps. A timer tile is filled as high as the time left.
- **Ringing.** A ringing window and a system notification, with snooze. Alarms missed while the computer was off or asleep are shown when it comes back.
- **Memo reminders.** *Remind me* in a Glasslet Memo memo rings here and opens that memo.
- **Scripts.** [`glasslet-cli clock`](../glasslet-cli/README-en.md#clock) reads and changes the same alarms, timers and stopwatches.
- Six tints, light or dark, Korean and English. `F1` shows the keys.

Closing the window leaves Clock in the tray, so alarms still ring. Only one Clock runs at a time; starting it again shows the window.

## Not checked yet

Checked on a headless Linux desktop (native Wayland), a Windows 11 virtual machine (windows, tray) and Android 15 emulators (ringing over the lock screen, the widget's timer). Not yet: X11 (tray, always on top, the place it reopens at, the ringing window not taking focus), real sound and notifications on a computer, autostart, GNOME without a tray, ringing and power saving on a real phone.

On Android, with notifications refused, a locked phone sounds the alarm but its screen may stay dark. The power button shows Dismiss.

## Build

```sh
cargo run --profile fast -p glasslet-clock
cargo build --release -p glasslet-clock    # target/release/glasslet-clock
```

The logic is in `glasslet-clock-core` and the calendar (lunar dates, holidays, repeat rules) in `glasslet-cal-core`; both have no UI and are unit-tested. The design is [CLOCK-DESIGN.md](../../docs/CLOCK-DESIGN.md) (Korean); its §15 lists where this version differs.
