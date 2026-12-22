#!/usr/bin/env python3
"""Drive the installed Glasslet apps like a user and check what they did.

Runs inside a test session only (tools/e2e/linux/inside.sh): a headless
compositor, a private D-Bus and AT-SPI bus, scratch GLASSLET_* folders. Keys go
in through wtype, state comes back from the AT-SPI tree and the data files,
and every step leaves a screenshot for a person to look at.

    e2e.py OUT_DIR [app...]      calc memo clock day todo cli shortcuts tipsesc calcsize pointer clockui memolock looks

Writes OUT_DIR/results.tsv (id, app, PASS|FAIL|NOTE, what, detail),
OUT_DIR/shots/*.png and OUT_DIR/logs/*.log. Exit status 1 when a check failed.
"""
import glob
import json
import os
import shutil
import subprocess
import sys
import time
import warnings

warnings.filterwarnings("ignore", category=DeprecationWarning)
import gi  # noqa: E402

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

OUT = sys.argv[1]
APPS = sys.argv[2:] or ["calc", "memo", "clock", "day", "todo", "cli", "shortcuts", "tipsesc", "calcsize", "pointer", "clockui", "memolock", "looks"]
BIN = os.environ.get("GLASSLET_BIN", "/usr/bin")
for d in ("shots", "logs"):
    os.makedirs(os.path.join(OUT, d), exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0
procs = []


def result(cid, app, ok, what, detail=""):
    global failed
    state = {True: "PASS", False: "FAIL", None: "NOTE"}[ok]
    if ok is False:
        failed += 1
    detail = str(detail).replace("\t", " ").replace("\n", " ")[:300]
    RESULTS.write(f"{cid}\t{app}\t{state}\t{what}\t{detail}\n")
    print(f"{state} {cid} {what} {detail}", flush=True)


def check(cid, app, what, cond, detail=""):
    result(cid, app, bool(cond), what, detail)
    return bool(cond)


def keys(*spec, gap=150):
    """wtype in one call. Plain strings are typed; ('k', 'Return') presses a key;
    ('m', 'ctrl', 'n') holds a modifier for one key. A leading Shift press
    absorbs the key wtype drops at the start of each call."""
    args = ["wtype", "-k", "Shift_L"]
    for s in spec:
        args += ["-s", str(gap)]
        if isinstance(s, str):
            args.append(s)
        elif s[0] == "k":
            args += ["-k", s[1]]
        elif s[0] == "m":
            args += ["-M", s[1], "-k", s[2], "-m", s[1]] if len(s[2]) > 1 else ["-M", s[1], s[2], "-m", s[1]]
    subprocess.run(args, check=False)
    time.sleep(0.6)


def shot(name):
    p = os.path.join(OUT, "shots", f"{name}.png")
    subprocess.run(["grim", p], check=False)
    return p


def start(app, *args, wait=3.0):
    log = open(os.path.join(OUT, "logs", f"{app}.log"), "a")
    p = subprocess.Popen([os.path.join(BIN, f"glasslet-{app}"), *args], stdout=log, stderr=subprocess.STDOUT)
    procs.append(p)
    time.sleep(wait)
    # The first run opens the short tips; a person closes them with Esc.
    if find(app, "Short tips") or find(app, "짧은 팁"):
        shot(f"{app}-00-tips")
        keys(("k", "Escape"))
    return p


def stop(p):
    if p.poll() is None:
        p.terminate()
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()


def cli(*args, stdin=None):
    r = subprocess.run([os.path.join(BIN, "glasslet-cli"), *args], input=stdin, capture_output=True, text=True, timeout=30)
    return r.returncode, r.stdout, r.stderr


# --- AT-SPI ---------------------------------------------------------------
def app_node(name):
    desk = Atspi.get_desktop(0)
    for i in range(desk.get_child_count()):
        a = desk.get_child_at_index(i)
        if a is not None and (a.get_name() or "") == name:
            return a
    return None


def walk(node, depth=0, limit=40):
    if node is None or depth > limit:
        return
    yield node
    try:
        n = node.get_child_count()
    except Exception:
        return
    for i in range(n):
        try:
            c = node.get_child_at_index(i)
        except Exception:
            continue
        yield from walk(c, depth + 1, limit)


def nodes(app):
    out = []
    for n in walk(app_node(f"glasslet-{app}")):
        try:
            st = n.get_state_set()
            out.append({"node": n, "role": n.get_role_name() or "", "name": n.get_name() or "",
                        "desc": n.get_description() or "",
                        "showing": st.contains(Atspi.StateType.SHOWING),
                        "focused": st.contains(Atspi.StateType.FOCUSED)})
        except Exception:
            continue
    return out


def texts(app):
    """Every visible name and text value, for 'is this on screen' checks."""
    seen = []
    for n in nodes(app):
        if not n["showing"]:
            continue
        seen.append(n["name"])
        try:
            t = n["node"].get_text_iface()
            if t is not None:
                seen.append(t.get_text(0, -1))
        except Exception:
            pass
    return "\n".join(s for s in seen if s)


def find(app, name, role=None, showing=True):
    for n in nodes(app):
        if name.lower() in n["name"].lower() and (role is None or n["role"] == role) and (n["showing"] or not showing):
            return n
    return None


def press(app, name, role=None):
    n = find(app, name, role)
    if n is None:
        return False
    try:
        act = n["node"].get_action_iface()
        act.do_action(0)
        time.sleep(0.8)
        return True
    except Exception:
        return False


def focused(app):
    for n in nodes(app):
        if n["focused"] and n["showing"]:
            return f'{n["role"]}:{n["name"]}'
    return ""


def unnamed(app):
    """Focusable or actionable showing nodes with no name: screen reader dead spots."""
    bad = []
    for n in nodes(app):
        if not n["showing"] or n["name"].strip():
            continue
        try:
            act = n["node"].get_action_iface()
            acts = act.get_n_actions() if act else 0
        except Exception:
            acts = 0
        if acts and n["role"] not in ("text", "entry", "label", "filler", "panel"):
            bad.append(n["role"])
    return bad


def wait_until(fn, timeout=6.0):
    t = time.time()
    while time.time() - t < timeout:
        try:
            v = fn()
            if v:
                return v
        except Exception:
            pass
        time.sleep(0.3)
    return None


def alive(app, p):
    return check(f"{app}.alive", app, "process still running", p.poll() is None, f"exit={p.poll()}")


def log_errors(app):
    path = os.path.join(OUT, "logs", f"{app}.log")
    try:
        lines = [l for l in open(path, errors="replace") if any(w in l.lower() for w in ("panic", "error", "critical", "segfault"))]
    except FileNotFoundError:
        lines = []
    result(f"{app}.log", app, not lines or None, "log has no panic/error", " | ".join(lines[:4]))


# --- scenarios ------------------------------------------------------------
E = os.environ


def calc():
    p = start("calc")
    alive("calc", p)
    shot("calc-01-start")
    keys(("k", "Delete"), "12*3", ("k", "Return"))
    check("calc.mul", "calc", "12*3 = 36 shown", "36" in texts("calc"), texts("calc")[:200])
    shot("calc-02-36")
    keys(("k", "Delete"), "2", ("k", "Return"))
    keys(("k", "Delete"), "1/3", ("k", "Return"))
    check("calc.div", "calc", "1/3 shows 0.333", "0.333" in texts("calc"))
    keys("y")
    shot("calc-03-history")
    check("calc.hist", "calc", "history (y) lists 12*3", "12" in texts("calc"))
    keys(("k", "Escape"))
    keys(("m", "ctrl", "2"))
    shot("calc-04-unit")
    keys(("m", "ctrl", "4"))
    shot("calc-05-prog")
    keys(("m", "ctrl", "1"), "p")
    shot("calc-06-tint")
    keys(("k", "F3"))
    shot("calc-07-settings")
    check("calc.settings", "calc", "F3 opens settings", find("calc", "언어") or find("calc", "Language"))
    keys(("k", "Escape"))
    check("calc.settings.closed", "calc", "Escape closes settings", not find("calc", "언어") and not find("calc", "Language"))
    keys(("m", "ctrl", ","))
    shot("calc-08-settings-ctrl-comma")
    check("calc.settings2", "calc", "Ctrl+, opens settings", find("calc", "언어") or find("calc", "Language"))
    keys(("k", "Escape"), ("k", "F6"))
    shot("calc-09-tips")
    check("calc.f6", "calc", "F6 opens the short tips", find("calc", "Short tips") or find("calc", "짧은 팁"))
    keys(("k", "Escape"))
    result("calc.a11y", "calc", None, "nameless actionable nodes", ",".join(unnamed("calc")) or "none")
    stop(p)
    p = start("calc")
    check("calc.persist", "calc", "restart keeps history/result", "36" in texts("calc") or "0.333" in texts("calc"), texts("calc")[:200])
    stop(p)
    log_errors("calc")


def memo_files():
    return sorted(glob.glob(os.path.join(E["GLASSLET_MEMO_DIR"], "**", "*.md"), recursive=True))


def memo():
    p = start("memo", wait=4)
    alive("memo", p)
    shot("memo-01-start")
    before = len(memo_files())
    keys(("m", "ctrl", "n"))
    time.sleep(1)
    keys("[TEST] e2e memo", ("k", "Return"), "line two")
    time.sleep(2.5)
    shot("memo-02-typed")
    files = memo_files()
    body = "".join(open(f, errors="replace").read() for f in files)
    check("memo.new", "memo", "Ctrl+N then typing writes a new .md", len(files) > before and "[TEST] e2e memo" in body, f"{before}->{len(files)}")
    keys(("m", "ctrl", "e"))
    shot("memo-03-render")
    keys(("m", "ctrl", "e"))
    rc, out, err = cli("memo", "ls")
    check("memo.cli-ls", "memo", "cli memo ls sees the memo", rc == 0 and "[TEST]" in out, (out + err)[:200])
    rc, out, err = cli("memo", "new", "--title", "[TEST] from cli", stdin="body from cli\n")
    check("memo.cli-new", "memo", "cli memo new", rc == 0, err[:200])
    time.sleep(2)
    shot("memo-04-after-cli")
    # lock through the CLI with a test password, then check the file is ciphertext
    rc, out, err = cli("memo", "lock", "[TEST] from cli", "--set", "--password-stdin", stdin="e2e-test-pw\ne2e-test-pw\n")
    locked = [f for f in memo_files() if "glasslet-lock" in open(f, errors="replace").read()]
    check("memo.lock", "memo", "cli lock writes ciphertext", rc == 0 and locked and "body from cli" not in open(locked[0]).read() if locked else False, (out + err)[:200])
    rc, out, err = cli("memo", "show", "[TEST] from cli")
    check("memo.lock-show", "memo", "show of a locked memo without password exits 4", rc == 4, f"rc={rc}")
    time.sleep(1.5)
    shot("memo-05-locked")
    keys(("m", "ctrl", "w"))
    shot("memo-06-hidden")
    alive("memo", p)
    result("memo.a11y", "memo", None, "nameless actionable nodes", ",".join(unnamed("memo")) or "none")
    stop(p)
    p = start("memo", "--list", wait=4)
    shot("memo-07-list")
    t = texts("memo")
    check("memo.list", "memo", "list shows the memo title, lock hides body", "[TEST] e2e memo" in t and "body from cli" not in t, t[:200])
    stop(p)
    log_errors("memo")


def clock():
    p = start("clock", wait=4)
    alive("clock", p)
    shot("clock-01-start")
    keys("f")
    shot("clock-02-face2")
    keys("f")
    shot("clock-03-face3")
    keys("f")
    rc, out, err = cli("clock", "face")
    result("clock.face-cli", "clock", rc == 0, "cli clock face reads", (out + err).strip()[:100])
    keys(("k", "F1"))
    shot("clock-04-keys")
    keys(("k", "Escape"))
    rc, out, err = cli("clock", "--help")
    result("clock.cli-help", "clock", rc == 0, "cli clock --help", out.splitlines()[:1])
    result("clock.a11y", "clock", None, "nameless actionable nodes", ",".join(unnamed("clock")) or "none")
    alive("clock", p)
    stop(p)
    log_errors("clock")


def day():
    p = start("day", wait=4)
    alive("day", p)
    shot("day-01-start")
    for k in "DWMXA":
        keys(k.lower())
        shot(f"day-02-view-{k}")
    keys("m", "t", "c")
    time.sleep(0.5)
    keys("[TEST] e2e event", ("k", "Return"))
    time.sleep(1.5)
    shot("day-03-created")
    ics = glob.glob(os.path.join(E["GLASSLET_DATA_DIR"], "**", "*.ics"), recursive=True)
    body = "".join(open(f, errors="replace").read() for f in ics)
    check("day.create", "day", "C card + Enter writes an .ics", "[TEST] e2e event" in body, f"{len(ics)} ics")
    rc, out, err = cli("day", "ls")
    check("day.cli-ls", "day", "cli day ls sees it", "[TEST] e2e event" in out, (out + err)[:200])
    keys("z")
    time.sleep(1)
    body = "".join(open(f, errors="replace").read() for f in glob.glob(os.path.join(E["GLASSLET_DATA_DIR"], "**", "*.ics"), recursive=True))
    check("day.undo", "day", "Z undoes the new event", "[TEST] e2e event" not in body or "CANCELLED" in body)
    keys(("k", "F11"))
    shot("day-04-full")
    keys(("k", "F11"))
    keys("s")
    shot("day-05-settings")
    keys(("k", "Escape"))
    result("day.a11y", "day", None, "nameless actionable nodes", ",".join(unnamed("day")) or "none")
    alive("day", p)
    stop(p)
    log_errors("day")


def todo():
    p = start("todo", wait=4)
    alive("todo", p)
    shot("todo-01-start")
    keys("n")
    time.sleep(0.5)
    shot("todo-01b-after-n")
    result("todo.n-focus", "todo", None, "focus after N", focused("todo"))
    keys("[TEST] e2e task", ("k", "Return"))
    time.sleep(0.5)
    keys(("k", "Escape"))
    time.sleep(1.5)
    shot("todo-02-added")
    rc, out, err = cli("todo", "ls")
    check("todo.add", "todo", "N + title saves a task", "[TEST] e2e task" in out, (out + err)[:200])
    keys("s")
    keys(("k", "space"))
    time.sleep(1.5)
    shot("todo-03-done")
    rc, out, err = cli("todo", "ls")
    check("todo.done", "todo", "Space marks it done (leaves the open list)", "[TEST] e2e task" not in out, out[:200] or err[:200])
    keys("u")
    shot("todo-04-undo")
    rc, out, err = cli("todo", "add", "--parse", "[TEST] from cli tomorrow")
    time.sleep(1.5)
    shot("todo-05-cli")
    check("todo.cli-live", "todo", "task added by cli shows in the open app", "[TEST] from cli" in texts("todo"), texts("todo")[:200])
    p2 = subprocess.run([os.path.join(BIN, "glasslet-todo"), "--add", "[TEST] shared text"], capture_output=True, timeout=20)
    time.sleep(1.5)
    shot("todo-06-add")
    rc, out, err = cli("todo", "ls")
    check("todo.share-add", "todo", "glasslet-todo --add adds a task", "[TEST] shared text" in out, f"rc={p2.returncode} {out[:150]}")
    keys(("k", "F11"))
    shot("todo-07-full")
    keys(("k", "F11"))
    result("todo.a11y", "todo", None, "nameless actionable nodes", ",".join(unnamed("todo")) or "none")
    alive("todo", p)
    stop(p)
    log_errors("todo")


def win_rect(app, title=None):
    """The app window's place on the output (sway), for pointer clicks.
    `title`: the window whose title contains it (Memo has one per memo)."""
    try:
        t = json.loads(subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True).stdout)
    except Exception:
        return None
    stack = [t]
    while stack:
        n = stack.pop()
        if n.get("app_id") and app in n.get("app_id", "") and n.get("visible") and (title is None or title in (n.get("name") or "")):
            r = n["rect"]
            return r["x"], r["y"]
        stack += n.get("nodes", []) + n.get("floating_nodes", [])
    return None


