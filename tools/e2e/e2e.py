#!/usr/bin/env python3
"""Drive the installed Glasslet apps like a user and check what they did.

Runs inside a test session only (tools/e2e/linux/inside.sh): a headless
compositor, a private D-Bus and AT-SPI bus, scratch GLASSLET_* folders. Keys go
in through wtype, state comes back from the AT-SPI tree and the data files,
and every step leaves a screenshot for a person to look at.

    e2e.py OUT_DIR [app...]      calc memo clock day todo cli tipsesc[:app] calcsize looks

Writes OUT_DIR/results.tsv (id, app, PASS|FAIL|NOTE, what, detail),
OUT_DIR/shots/*.png and OUT_DIR/logs/*.log. Exit status 1 when a check failed.
"""
import glob
import json
import os
import subprocess
import sys
import time
import warnings

warnings.filterwarnings("ignore", category=DeprecationWarning)
import gi  # noqa: E402

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

OUT = sys.argv[1]
APPS = sys.argv[2:] or "calc memo clock day todo cli tipsesc calcsize looks".split()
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
    if tips(app):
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
                        "showing": st.contains(Atspi.StateType.SHOWING)})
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


def tips(app):
    return find(app, "Short tips") or find(app, "짧은 팁")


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


def finish(app, p):
    result(f"{app}.a11y", app, None, "nameless actionable nodes", ",".join(unnamed(app)) or "none")
    alive(app, p)
    stop(p)
    log_errors(app)


def read(root, pattern):
    """The text of each file under a scratch folder."""
    return [open(f, errors="replace").read() for f in glob.glob(os.path.join(E[root], "**", pattern), recursive=True)]


def windows(app):
    """The app's visible windows in sway's tree."""
    t = json.loads(subprocess.run(["swaymsg", "-t", "get_tree"], capture_output=True, text=True).stdout or "{}")
    stack, out = [t], []
    while stack:
        n = stack.pop()
        if app in (n.get("app_id") or "") and n.get("visible"):
            out.append(n)
        stack += n.get("nodes", []) + n.get("floating_nodes", [])
    return out


def click(app, *names, role=None, title=""):
    """Clicks a named node (the first of `names` there is) with the virtual
    pointer (tools/vp), not AT-SPI. `title` picks the window: Memo has one per
    memo, and the last node of that name is the newest window's."""
    win = [w for w in windows(app) if title in (w.get("name") or "")]
    hits = [n for name in names for n in nodes(app)
            if name.lower() in n["name"].lower() and n["showing"] and role in (None, n["role"])]
    if not win or not hits or not os.path.exists("/vp/vp"):
        return False
    e = hits[-1 if title else 0]["node"].get_component_iface().get_extents(Atspi.CoordType.WINDOW)
    x, y = win[0]["rect"]["x"] + e.x + e.width // 2, win[0]["rect"]["y"] + e.y + e.height // 2
    r = subprocess.run(["/vp/vp", "1280", "800", "m", str(x), str(y), "d", "272", "s", "80", "u", "272"], capture_output=True, text=True)
    if r.returncode:
        result(f"{app}.vp", app, None, "vp failed", r.stderr[:200])
    time.sleep(0.8)
    return True


def calc():
    p = start("calc")
    shot("calc-01-start")
    keys(("k", "Delete"), "12*3", ("k", "Return"))
    check("calc.mul", "calc", "12*3 = 36 shown", "36" in texts("calc"), texts("calc")[:200])
    keys(("k", "Delete"), "1/3", ("k", "Return"))
    check("calc.div", "calc", "1/3 shows 0.333", "0.333" in texts("calc"))
    keys("y")
    shot("calc-02-history")
    check("calc.hist", "calc", "history (y) lists 12*3", "12" in texts("calc"))
    keys(("k", "Escape"), ("m", "ctrl", "2"))
    shot("calc-03-unit")
    keys(("m", "ctrl", "4"))
    shot("calc-04-prog")
    keys(("m", "ctrl", "1"))
    for name, key in (("f3", ("k", "F3")), ("ctrl-comma", ("m", "ctrl", ","))):
        keys(key)
        shot(f"calc-05-settings-{name}")
        check(f"calc.settings.{name}", "calc", f"{name} opens settings", find("calc", "언어") or find("calc", "Language"))
        keys(("k", "Escape"))
        check(f"calc.settings.{name}.closed", "calc", "Escape closes settings", not find("calc", "언어") and not find("calc", "Language"))
    stop(p)
    p = start("calc")
    check("calc.persist", "calc", "restart keeps history/result", "36" in texts("calc") or "0.333" in texts("calc"), texts("calc")[:200])
    keys(("k", "Delete"))
    ok = click("calc", "7", role="button") and click("calc", "8", role="button")
    click("calc", "곱하기", "Multiply")
    click("calc", "9", role="button")
    click("calc", "등호", "Equals")
    shot("calc-06-pointer")
    check("calc.pointer", "calc", "mouse clicks 78×9= give 702", ok and "702" in texts("calc"), texts("calc")[:160])
    finish("calc", p)


