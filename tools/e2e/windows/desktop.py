#!/usr/bin/env python3
"""Upgrade, wide windows, tray and reopening on a clean Windows test VM (the wintest tool).

    desktop.py NAME OLD_MSI MSI OUT      NAME: the wintest machine; it is reset to a clean Windows first

Installs OLD_MSI, puts one memo and one setting in the user's folders, upgrades
to MSI and compares them, then runs desktop.ps1 in the signed-in user's session.
"""
import os
import subprocess
import sys
import time

NAME, OLD, MSI, OUT = sys.argv[1:5]
os.makedirs(OUT, exist_ok=True)
RESULTS = open(os.path.join(OUT, "results.tsv"), "a", buffering=1)
failed = 0


def wt(cmd, *a, timeout=300):
    for _ in range(4):
        r = subprocess.run(["wintest", cmd, "-n", NAME, *a], capture_output=True, text=True, timeout=timeout)
        if "libvirtError" not in r.stderr:
            break
        time.sleep(5)  # the guest agent answers late while Windows is busy
    return r.stdout.strip()


def ps(s, user=False):
    return wt("run", *(["-u"] if user else []), s)


def check(cid, ok, what, detail=""):
    global failed
    failed += not ok
    line = f"{cid}\t{'PASS' if ok else 'FAIL'}\t{what}\t{detail[:200]}"
    RESULTS.write(line + "\n")
    print(line, flush=True)


def install(msi):
    wt("push", msi, r"C:\e2e")
    return ps(rf"$p = Start-Process msiexec -Wait -PassThru -ArgumentList '/i C:\e2e\{os.path.basename(msi)} /qn'; $p.ExitCode")


def main():
    wt("reset")
    wt("up")
    ps(r"New-Item -ItemType Directory -Force C:\e2e | Out-Null; icacls C:\e2e /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null")
    check("win.old", install(OLD) == "0", "the previous version installs", os.path.basename(OLD))
    user = r"C:\Users\tester\AppData"
    ps(rf"foreach ($d in 'Roaming','Local') {{ New-Item -ItemType Directory -Force {user}\$d\glasslet\memo | Out-Null; 'keep me' | Set-Content {user}\$d\glasslet\memo\e2e-keep.md }}")
    check("win.upgrade", install(MSI) == "0", "the new version installs over it", os.path.basename(MSI))
    left = ps(rf"(Get-Content {user}\Roaming\glasslet\memo\e2e-keep.md, {user}\Local\glasslet\memo\e2e-keep.md) -join ','; Remove-Item {user}\*\glasslet\memo\e2e-keep.md")
    check("win.kept", left == "keep me,keep me", "the user's files stay", left)
    n = ps(r"@(Get-ItemProperty HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* | ? DisplayName -like 'Glasslet*').DisplayVersion -join ','")
    ver = os.path.basename(MSI).split("-")[1]
    check("win.one", n == ver, "one version is installed", n)
    cli = ps(r"& 'C:\Program Files\Glasslet\glasslet-cli.exe' --version")
    check("win.cli", ver in cli, "the CLI runs without the VC++ runtime", cli)
    wt("push", os.path.join(os.path.dirname(os.path.abspath(__file__)), "desktop.ps1"), r"C:\e2e")
    ps(r"Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File C:\e2e\desktop.ps1'", user=True)
    end = time.time() + 600
    while time.time() < end and not ps(r"Get-Content -Encoding utf8 C:\e2e\desktop.tsv -ea 0").endswith("done"):
        time.sleep(5)
    wt("pull", r"C:\e2e\desktop.tsv", os.path.join(OUT, "desktop.tsv"))
    lines = open(os.path.join(OUT, "desktop.tsv"), encoding="utf-8-sig").read().split("\n")
    for l in lines:
        f = l.strip("\ufeff\r").split("\t")
        if len(f) == 4:
            check(f[0], f[1] == "PASS", f[2], f[3])
    check("win.finished", "done" in [l.strip() for l in lines], "the desktop script ran to its end")
    # JPEG: a full-size PNG takes the guest agent over a minute.
    for s in ("calc-max", "clock-max", "day-max", "todo-max", "memo-max", "tray-clock", "tray-memo"):
        wt("pull", rf"C:\e2e\{s}.jpg", os.path.join(OUT, f"{s}.jpg"))
    wt("down")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