def click(app, name, role=None, title=None, last=False):
    """Clicks a named node with the virtual pointer (tools/vp), not AT-SPI.
    `title` picks the window, `last` the last node of that name (the newest window)."""
    if last:
        hits = [m for m in nodes(app) if name.lower() in m["name"].lower() and m["showing"] and (role is None or m["role"] == role)]
        n = hits[-1] if hits else None
    else:
        n = find(app, name, role)
    org = win_rect(app, title)
    if n is None or org is None or not os.path.exists("/vp/vp"):
        if os.environ.get("E2E_DEBUG"):
            roles = sorted({m["role"] for m in nodes(app) if m["name"] == name})
            result(f"{app}.click", app, None, f"no click {name}", f"node={n is not None} roles={roles} win={org} vp={os.path.exists('/vp/vp')}")
        return False
    e = n["node"].get_component_iface().get_extents(Atspi.CoordType.WINDOW)
    x, y = org[0] + e.x + e.width // 2, org[1] + e.y + e.height // 2
    r = subprocess.run(["/vp/vp", "1280", "800", "m", str(x), str(y), "d", "272", "s", "80", "u", "272"], capture_output=True, text=True)
    if r.returncode:
        result(f"{app}.vp", app, None, "vp failed", r.stderr[:200])
    if os.environ.get("E2E_DEBUG"):
        result(f"{app}.click", app, None, f"click {name}", f"win={org} ext={e.x},{e.y},{e.width}x{e.height} at={x},{y}")
    time.sleep(0.8)
    return True