def calc_size():
    """Calc opens at its limit on a short screen (two thirds of 800 is under
    the minimum, so 604), not at 680 and then shrunk: the compositor could
    undo that, and the window stayed at either height."""
    sizes = []
    for _ in range(4):
        p = start("calc")
        sizes += [(w["rect"]["height"], w["geometry"]["height"]) for w in windows("calc")]
        stop(p)
    check("calc.size", "calc", "the window opens at 604 on an 800 px screen", sizes == [(604, 604)] * 4, f"(window, drawn) {sizes}")


def memo():
    p = start("memo", wait=4)
    keys(("m", "ctrl", "n"))
    time.sleep(1)
    keys("[TEST] e2e memo", ("k", "Return"), "line two")
    time.sleep(2.5)
    shot("memo-01-typed")
    check("memo.new", "memo", "Ctrl+N then typing writes a new .md", any("[TEST] e2e memo" in b for b in read("GLASSLET_MEMO_DIR", "*.md")))
    keys(("m", "ctrl", "e"))
    shot("memo-02-render")
    keys(("m", "ctrl", "e"))
    rc, out, err = cli("memo", "ls")
    check("memo.cli-ls", "memo", "cli memo ls sees the memo", rc == 0 and "[TEST]" in out, (out + err)[:200])

    # Lock with the pointer: the memo window's ⋮, then Lock in its menu.
    # Before the CLI: once a password exists the dialog asks which one.
    stop(p)
    p = start("memo", wait=4)
    keys(("m", "ctrl", "n"))
    time.sleep(1)
    keys("[TEST] lock via menu", ("k", "Return"), "secret body")
    time.sleep(2.5)
    opened = click("memo", "메뉴", "Menu", role="button", title="lock via menu")
    time.sleep(1)
    shot("memo-03-menu")
    ok = click("memo", "잠그기", "Lock", title="lock via menu")
    shot("memo-04-dialog")
    keys("e2e-pw-1234", ("k", "Tab"), "e2e-pw-1234", ("k", "Return"))
    time.sleep(2)
    shot("memo-05-locked")
    check("memo.lock-ui", "memo", "menu Lock + password twice locks the memo", opened and ok and locked_without("secret body"), f"menu={opened} lock={ok}")

    # Lock through the CLI: the file must be ciphertext.
    cli("memo", "new", "--title", "[TEST] from cli", stdin="body from cli\n")
    rc, out, err = cli("memo", "lock", "[TEST] from cli", "--new-key", "--password-stdin", stdin="e2e-test-pw\ne2e-test-pw\n")
    check("memo.lock", "memo", "cli lock writes ciphertext", rc == 0 and locked_without("body from cli"), (out + err)[:200])
    rc, out, err = cli("memo", "show", "[TEST] from cli")
    check("memo.lock-show", "memo", "show of a locked memo without password exits 4", rc == 4, f"rc={rc}")
    stop(p)

    p = start("memo", "--list", wait=4)
    shot("memo-06-list")
    t = texts("memo")
    check("memo.list", "memo", "list shows the memo title, lock hides body", "[TEST] e2e memo" in t and "body from cli" not in t and "secret body" not in t, t[:200])
    finish("memo", p)


def locked_without(secret):
    """How many locked files there are, 0 when any memo file holds `secret`."""
    all_ = read("GLASSLET_MEMO_DIR", "*.md")
    return 0 if any(secret in b for b in all_) else sum("glasslet-lock" in b for b in all_)


def clock():
    p = start("clock", wait=4)
    for i in (1, 2, 3):
        shot(f"clock-01-face{i}")
        keys("f")
    keys(("k", "F1"))
    shot("clock-02-keys")
    keys(("k", "Escape"), "2", "n")
    shot("clock-03-new-alarm")
    keys("0730", ("k", "Return"))
    time.sleep(1)
    rc, out, err = cli("clock", "alarm", "ls")
    check("clock.alarm-ui", "clock", "alarm typed as 0730 + Enter is saved", "07:30" in out, (out + err)[:200])
    keys(("k", "Escape"), "3", ("m", "ctrl", "n"))
    keys("0010", ("k", "Return"))
    time.sleep(1.5)
    shot("clock-04-timer-run")
    rc, out, err = cli("clock", "timer", "ls")
    check("clock.timer-ui", "clock", "a 10 s timer from Ctrl+N, 0010, Enter runs", out.strip() and "no timers" not in out, (out + err)[:200])
    finish("clock", p)


