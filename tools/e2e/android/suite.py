#!/usr/bin/env python3
"""The whole Android check on one emulator, started and stopped here.

    suite.py AVD PORT OLD_APKS APKS OUT

The emulator runs with -read-only: every change is thrown away, the AVD stays as it was.
1. Widget: the timer widgets on the home screen (if the AVD has them) count down.
2. Upgrade: OLD_APKS on a clean slate, a memo and a task, then APKS over them.
3. check.py: open and return, Back, ring over a PIN lock screen.
4. e2e-android.py: the scenarios of each app.
"""
import os
import re
import subprocess
import sys
import time

AVD, PORT, OLD, NEW, OUT = sys.argv[1:6]
HERE = os.path.dirname(os.path.abspath(__file__))
SERIAL = f"emulator-{PORT}"
PIN = "1111"  # a test PIN of the emulators, set here when there is none
APPS = ["calc", "memo", "clock", "day", "todo"]
os.makedirs(OUT, exist_ok=True)


def run(script, apks, *a):
    return subprocess.run([sys.executable, os.path.join(HERE, script), SERIAL, apks, OUT, *a]).returncode


def boot():
    emu = os.path.expanduser("~/Android/Sdk/emulator/emulator")
    p = subprocess.Popen([emu, "-avd", AVD, "-port", PORT, "-read-only", "-no-snapshot", "-no-window", "-no-audio", "-gpu", "host"],
                         stdout=open(os.path.join(OUT, "emulator.log"), "w"), stderr=subprocess.STDOUT)
    for _ in range(90):
        if C.sh("getprop sys.boot_completed").strip() == "1":
            break
        time.sleep(2)
    time.sleep(8)
    return p


def unlock():
    C.sh("svc power stayon true; input keyevent 224")
    if not C.locked():
        return True
    C.sh(f"locksettings verify --old {PIN}; wm dismiss-keyguard; sleep 3; " + "input keyevent 8; " * 4 + "input keyevent 66; sleep 3")
    return not C.locked()


def counts_down():
    """The page of the home screen with the timer widget changes by itself, below the status bar."""
    from PIL import Image, ImageChops  # python3-pil
    C.sh("input keyevent 3; sleep 1; input keyevent 3; sleep 2")
    for page in range(3):
        shots = []
        for k in (0, 1, 2):
            C.shot(f"home-{page}-{k}")
            shots.append(Image.open(os.path.join(OUT, f"home-{page}-{k}.png")).convert("L").crop((0, C_H // 16, C_W, C_H * 15 // 16)))
            time.sleep(3)
        # Both steps must change: a clock widget beside it changes once, when the minute turns.
        boxes = [ImageChops.difference(a, b).point(lambda v: 255 * (v > 60)).getbbox() for a, b in zip(shots, shots[1:])]
        if all(b and b[2] - b[0] < C_W // 2 and b[3] - b[1] < C_H // 8 for b in boxes):
            return f"page {page + 1}, digits at {boxes[-1]}"
        C.sh(f"input swipe {C_W * 9 // 10} {C_H // 2} {C_W // 10} {C_H // 2} 200; sleep 1.5")
    return ""


def widget_step():
    if C.info("clock")[0] == "" or not re.search(r"provider=ProviderId.*clock\.NextWidget", C.sh("dumpsys appwidget")):
        C.result("widget.live", "NOTE", "this AVD has no Alarm and timer widget on its home screen")
        return
    C.adb("install", "-r", os.path.join(NEW, "clock.apk"), timeout=300)
    ok = C.clock_home() and C.tap("타이머,", "Timer,") and C.tap("5분 타이머 시작", "Start a timer of 5 min")
    started = ok and C.has("일시정지", "Pause")
    if not C.check("widget.timer", "a 5 minute timer starts", started, [n[0] for n in C.nodes()][:12]):
        C.shot("widget-timer")
        return
    seen = counts_down()
    C.check("widget.live", "the widget counts the running timer down", seen, seen)


def upgrade_step():
    for a in APPS:
        C.adb("uninstall", C.ID + a)
    bad = [a for a in APPS if "Success" not in C.adb("install", os.path.join(OLD, f"{a}.apk"), timeout=300)]
    C.check("old.install", "the previous version installs", not bad, bad)
    for a in APPS:
        C.sh(f"pm grant {C.ID}{a} android.permission.POST_NOTIFICATIONS")
    old = C.info("memo")[0]
    C.open_app("memo")
    C.sh("input keyevent 4; sleep 1")  # the first tips
    C.open_app("memo")
    C.tap("새 메모", "New memo")
    # Digits and brackets only: a Korean keyboard would compose letters.
    C.sh("input text '[9001]2026'; sleep 2; input keyevent 4; sleep 1; input keyevent 4; sleep 1; input keyevent 3; sleep 1")
    run("check.py", NEW, "update")
    C.open_app("memo")
    names = [n[0] for n in C.nodes()]
    C.check("upgrade.memo", f"a memo made in {old} is there after the update", any("[9001]2026" in n for n in names), names[:8])


sys.argv = [sys.argv[0], SERIAL, NEW, OUT]
sys.path.insert(0, HERE)
import check as C  # noqa: E402  (reads its own argv)

p = boot()
code = 0
try:
    C_W, C_H = map(int, re.search(r"(\d+)x(\d+)", C.sh("wm size")).groups())
    if not C.locked():
        C.sh(f"locksettings set-pin {PIN}")
    C.check("device.unlocked", "the emulator is unlocked", unlock() or time.sleep(10) or unlock())
    widget_step()
    upgrade_step()
    code |= run("e2e-android.py", NEW)
    unlock()
    code |= run("check.py", NEW, "apps", "back", "widget", "ring")
finally:
    subprocess.run(["adb", "-s", SERIAL, "emu", "kill"], capture_output=True)
    try:
        p.wait(20)
    except subprocess.TimeoutExpired:
        p.kill()
sys.exit(1 if code or C.failed else 0)