def pointer():
    p = start("calc")
    keys(("k", "Delete"))
    ok = all(click("calc", k, "button") for k in ("7", "8"))
    click("calc", "곱하기") or click("calc", "Multiply")
    click("calc", "9", "button")
    click("calc", "등호") or click("calc", "Equals") or click("calc", "계산", "button")
    shot("pointer-01-calc")
    check("pointer.calc", "calc", "mouse clicks 78×9= give 702", ok and "702" in texts("calc"), texts("calc")[:160])
    stop(p)


def looks():
    """Each app once in the light look and once in the dark look."""
    for look in ("light", "dark"):
        os.environ["GLASSLET_SYSTEM_LOOK"] = look
        for a in ("calc", "memo", "clock", "day", "todo"):
            p = start(a, wait=4)
            shot(f"look-{look}-{a}")
            stop(p)
    os.environ.pop("GLASSLET_SYSTEM_LOOK", None)
    result("looks", "all", None, "light and dark shots taken", "shots/look-*")


def clock_ui():
    p = start("clock", wait=4)
    keys("2")
    shot("clockui-01-alarms")
    keys("n")
    shot("clockui-02-new")
    keys("0730", ("k", "Return"))
    time.sleep(1)
    shot("clockui-03-saved")
    rc, out, err = cli("clock", "alarm", "ls")
    check("clock.alarm-ui", "clock", "alarm typed as 0730 + Enter is saved", "07:30" in out, (out + err)[:200])
    keys(("k", "Escape"), "3", "n")
    shot("clockui-04-timer")
    keys("0010", ("k", "Return"))
    time.sleep(1.5)
    shot("clockui-05-timer-run")
    rc, out, err = cli("clock", "timer", "ls")
    check("clock.timer-ui", "clock", "a 10 s timer from N, 0010, Enter runs", out.strip() and "no timers" not in out, (out + err)[:200])
    stop(p)