def day():
    p = start("day", wait=4)
    for k in "dwmxa":
        keys(k)
        shot(f"day-01-view-{k}")
    keys("m", "t", ("m", "ctrl", "n"))
    time.sleep(0.5)
    keys("[TEST] e2e event", ("k", "Return"))
    time.sleep(1.5)
    shot("day-02-created")
    check("day.create", "day", "Ctrl+N card + Enter writes an .ics", any("[TEST] e2e event" in b for b in read("GLASSLET_DATA_DIR", "*.ics")))
    rc, out, err = cli("day", "ls")
    check("day.cli-ls", "day", "cli day ls sees it", "[TEST] e2e event" in out, (out + err)[:200])
    keys("z")
    time.sleep(1)
    check("day.undo", "day", "Z undoes the new event", not any("[TEST] e2e event" in b and "CANCELLED" not in b for b in read("GLASSLET_DATA_DIR", "*.ics")))
    keys(("k", "F11"))
    shot("day-03-full")
    keys(("k", "F11"), "s")
    shot("day-04-settings")
    keys(("k", "Escape"))
    finish("day", p)


def todo():
    p = start("todo", wait=4)
    # N and Ctrl+N: the shared keys (docs/SHORTCUTS.md). F5 (sync now) is never pressed.
    for name, key in (("n", "n"), ("ctrl-n", ("m", "ctrl", "n"))):
        keys(key)
        time.sleep(0.5)
        keys(f"[TEST] task {name}", ("k", "Return"))
        time.sleep(0.5)
        keys(("k", "Escape"))
        time.sleep(1.5)
        rc, out, err = cli("todo", "ls")
        check(f"todo.add.{name}", "todo", f"{name} + title saves a task", f"[TEST] task {name}" in out, (out + err)[:200])
    shot("todo-01-added")
    before = out.count("[TEST] task")
    keys("s")
    keys(("k", "space"))
    time.sleep(1.5)
    shot("todo-02-done")
    rc, out, err = cli("todo", "ls")
    check("todo.done", "todo", "Space marks one done (it leaves the open list)", rc == 0 and out.count("[TEST] task") == before - 1, out[:200] or err[:200])
    cli("todo", "add", "--parse", "[TEST] from cli tomorrow")
    time.sleep(1.5)
    check("todo.cli-live", "todo", "task added by cli shows in the open app", "[TEST] from cli" in texts("todo"), texts("todo")[:200])
    subprocess.run([os.path.join(BIN, "glasslet-todo"), "--add", "[TEST] shared text"], capture_output=True, timeout=20)
    time.sleep(1.5)
    rc, out, err = cli("todo", "ls")
    check("todo.share-add", "todo", "glasslet-todo --add adds a task", "[TEST] shared text" in out, out[:200])
    keys(("k", "F11"))
    shot("todo-03-full")
    keys(("k", "F11"))
    finish("todo", p)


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


def until(cond, seconds=5):
    end = time.time() + seconds
    while not cond():
        if time.time() > end:
            return False
        time.sleep(0.2)
    return True


def tips_esc(only=None):
    """Esc closes the tips however soon they were opened.

    The keys were given to a card that its fade-in still hid; Slint drops the
    focus of a hidden item, so Esc reached nothing. Search closed right before
    (the frames are busy then) made it near certain in Day."""

    for app, args, search in (("calc", (), False), ("memo", ("--list",), True), ("clock", (), False), ("day", (), True), ("todo", (), True)):
        if only and app != only:
            continue
        rounds = 10 if only else 3
        shown = closed = 0
        for _ in range(rounds):
            p = start(app, *args, wait=4)
            if search:
                keys(("m", "ctrl", "f"))
                time.sleep(0.5)
            keys(("k", "Escape"), ("k", "F6"))
            # A busy disk can hold a frame for seconds: wait for the state, not a time.
            seen = until(lambda: tips(app))
            shown += seen
            if not seen:
                shot(f"{app}-tips-missing-{shown}")
            keys(("k", "Escape"))
            closed += until(lambda: not tips(app))
            alive(app, p)
            stop(p)
        check(f"tips.{app}-esc", app, "Esc closes the tips opened right after another Esc", shown == closed == rounds, f"shown {shown}, closed {closed} of {rounds}")
        log_errors(app)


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
    finish(app, p)


if not os.path.exists("/vp/vp"):
    result("vp", "all", None, "no virtual pointer: run tools/vp/build.sh, else the mouse checks fail")
SCEN = {"calc": calc, "memo": memo, "clock": clock, "day": day, "todo": todo, "cli": cli_only, "tipsesc": tips_esc, "calcsize": calc_size, "looks": looks}
for a in APPS:
    try:
        if E.get("E2E_MODE") != "smoke":
            name, _, only = a.partition(":")
            SCEN[name](only) if only else SCEN[name]()
        elif a in ("calc", "memo", "clock", "day", "todo", "cli"):
            smoke(a)  # the other scenarios need keys or shots
    except Exception as e:  # a broken step must not hide the other apps
        result(f"{a}.crash", a, False, "scenario raised", repr(e))
    finally:
        for q in procs:
            stop(q)
        procs.clear()
sys.exit(1 if failed else 0)
