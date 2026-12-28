#!/usr/bin/env python3
"""Install the Glasslet MSI in a Windows VM (E2E_VM, E2E_USER; win11) and drive the apps like a user.

    e2e-win.py MSI OUT [app...]          apps: calc memo clock day todo

Runs on gofu; talks to the VM through the QEMU guest agent and libvirt only.
- The MSI goes in with msiexec /qn (guest-file-write, 64 KiB chunks: one argv string).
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

VM = os.environ.get("E2E_VM", "win11")  # wintest-glasslet: a clean Windows, no VC++ runtime
USER = os.environ.get("E2E_USER", "from104")  # wintest: tester
MSI, OUT = sys.argv[1], sys.argv[2]
APPS = sys.argv[3:] or ["calc", "memo", "clock", "day", "todo"]
os.makedirs(os.path.join(OUT, "shots"), exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0
ROOT = r"C:\e2e"
PROG = r"C:\Program Files\Glasslet"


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
        try:
            s = qa({"execute": "guest-exec-status", "arguments": {"pid": pid}})
        except RuntimeError:  # the agent answers late while Windows is busy installing
            time.sleep(3)
            continue
        if s.get("exited"):
            dec = lambda k: base64.b64decode(s.get(k, "")).decode("utf-8", "replace")
            return s.get("exitcode"), dec("out-data"), dec("err-data")
        time.sleep(1)
    return None, "", "timeout"


def put(local, remote):
    h = qa({"execute": "guest-file-open", "arguments": {"path": remote, "mode": "wb"}})
    with open(local, "rb") as f:
        while chunk := f.read(64 << 10):  # one argv string is at most 128 KiB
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
    ps(f'schtasks /create /f /tn {task} /ru {USER} /it /sc once /st 00:00 /tr "{cmd}" | Out-Null; '
       f'schtasks /run /tn {task} | Out-Null; Start-Sleep 1; schtasks /delete /f /tn {task} | Out-Null')


def locked():
    # Only a LogonUI in the session with the desktop (explorer) counts: a
    # disconnected second session keeps its own LogonUI running.
    _, out, _ = ps("$s = (Get-Process explorer -ErrorAction SilentlyContinue).SessionId; "
                   "Get-Process LogonUI -ErrorAction SilentlyContinue | "
                   "? { $s -contains $_.SessionId } | Select -Expand Id")
    return bool(out.strip())


def window_rect(app, pid):
    """The window of process pid (in the user's session)."""
    script = (f"{ROOT}\\rect.ps1")
    ps(f"Remove-Item {ROOT}\\rect-{app}.json -ErrorAction SilentlyContinue")
    in_session(f"rect-{app}", f"powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File {script} {pid} {ROOT}\\rect-{app}.json")
    for _ in range(20):
        time.sleep(0.5)
        _, out, _ = ps(f"Get-Content {ROOT}\\rect-{app}.json -ErrorAction SilentlyContinue")
        if out.strip():
            try:
                return json.loads(out)
            except ValueError:
                pass
    return None


def shot(app, pid, name):
    """A screenshot cropped to the app's window; the full frame is deleted."""
    r = window_rect(app, pid)
    full = os.path.join(OUT, ".full.ppm")
    subprocess.run(["virsh", "screenshot", VM, full], capture_output=True)
    if r and os.path.exists(full) and r["w"] > 50 and r["h"] > 50 and r["x"] >= -16 and r["y"] >= -16:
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
    ps(f"New-Item -ItemType Directory -Force {cfg} | Out-Null; Set-Content -Encoding ascii {cfg}\\run.cmd '@echo off','{line}'")
    in_session(app, f"{cfg}\\run.cmd")
    time.sleep(6)


def running(app):
    _, out, _ = ps(f"Get-Process glasslet-{app} -ErrorAction SilentlyContinue | Select -Expand Id")
    return out.split()


def stop(pids):
    """Only the processes this run started: 기현님 may have the same app open."""
    if pids:
        ps("Stop-Process -Force -ErrorAction SilentlyContinue -Id " + ",".join(pids))


def cli(*args):
    a = " ".join(f"'{x}'" for x in args)
    env = (f"$env:GLASSLET_CONFIG_DIR='{ROOT}\\cli\\config'; $env:GLASSLET_STATE_DIR='{ROOT}\\cli\\state'; "
           f"$env:GLASSLET_DATA_DIR='{ROOT}\\cli\\data'; $env:GLASSLET_SECRETS_DIR='{ROOT}\\cli\\secrets'; ")
    return ps(env + f"& '{PROG}\\glasslet-cli.exe' {a}")


RECT_PS1 = r"""
param($id, $out)
# Physical pixels (as virsh screenshot), the app brought to the front, and the
# name of the process that holds the foreground afterwards.
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
}
'@
[W]::SetProcessDPIAware() | Out-Null
$p = Get-Process -Id $id -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }
if ($p) {
  $h = $p.MainWindowHandle
  [W]::ShowWindow($h, 9) | Out-Null
  (New-Object -ComObject WScript.Shell).AppActivate($p.Id) | Out-Null
  [W]::SetForegroundWindow($h) | Out-Null
  Start-Sleep -Milliseconds 400
  $r = New-Object W+R; [W]::GetWindowRect($h, [ref]$r) | Out-Null
  $fp = 0; [W]::GetWindowThreadProcessId([W]::GetForegroundWindow(), [ref]$fp) | Out-Null
  @{x=$r.L; y=$r.T; w=$r.Rt-$r.L; h=$r.B-$r.T; fg="$fp"} | ConvertTo-Json | Set-Content $out
}
"""


def run_app(app):
    ps(f"Remove-Item -Recurse -Force {ROOT}\\{app} -ErrorAction SilentlyContinue")  # a first run each time
    before = set(running(app))
    if before:
        result(f"win.{app}.own", app, None, "already running (left alone)", sorted(before))
    start(app)
    new = [p for p in running(app) if p not in before]
    check(f"win.{app}.run", app, "starts and stays", new, new)
    if len(new) != 1:
        stop(new)
        return
    pid = new[0]
    r = shot(app, pid, f"{app}-01")
    result(f"win.{app}.rect", app, None, "window rect", r)
    front = bool(r) and r.get("fg") == pid
    check(f"win.{app}.front", app, "window is in front before keys", front, r)
    if not front:
        stop(new)
        return  # never type into another window (the desktop has personal notes)
    if app == "calc":
        time.sleep(2)  # see todo below
        key("KEY_ESC", "KEY_DELETE")
        typ("12*3")
        key("KEY_ENTER")
        shot(app, pid, "calc-02")
    if app == "todo":
        # No pause after N: a person types on at once. The pause before it lets
        # the hidden PowerShell of window_rect() end; it can take the foreground
        # for a moment, and keys sent then are lost (seen 2026-12-13).
        time.sleep(2)
        key("KEY_ESC", "KEY_N")
        typ("[TEST] win task")
        key("KEY_ENTER", "KEY_ESC")
        time.sleep(1.5)
        shot(app, pid, "todo-02")
        _, out2, _ = ps(f"Get-ChildItem -Recurse {ROOT}\\todo\\data -Filter *.json | Get-Content -Raw")
        check("win.todo.add", app, "N + title typed at once saves whole", "[TEST] win task" in out2, out2[:200])
    stop(new)


def main():
    if locked():
        result("win.unlocked", "all", False, "desktop is unlocked", "LogonUI is running: ask 기현님 to unlock")
        sys.exit(1)
    ps(f"New-Item -ItemType Directory -Force {ROOT} | Out-Null")
    tmp = os.path.join(OUT, "rect.ps1")
    with open(tmp, "w") as f:
        f.write(RECT_PS1)
    put(tmp, f"{ROOT}\\rect.ps1")
    msi = f"{ROOT}\\glasslet-{int(time.time())}.msi"  # a fresh name: a broken run may hold the old one open
    put(MSI, msi)
    rc, out, err = ps(f"$p = Start-Process msiexec -ArgumentList '/i {msi} /qn /l*v {ROOT}\\msi.log' -Wait -PassThru; $p.ExitCode")
    check("win.install", "all", "msiexec /qn installs", out.strip() == "0", (out + err).strip()[-200:])
    rc, out, err = cli("calc", "12*3")
    check("win.cli", "cli", "cli calc 12*3", "36" in out, (out + err)[:120])
    # Minimise every window (Sticky Notes too): the glass shows what is behind
    # it, and keys must not reach anything else. Undone at the end.
    ps(f"Set-Content -Encoding ascii {ROOT}\\min.ps1 '(New-Object -ComObject Shell.Application).MinimizeAll()'; "
       f"Set-Content -Encoding ascii {ROOT}\\unmin.ps1 '(New-Object -ComObject Shell.Application).UndoMinimizeALL()'")
    in_session("min", f"powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File {ROOT}\\min.ps1")
    time.sleep(2)
    try:
        for app in APPS:
            run_app(app)
    finally:
        in_session("unmin", f"powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File {ROOT}\\unmin.ps1")
    ps(f"Get-ChildItem -Recurse {ROOT} -Filter *.log | Select -Expand FullName")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