def memo_lock_ui():
    p = start("memo", wait=4)
    keys(("m", "ctrl", "n"))
    time.sleep(1)
    keys("[TEST] lock via menu", ("k", "Return"), "secret body")
    time.sleep(2.5)
    if E.get("E2E_DEBUG"):
        t = json.loads(subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True).stdout or "{}")
        names = []
        st = [t]
        while st:
            x = st.pop()
            if x.get("app_id"):
                names.append(f'{x["app_id"]}:{x.get("name")}')
            st += x.get("nodes", []) + x.get("floating_nodes", [])
        result("memo.windows", "memo", None, "sway windows", names)
    # The memo window's ⋮ with the pointer, then Lock in its menu.
    opened = click("memo", "메뉴", "button", title="lock via menu", last=True) or click("memo", "Menu", "button", title="lock via menu", last=True)
    time.sleep(1)
    shot("memolock-01-menu")
    ok = click("memo", "잠그기", title="lock via menu", last=True) or click("memo", "Lock", title="lock via menu", last=True)
    shot("memolock-02-dialog")
    keys("e2e-pw-1234", ("k", "Tab"), "e2e-pw-1234", ("k", "Return"))
    time.sleep(2)
    shot("memolock-03-after")
    locked = [f for f in memo_files() if "secret body" not in open(f, errors="replace").read() and "glasslet-lock" in open(f, errors="replace").read()]
    check("memo.lock-ui", "memo", "menu Lock + password twice locks the memo", opened and ok and locked, f"menu={opened} lock={ok} files={len(locked)}")
    stop(p)


