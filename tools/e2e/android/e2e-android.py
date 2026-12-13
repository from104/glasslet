#!/usr/bin/env python3
"""Drive the installed Glasslet APKs on an emulator like a user.

    e2e-android.py SERIAL APK_DIR OUT [app...]     apps: calc memo clock day todo

Installs each APK (adb install -r), starts it, taps nodes found in the
accessibility tree (uiautomator dump: text or content-desc), types with
`input text`, and checks the tree. OUT gets results.tsv and shots/*.png.
Only [TEST] data is typed. Sign-in and sync are never pressed.
"""
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

SERIAL, APK_DIR, OUT = sys.argv[1:4]
APPS = sys.argv[4:] or ["calc", "memo", "clock", "day", "todo"]
PKG = {a: f"io.github.from104.glasslet.{a}" for a in ["calc", "memo", "clock", "day", "todo"]}
os.makedirs(os.path.join(OUT, "shots"), exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0


def adb(*a, text=True, timeout=60):
    r = subprocess.run(["adb", "-s", SERIAL, *a], capture_output=True, text=text, timeout=timeout)
    return r.stdout


def sh(cmd):
    return adb("shell", cmd)


def result(cid, app, ok, what, detail=""):
    global failed
    state = {True: "PASS", False: "FAIL", None: "NOTE"}[ok]
    failed += ok is False
    RESULTS.write("\t".join([cid, app, state, what, re.sub(r"\s+", " ", str(detail))[:300]]) + "\n")
    print(state, cid, what, str(detail)[:200], flush=True)


def check(cid, app, what, cond, detail=""):
    result(cid, app, bool(cond), what, detail)
    return bool(cond)


def shot(name):
    png = adb("exec-out", "screencap", "-p", text=False)
    with open(os.path.join(OUT, "shots", f"{name}.png"), "wb") as f:
        f.write(png)


def tree():
    sh("uiautomator dump /sdcard/e2e.xml >/dev/null 2>&1")
    x = adb("exec-out", "cat", "/sdcard/e2e.xml")
    try:
        return ET.fromstring(x)
    except ET.ParseError:
        return ET.fromstring("<hierarchy/>")


def labels():
    return [(n.get("text") or "") + "|" + (n.get("content-desc") or "") for n in tree().iter("node")]


def visible(s):
    return any(s.lower() in l.lower() for l in labels())


def area(n):
    v = [int(x) for x in re.findall(r"\d+", n.get("bounds") or "")]
    return (v[2] - v[0]) * (v[3] - v[1]) if len(v) == 4 else 0


def node(s, nth=0):
    """The nth node whose text or content-desc is exactly s, else the first that contains it."""
    # Skip window-sized nodes: the Slint window is named after the page title, and a tap
    # on its centre lands on whatever sits there.
    all_ = [n for n in tree().iter("node") if area(n) < 0.4 * W * H]
    exact = [n for n in all_ if s in (n.get("text"), n.get("content-desc"))]
    if len(exact) > nth:
        return exact[nth]
    for n in all_:
        t = (n.get("text") or "") + "|" + (n.get("content-desc") or "")
        if s.lower() in t.lower():
            return n
    return None


def center(n):
    x1, y1, x2, y2 = map(int, re.findall(r"\d+", n.get("bounds")))
    return (x1 + x2) // 2, (y1 + y2) // 2


def tap(s, nth=0):
    n = node(s, nth)
    if n is None:
        return False
    x, y = center(n)
    sh(f"input tap {x} {y}")
    time.sleep(1.0)
    return True


def tap_xy(x, y):
    sh(f"input tap {x} {y}")
    time.sleep(0.8)


def text(t):
    sh("input text " + "'" + t.replace(" ", "%s").replace("'", "") + "'")
    time.sleep(0.6)


def key(k):
    sh(f"input keyevent {k}")
    time.sleep(0.8)


def launch(app):
    sh(f"am force-stop {PKG[app]}")
    sh(f"monkey -p {PKG[app]} -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1")
    # Slint fills the accessibility tree a moment after the first frame.
    for _ in range(10):
        time.sleep(1.5)
        if sum(1 for l in labels() if l != "|") > 2:
            break
    if visible("허용하시겠습니까") or visible("Allow Glasslet"):
        shot(f"{app}-00-permission")
        tap("허용") or tap("Allow")


def pid(app):
    return sh(f"pidof {PKG[app]}").strip()


def crashes(app):
    log = adb("logcat", "-d", "-b", "crash")
    return [l for l in log.splitlines() if PKG[app] in l][:3]


def install(app):
    apk = os.path.join(APK_DIR, f"{app}.apk")
    out = subprocess.run(["adb", "-s", SERIAL, "install", "-r", apk], capture_output=True, text=True).stdout
    return check(f"{app}.install", app, "adb install -r", "Success" in out, out.strip()[-120:])


def dismiss_tips():
    for w in ("닫기", "Close"):
        if tap(w):
            return


def size():
    m = re.search(r"(\d+)x(\d+)", sh("wm size"))
    return int(m.group(1)), int(m.group(2))


W, H = size()


def calc():
    launch("calc")
    check("a.calc.run", "calc", "starts", pid("calc"))
    dismiss_tips()
    shot("calc-01")
    tap("계산")  # the mode tab (the = key has the same name, F10)
    tap("지우기")
    for k in ["1", "2", "곱하기", "3"]:
        tap(k)
    tap("등호") or tap("계산", 1)  # = is 등호 since abc2a9b; older builds name it like the tab
    shot("calc-02")
    check("a.calc.mul", "calc", "12×3= shows 36", visible("36"))
    key(4)  # back
    key(4)
    launch("calc")
    check("a.calc.persist", "calc", "result kept after restart", visible("36"))
    result("a.calc.crash", "calc", not crashes("calc"), "no crash in logcat", crashes("calc"))


def memo():
    launch("memo")
    check("a.memo.run", "memo", "starts", pid("memo"))
    dismiss_tips()
    shot("memo-01")
    ok = tap("새 메모") or tap("New memo") or tap("+")
    check("a.memo.new-btn", "memo", "new memo button found by name", ok)
    time.sleep(1)
    text("[9001] 2026")
    shot("memo-02")
    key(4)
    time.sleep(1)
    shot("memo-03")
    check("a.memo.list", "memo", "list shows the new memo", visible("[9001] 2026"))
    result("a.memo.crash", "memo", not crashes("memo"), "no crash in logcat", crashes("memo"))


def clock():
    launch("clock")
    check("a.clock.run", "clock", "starts", pid("clock"))
    dismiss_tips()
    shot("clock-01")
    for t in ("알람", "Alarm", "타이머", "Timer", "스톱워치", "Stopwatch", "세계", "World"):
        if tap(t):
            shot(f"clock-tab-{t}")
    result("a.clock.labels", "clock", None, "tree labels", [l for l in labels() if l != "|"][:15])
    result("a.clock.crash", "clock", not crashes("clock"), "no crash in logcat", crashes("clock"))


def day():
    launch("day")
    check("a.day.run", "day", "starts", pid("day"))
    dismiss_tips()
    shot("day-01")
    result("a.day.labels", "day", None, "tree labels", [l for l in labels() if l != "|"][:15])
    result("a.day.crash", "day", not crashes("day"), "no crash in logcat", crashes("day"))


def todo():
    launch("todo")
    check("a.todo.run", "todo", "starts", pid("todo"))
    dismiss_tips()
    if tap("목록과 필터") or tap("Lists and filters"):
        shot("todo-00-panel")
        tap("모든 할 일") or tap("All tasks")
        if visible("새 목록 만들기") or visible("New list"):
            key(4)  # the panel stays open after a pick (F12)
    shot("todo-01")
    ok = tap("새 할일") or tap("새 할 일") or tap("New task")
    check("a.todo.new-btn", "todo", "new task button found by name", ok)
    time.sleep(1)
    shot("todo-02-sheet")
    text("[9002] 2026")
    tap("저장") or tap("Save")
    time.sleep(1.5)
    shot("todo-03")
    check("a.todo.add", "todo", "task shows in the All tasks list", visible("[9002] 2026"))
    key(4)
    result("a.todo.crash", "todo", not crashes("todo"), "no crash in logcat", crashes("todo"))


# The phone's IME (Gboard set to Korean) composes Hangul from the letters of
# `input text`, so typed test text is digits and brackets only.


SCEN = {"calc": calc, "memo": memo, "clock": clock, "day": day, "todo": todo}
adb("logcat", "-c", "-b", "crash")
for a in APPS:
    try:
        if install(a):
            SCEN[a]()
    except Exception as e:
        result(f"a.{a}.crash", a, False, "scenario raised", repr(e))
sys.exit(1 if failed else 0)
