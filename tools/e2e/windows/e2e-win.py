#!/usr/bin/env python3
"""Install the Glasslet MSI in the win11 VM and drive the apps like a user.

    e2e-win.py MSI OUT [app...]          apps: calc memo clock day todo

Runs on gofu; talks to the VM through the QEMU guest agent and libvirt only.
- The MSI goes in with msiexec /qn (guest-file-write, 1 MiB chunks).
- Each app starts in the signed-in user's session (schtasks /it, a new task
  name per run) with scratch GLASSLET_* folders under C:\\e2e.
- Keys: virsh send-key (Linux key codes). The window's place: UIAutomation,
  run in the user's session too, written to a file.
- Screenshots are cropped to the app's window and the full frame is never
  kept: the VM desktop holds 기현님's personal notes (docs/E2E-TEST.md).
The desktop must be unlocked (LogonUI not running); the script stops if not.
"""
import base64
import json
import os
import subprocess
import sys
import time

VM = "win11"
MSI, OUT = sys.argv[1], sys.argv[2]
APPS = sys.argv[3:] or ["calc", "memo", "clock", "day", "todo"]
os.makedirs(os.path.join(OUT, "shots"), exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0
ROOT = r"C:\e2e"
PROG = r"C:\Program Files\Glasslet Suite"


def result(cid, app, ok, what, detail=""):
    global failed
    state = {True: "PASS", False: "FAIL", None: "NOTE"}[ok]
    failed += ok is False
    RESULTS.write(f"{cid}\t{app}\t{state}\t{what}\t{str(detail)[:300]}\n")
    print(state, cid, what, str(detail)[:200], flush=True)


def check(cid, app, what, cond, detail=""):
    result(cid, app, bool(cond), what, detail)
    return bool(cond)


def qa(cmd):
    r = subprocess.run(["virsh", "qemu-agent-command", VM, json.dumps(cmd)], capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    return json.loads(r.stdout)["return"]


def ps(script, timeout=600):
    pid = qa({"execute": "guest-exec", "arguments": {
        "path": "powershell.exe", "arg": ["-NoProfile", "-NonInteractive", "-Command", script], "capture-output": True}})["pid"]
    t = time.time()
    while time.time() - t < timeout:
        s = qa({"execute": "guest-exec-status", "arguments": {"pid": pid}})
        if s.get("exited"):
            dec = lambda k: base64.b64decode(s.get(k, "")).decode("utf-8", "replace")
            return s.get("exitcode"), dec("out-data"), dec("err-data")
        time.sleep(1)
    return None, "", "timeout"


def put(local, remote):
    h = qa({"execute": "guest-file-open", "arguments": {"path": remote, "mode": "wb"}})
    with open(local, "rb") as f:
        while chunk := f.read(1 << 20):
            qa({"execute": "guest-file-write", "arguments": {"handle": h, "buf-b64": base64.b64encode(chunk).decode()}})
    qa({"execute": "guest-file-close", "arguments": {"handle": h}})


def key(*names):
    for n in names:
        subprocess.run(["virsh", "send-key", VM, "--codeset", "linux", *n.split("+")], capture_output=True)
        time.sleep(0.25)


def typ(text):
    """Letters, digits and a few signs as Linux key codes (US layout)."""
    sign = {" ": "KEY_SPACE", "*": "KEY_LEFTSHIFT+KEY_8", "/": "KEY_SLASH", "-": "KEY_MINUS", ".": "KEY_DOT",
            "[": "KEY_LEFTBRACE", "]": "KEY_RIGHTBRACE", "=": "KEY_EQUAL", "+": "KEY_LEFTSHIFT+KEY_EQUAL"}
    for c in text:
        if c in sign:
            key(sign[c])
        elif c.isdigit():
            key(f"KEY_{c}")
        elif c.isalpha():
            key(f"KEY_LEFTSHIFT+KEY_{c.upper()}" if c.isupper() else f"KEY_{c.upper()}")


def in_session(name, cmd):
    """Runs cmd (a .cmd line) in the user's desktop session now."""
    task = f"glasslet-e2e-{name}-{int(time.time())}"
    ps(f'schtasks /create /f /tn {task} /ru from104 /it /sc once /st 00:00 /tr "{cmd}" | Out-Null; '
       f'schtasks /run /tn {task} | Out-Null; Start-Sleep 1; schtasks /delete /f /tn {task} | Out-Null')


def locked():
    _, out, _ = ps("Get-Process LogonUI -ErrorAction SilentlyContinue | Select -Expand Id")
    return bool(out.strip())


def window_rect(app):
    """The app's top window (UIAutomation in the user's session)."""
    script = (f"{ROOT}\\rect.ps1")
    ps(f"Remove-Item {ROOT}\\rect-{app}.json -ErrorAction SilentlyContinue")
    in_session(f"rect-{app}", f"powershell -NoProfile -WindowStyle Hidden -File {script} glasslet-{app} {ROOT}\\rect-{app}.json")
    for _ in range(20):
        time.sleep(0.5)
        _, out, _ = ps(f"Get-Content {ROOT}\\rect-{app}.json -ErrorAction SilentlyContinue")
        if out.strip():
            try:
                return json.loads(out)
            except ValueError:
                pass
    return None


def shot(app, name):
    """A screenshot cropped to the app's window; the full frame is deleted."""
    r = window_rect(app)
    full = os.path.join(OUT, ".full.ppm")
    subprocess.run(["virsh", "screenshot", VM, full], capture_output=True)
    if r and os.path.exists(full):
        subprocess.run(["magick", full, "-crop", f"{r['w']}x{r['h']}+{r['x']}+{r['y']}", "+repage",
                        os.path.join(OUT, "shots", f"{name}.png")], capture_output=True)
    if os.path.exists(full):
        os.remove(full)
    return r


def start(app):
    cfg = f"{ROOT}\\{app}"
    line = (f"set GLASSLET_CONFIG_DIR={cfg}\\config& set GLASSLET_STATE_DIR={cfg}\\state& "
            f"set GLASSLET_DATA_DIR={cfg}\\data& set GLASSLET_MEMO_DIR={cfg}\\memo& set GLASSLET_SECRETS_DIR={cfg}\\secrets& "
            f"start \"\" \"{PROG}\\glasslet-{app}.exe\"")
    ps(f"New-Item -ItemType Directory -Force {cfg} | Out-Null; Set-Content -Encoding ascii {cfg}\\run.cmd '@echo off`r`n{line}'")
    in_session(app, f"{cfg}\\run.cmd")
    time.sleep(6)


def running(app):
    _, out, _ = ps(f"Get-Process glasslet-{app} -ErrorAction SilentlyContinue | Select -Expand Id")
    return out.split()


def stop(app):
    ps(f"Stop-Process -Name glasslet-{app} -Force -ErrorAction SilentlyContinue")


def cli(*args):
    a = " ".join(f"'{x}'" for x in args)
    env = (f"$env:GLASSLET_CONFIG_DIR='{ROOT}\\cli\\config'; $env:GLASSLET_STATE_DIR='{ROOT}\\cli\\state'; "
           f"$env:GLASSLET_DATA_DIR='{ROOT}\\cli\\data'; $env:GLASSLET_SECRETS_DIR='{ROOT}\\cli\\secrets'; ")
    return ps(env + f"& '{PROG}\\glasslet-cli.exe' {a}")


RECT_PS1 = r"""
param($proc, $out)
Add-Type -AssemblyName UIAutomationClient
$p = Get-Process $proc -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if ($p) {
  $e = [System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
  $r = $e.Current.BoundingRectangle
  @{x=[int]$r.X; y=[int]$r.Y; w=[int]$r.Width; h=[int]$r.Height; name=$e.Current.Name} | ConvertTo-Json | Set-Content $out
}
"""


def main():
    if locked():
        result("win.unlocked", "all", False, "desktop is unlocked", "LogonUI is running: ask 기현님 to unlock")
        sys.exit(1)
    ps(f"New-Item -ItemType Directory -Force {ROOT} | Out-Null")
    tmp = os.path.join(OUT, "rect.ps1")
    with open(tmp, "w") as f:
        f.write(RECT_PS1)
    put(tmp, f"{ROOT}\\rect.ps1")
    put(MSI, f"{ROOT}\\glasslet.msi")
    rc, out, err = ps(f"$p = Start-Process msiexec -ArgumentList '/i {ROOT}\\glasslet.msi /qn /l*v {ROOT}\\msi.log' -Wait -PassThru; $p.ExitCode")
    check("win.install", "all", "msiexec /qn installs", out.strip() == "0", (out + err).strip()[-200:])
    rc, out, err = cli("calc", "12*3")
    check("win.cli", "cli", "cli calc 12*3", "36" in out, (out + err)[:120])
    for app in APPS:
        stop(app)
        start(app)
        pids = running(app)
        check(f"win.{app}.run", app, "starts and stays", pids, pids)
        r = shot(app, f"{app}-01")
        result(f"win.{app}.rect", app, None, "window rect", r)
        if app == "calc" and pids:
            key("KEY_ESC", "KEY_DELETE")
            typ("12*3")
            key("KEY_ENTER")
            shot(app, "calc-02")
            rc2, out2, _ = ps(f"Get-ChildItem -Recurse {ROOT}\\calc\\config | Select -Expand FullName")
            result("win.calc.files", app, None, "config files", out2.strip()[:200])
        if app == "todo" and pids:
            key("KEY_ESC", "KEY_N")
            typ("[TEST] win task")
            key("KEY_ENTER", "KEY_ESC")
            time.sleep(1.5)
            shot(app, "todo-02")
            _, out2, _ = ps(f"Get-ChildItem -Recurse {ROOT}\\todo\\data -Filter *.json | Get-Content -Raw")
            check("win.todo.add", app, "N + title saves on first run", "win task" in out2, out2[:150])
        stop(app)
    ps(f"Get-ChildItem -Recurse {ROOT} -Filter *.log | Select -Expand FullName")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