def shortcuts():
    """The shared keys (docs/SHORTCUTS.md). F5 (sync now) is never pressed."""
    p = start("todo", wait=4)
    keys(("m", "ctrl", "n"))
    time.sleep(0.5)
    keys("[TEST] ctrl-n task", ("k", "Return"))
    time.sleep(0.5)
    keys(("k", "Escape"))
    time.sleep(1.5)
    rc, out, err = cli("todo", "ls")
    check("keys.todo-ctrl-n", "todo", "Ctrl+N + title saves a task", "[TEST] ctrl-n task" in out, (out + err)[:200])
    keys(("m", "ctrl", "f"))
    time.sleep(0.5)
    shot("keys-todo-ctrl-f")
    result("keys.todo-ctrl-f", "todo", None, "focus after Ctrl+F", focused("todo"))
    keys(("k", "Escape"), ("k", "F6"))
    shot("keys-todo-f6")
    check("keys.todo-f6", "todo", "F6 opens the short tips", find("todo", "Short tips") or find("todo", "짧은 팁"))
    keys(("k", "Escape"))
    alive("todo", p)
    stop(p)

    p = start("day", wait=4)
    keys("m", "t", ("m", "ctrl", "n"))
    time.sleep(0.5)
    keys("[TEST] ctrl-n event", ("k", "Return"))
    time.sleep(1.5)
    body = "".join(open(f, errors="replace").read() for f in glob.glob(os.path.join(E["GLASSLET_DATA_DIR"], "**", "*.ics"), recursive=True))
    check("keys.day-ctrl-n", "day", "Ctrl+N + title writes an .ics", "[TEST] ctrl-n event" in body)
    keys(("m", "ctrl", "f"))
    time.sleep(0.5)
    shot("keys-day-ctrl-f")
    result("keys.day-ctrl-f", "day", None, "focus after Ctrl+F", focused("day"))
    keys(("k", "Escape"), ("k", "F6"))
    shot("keys-day-f6")
    check("keys.day-f6", "day", "F6 opens the short tips", find("day", "Short tips") or find("day", "짧은 팁"))
    keys(("k", "Escape"), "?")
    shot("keys-day-help")
    keys(("k", "Escape"))
    alive("day", p)
    stop(p)

    p = start("clock", wait=4)
    keys("?")
    shot("keys-clock-help")
    # Ctrl+N before F6: the tips take the keys, and the focus wtype gives back
    # between calls goes to the window, not to the tips (Esc would miss them).
    keys(("k", "Escape"), ("m", "ctrl", "n"))
    time.sleep(0.5)
    shot("keys-clock-ctrl-n")
    keys(("k", "Escape"), ("k", "F6"))
    shot("keys-clock-f6")
    check("keys.clock-f6", "clock", "F6 opens the short tips", find("clock", "Short tips") or find("clock", "짧은 팁"))
    alive("clock", p)
    stop(p)

    p = start("memo", "--list", wait=4)
    keys("?")
    shot("keys-memo-list-help")
    keys(("k", "Escape"), ("k", "F6"))
    shot("keys-memo-list-f6")
    check("keys.memo-f6", "memo", "F6 opens the short tips", find("memo", "Short tips") or find("memo", "짧은 팁"))
    keys(("k", "Escape"), ("m", "ctrl", ","))
    time.sleep(0.5)
    shot("keys-memo-settings")
    keys(("k", "Escape"))
    alive("memo", p)
    stop(p)
    for a in ("todo", "day", "clock", "memo"):
        log_errors(a)


