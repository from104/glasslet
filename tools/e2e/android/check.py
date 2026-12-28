#!/usr/bin/env python3
"""Short release check on an Android phone or tablet, safe for one in daily use.

    check.py SERIAL APK_DIR OUT [step...]     steps: update apps back ring widget

Unlike e2e-android.py this never clears data, uninstalls or types text:
- `adb install -r` only, and the app's first install time must stay the same.
- The one thing it makes is a 1-minute timer in Clock, which goes away when it is stopped.
- Memo, Day and Todo hold private notes: no screenshot and no text of them is kept.
- It never enters a PIN. Unlock the phone first; `ring` leaves it locked.
"""
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

SERIAL, APK_DIR, OUT = sys.argv[1:4]
STEPS = sys.argv[4:] or ["update", "apps", "back", "widget", "ring"]
APPS = ["calc", "memo", "clock", "day", "todo"]
ID = "io.github.from104.glasslet."
os.makedirs(OUT, exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0


def adb(*a, text=True, timeout=120):
    return subprocess.run(["adb", "-s", SERIAL, *a], capture_output=True, text=text, timeout=timeout).stdout


def sh(cmd):
    return adb("shell", cmd)


def result(cid, state, what, detail=""):
    global failed
    failed += state == "FAIL"
    detail = re.sub(r"\s+", " ", str(detail))[:200]
    RESULTS.write(f"{cid}\t{state}\t{what}\t{detail}\n")
    print(state, cid, what, detail, flush=True)


def check(cid, what, cond, detail=""):
    result(cid, "PASS" if cond else "FAIL", what, detail)
    return bool(cond)


def shot(name):
    with open(os.path.join(OUT, f"{name}.png"), "wb") as f:
        png = adb("exec-out", "screencap", "-p", text=False)
        f.write(png[max(png.find(b"\x89PNG"), 0):])


def nodes():
    """(name, x, y) of what a screen reader can reach; a moving clock may need a few tries."""
    for _ in range(4):
        sh("rm -f /sdcard/glasslet-check.xml; uiautomator dump /sdcard/glasslet-check.xml >/dev/null 2>&1")
        x = adb("exec-out", "cat", "/sdcard/glasslet-check.xml")
        sh("rm -f /sdcard/glasslet-check.xml")
        try:
            tree = ET.fromstring(x)
        except ET.ParseError:
            time.sleep(1)
            continue
        out = []
        for n in tree.iter("node"):
            name = n.get("content-desc") or n.get("text") or ""
            b = [int(v) for v in re.findall(r"\d+", n.get("bounds") or "")]
            if name and len(b) == 4:
                out.append((name, (b[0] + b[2]) // 2, (b[1] + b[3]) // 2, (b[2] - b[0]) * (b[3] - b[1])))
        return out
    return []


def tap(*starts):
    """Tap the smallest node whose name starts with one of these."""
    hits = [n for n in nodes() if n[0].startswith(starts)]
    if not hits:
        return False
    _, x, y, _ = min(hits, key=lambda n: n[3])
    sh(f"input tap {x} {y}")
    time.sleep(1.5)
    return True


def has(*starts):
    return any(n[0].startswith(starts) for n in nodes())


def info(app):
    d = sh(f"dumpsys package {ID}{app}")
    get = lambda k: (re.findall(rf"{k}=(.+)", d) or [""])[0].strip()
    return get("versionName"), get("firstInstallTime")


def front(app):
    return ID + app in sh("dumpsys window | grep mCurrentFocus")


def locked():
    return "isKeyguardShowing=true" in sh("dumpsys window")


def open_app(app):
    sh(f"am start -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n {ID}{app}/android.app.NativeActivity >/dev/null 2>&1")
    time.sleep(4)


def crashes(app):
    return [l for l in adb("logcat", "-d", "-b", "crash").splitlines() if ID + app in l and "Process:" in l or f">>> {ID}{app}" in l]


def update():
    for a in APPS:
        old = info(a)
        out = adb("install", "-r", os.path.join(APK_DIR, f"{a}.apk"), timeout=300)
        new = info(a)
        kept = not old[0] or old[1] == new[1]
        check(f"update.{a}", "installs over the old one and keeps its data", "Success" in out and kept, f"{old[0] or 'none'} -> {new[0]}")


def apps():
    for a in APPS:
        n = len(crashes(a))
        open_app(a)
        if has("허용", "Allow"):
            result(f"open.{a}.ask", "NOTE", "a permission question is on the screen; answer it on the phone")
        names = len(nodes())
        # Going away and coming back: the state an update most often breaks.
        sh("input keyevent 3; sleep 2")
        open_app(a)
        check(f"open.{a}", "opens, comes back from the home screen, no crash",
              front(a) and names > 3 and len(crashes(a)) == n, f"{names} named parts")


def clock_home():
    open_app("clock")
    for _ in range(4):
        names = [n[0] for n in nodes()]  # a sheet or the tips over two panes leave the tiles in the tree
        if any(n.startswith(("다음 알람", "Next alarm")) for n in names) and not {"취소", "Cancel", "닫기", "Close"} & set(names):
            return True
        if not front("clock"):
            open_app("clock")
        sh("input keyevent 4; sleep 1.5")
    return False


def back():
    if not check("back.home", "Clock reaches its first screen", clock_home()):
        return
    shot("clock-home")
    w, h = map(int, re.search(r"(\d+)x(\d+)", sh("wm size")).groups())
    wide = w > h
    seen = set()
    for cid, names in (("timers", ("타이머,", "Timer,")), ("alarms", ("다음 알람", "Next alarm")),
                       ("stopwatch", ("스톱워치", "Stopwatch")), ("world", ("세계 시계", "World"))):
        opened = tap(*names)
        if opened and wide:  # two panes: the tile fills the right one, the first screen stays
            title = (nodes() or [('',)])[0][0]  # the page names itself first
            new = title and title not in seen
            seen.add(title)
            shot(f"clock-{cid}")
            for _ in range(2):  # a sheet and its keyboard may cover the panes
                if has("취소", "Cancel"):
                    sh("input keyevent 4; sleep 1.5")
            check(f"back.{cid}", "the tile fills the right pane", new and front("clock") and clock_home(), title)
            continue
        opened = opened and has("뒤로", "Back", "취소", "Cancel")
        shot(f"clock-{cid}")
        for _ in range(3):  # an empty page may open its sheet, and that the keyboard
            sh("input keyevent 4; sleep 1.5")
            if has("다음 알람", "Next alarm"):
                break
        check(f"back.{cid}", "the tile opens its page and Back returns", opened and front("clock") and has("다음 알람", "Next alarm"))


def widget():
    d = sh("dumpsys appwidget")
    names = ("ClockWidget", "FlipWidget", "DialWidget", "NextWidget")
    check("widget.offered", "the phone offers all four Clock widgets", all(f"clock.{n}" in d for n in names))
    placed = [n for n in names if re.search(rf"provider=ProviderId.*clock\.{n}\b", d)]
    result("widget.placed", "NOTE", "Clock widgets on the home screen", placed or "none")


def ring(name="ring"):
    if not clock_home() or not tap("타이머,", "Timer,") or not tap("1분 타이머 시작", "Start a timer of 1 min"):
        result(f"{name}.start", "FAIL", "a 1-minute timer starts")
        return
    end = time.time() + 58
    sh("input keyevent 223; sleep 2")
    if not check(f"{name}.locked", "the phone is locked with the screen off", locked(), "set a screen lock if this fails"):
        return
    time.sleep(max(0, end - time.time()))
    for _ in range(15):
        if front("clock") and "Awake" in sh("dumpsys power | grep mWakefulness="):
            break
        time.sleep(1)
    for _ in range(10):  # the sound starts up to a second after the screen
        sound = "state:started" in sh("dumpsys audio | grep USAGE_ALARM")
        if sound:
            break
        time.sleep(0.3)
    shot(name)
    check(f"{name}.shown", "the ring screen lights up over the lock screen", front("clock") and locked())
    check(f"{name}.sound", "the alarm sound plays", sound)
    off = tap("끄기", "Stop", "Dismiss", "Turn off")
    check(f"{name}.off", "Turning it off stops the sound and stays locked",
          off and "state:started" not in sh("dumpsys audio | grep USAGE_ALARM") and locked())


def main():
    kind = sh("getprop ro.product.model; getprop ro.build.version.release; getprop ro.kernel.qemu; wm size").split("\n")
    result("device", "NOTE", "emulator, not a real device" if kind[2].strip() == "1" or "sdk" in kind[0] else "real device", " / ".join(k for k in kind if k))
    if locked():
        result("device.unlocked", "FAIL", "unlock the phone and run again")
    else:
        for s in STEPS:
            {"update": update, "apps": apps, "back": back, "widget": widget, "ring": ring}[s]()
    print("failed:", failed)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