def tips_esc():
    """Esc closes the tips however soon they were opened.

    The keys were given to a card that its fade-in still hid; Slint drops the
    focus of a hidden item, so Esc reached nothing. Search closed right before
    (the frames are busy then) made it near certain in Day."""
    def tips(app):
        return find(app, "Short tips") or find(app, "짧은 팁")

    for app, args, search in (("calc", (), False), ("memo", ("--list",), True), ("clock", (), False), ("day", (), True), ("todo", (), True)):
        rounds = 5
        shown = closed = 0
        for _ in range(rounds):
            p = start(app, *args, wait=4)
            if search:
                keys(("m", "ctrl", "f"))
                time.sleep(0.5)
            keys(("k", "Escape"), ("k", "F6"))
            time.sleep(0.6)
            shown += bool(tips(app))
            keys(("k", "Escape"))
            time.sleep(0.6)
            closed += not tips(app)
            alive(app, p)
            stop(p)
        check(f"tips.{app}-esc", app, "Esc closes the tips opened right after another Esc", shown == closed == rounds, f"shown {shown}, closed {closed} of {rounds}")
        log_errors(app)


def calc_size():
    """Calc opens at its limit on a short screen (two thirds of 800 is under
    the minimum, so 604), not at 680 and then shrunk: the compositor could
    undo that, and the window stayed at either height."""
    sizes = []
    for _ in range(4):
        p = start("calc")
        t = json.loads(subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True).stdout or "{}")
        stack, got = [t], None
        while stack:
            n = stack.pop()
            if "calc" in (n.get("app_id") or ""):
                got = n["rect"]["height"], n["geometry"]["height"]
            stack += n.get("nodes", []) + n.get("floating_nodes", [])
        sizes.append(got)
        alive("calc", p)
        stop(p)
    check("calc.size", "calc", "the window opens at 604 on an 800 px screen", set(sizes) == {(604, 604)}, f"(window, drawn) {sizes}")
    log_errors("calc")


def cli_only():
    rc, out, err = cli("calc", "2^10")
    check("cli.calc", "cli", "cli calc 2^10 = 1024", "1024" in out, out + err)
    rc, out, err = cli("--version")
    result("cli.version", "cli", rc == 0, "cli --version", out.strip())


def smoke(app):
    """Compositors without virtual keyboard or screencopy for clients (KWin):
    start, read the AT-SPI tree, check names, stop."""
    if app == "cli":
        return cli_only()
    p = start(app, wait=5)
    alive(app, p)
    # The first app of a KWin session reaches the AT-SPI registry late.
    for _ in range(20):
        n = nodes(app)
        if len(n) > 5:
            break
        time.sleep(0.5)
    check(f"{app}.tree", app, "AT-SPI tree is there", len(n) > 5, f"{len(n)} nodes")
    result(f"{app}.a11y", app, None, "nameless actionable nodes", ",".join(unnamed(app)) or "none")
    stop(p)
    log_errors(app)


SCEN = {"pointer": pointer, "looks": looks, "clockui": clock_ui, "memolock": memo_lock_ui, "calc": calc, "memo": memo, "clock": clock, "day": day, "todo": todo, "cli": cli_only, "shortcuts": shortcuts, "tipsesc": tips_esc, "calcsize": calc_size}
for a in APPS:
    try:
        if E.get("E2E_MODE") != "smoke":
            SCEN[a]()
        elif a in ("calc", "memo", "clock", "day", "todo", "cli"):
            smoke(a)  # the other scenarios need keys or shots
    except Exception as e:  # a broken step must not hide the other apps
        result(f"{a}.crash", a, False, "scenario raised", repr(e))
    finally:
        for q in procs:
            stop(q)
        procs.clear()
sys.exit(1 if failed else 0)
