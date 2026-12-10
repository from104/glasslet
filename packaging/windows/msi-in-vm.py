#!/usr/bin/env python3
"""Build the Glasslet Suite MSI on gofu without CI (docs/WINDOWS-BUILD.md).

    packaging/windows/msi-in-vm.py            # from committed HEAD
    packaging/windows/msi-in-vm.py --no-split

1. `git archive HEAD` (never the working tree: another session may have
   uncommitted edits) into target-audit/msi-<hash>/src.
2. Cross-build the six exes (x86_64-pc-windows-gnu) with the built-in Google
   client baked in (.secrets/google-client.json; CI has no such secret).
3. WiX 5.0.2 runs inside the win11 VM: wix needs Windows (msi.dll). The VM has
   only the .NET 6 runtime, so `dotnet wix.dll` from the nuget package works
   without a .NET SDK. Files go in over a one-shot HTTP server on virbr0 and
   the MSI comes back through the guest agent (guest-file-read, 1 MiB chunks:
   bigger reads fail in virsh).
4. The MSI (~35 MB) is over the project folder's 20 MiB limit: a stored
   (-0) split zip of 17 MiB parts, opened with 7-Zip.
The VM is shut down again if this script started it; its work folder is
removed. No install test (기현님 2026-12-07: skip it unless asked).
"""
import base64, json, os, shutil, subprocess, sys, threading, time, urllib.request, zipfile
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
VM, HOST_IP, PORT = "win11", "192.168.122.1", 8765
WIX = "5.0.2"
APPS = ["calc", "memo", "clock", "day", "todo", "cli"]
CACHE = REPO / "target-audit" / "wix-cache"


def sh(*a, **k):
    return subprocess.run(a, check=True, text=True, **k)


def qa(cmd):
    r = subprocess.run(["virsh", "qemu-agent-command", VM, json.dumps(cmd)], capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    return json.loads(r.stdout)["return"]


def ps(script, timeout=900):
    """Run PowerShell in the VM as SYSTEM; return (exit code, stdout)."""
    enc = base64.b64encode(script.encode("utf-16-le")).decode()
    pid = qa({"execute": "guest-exec", "arguments": {"path": "powershell.exe",
              "arg": ["-NoProfile", "-NonInteractive", "-EncodedCommand", enc], "capture-output": True}})["pid"]
    t = time.time()
    while True:
        s = qa({"execute": "guest-exec-status", "arguments": {"pid": pid}})
        if s["exited"]:
            return s.get("exitcode"), base64.b64decode(s.get("out-data", "")).decode("utf-8", "replace")
        if time.time() - t > timeout:
            raise TimeoutError(script[:60])
        time.sleep(2)


def nupkg(name):
    """wix / WixToolset.UI.wixext from nuget.org, cached and unpacked."""
    out = CACHE / f"{name}-{WIX}"
    if not out.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        pkg = CACHE / f"{name}.{WIX}.nupkg"
        url = f"https://api.nuget.org/v3-flatcontainer/{name.lower()}/{WIX}/{name.lower()}.{WIX}.nupkg"
        urllib.request.urlretrieve(url, pkg)
        zipfile.ZipFile(pkg).extractall(out)
    return out


def main():
    split = "--no-split" not in sys.argv
    head = sh("git", "-C", str(REPO), "rev-parse", "--short", "HEAD", capture_output=True).stdout.strip()
    work = REPO / "target-audit" / f"msi-{head}"
    src = work / "src"
    if not src.exists():
        src.mkdir(parents=True)
        subprocess.run(f"git -C '{REPO}' archive HEAD | tar -x -C '{src}'", shell=True, check=True)
    version = next(l.split('"')[1] for l in (src / "Cargo.toml").read_text().splitlines() if l.startswith("version"))

    # 2. exes
    tdir = REPO / "target-audit" / "msi-target"
    env = dict(os.environ, GLASSLET_GOOGLE_CLIENT=str(REPO / ".secrets/google-client.json"), CARGO_TARGET_DIR=str(tdir))
    if not Path(env["GLASSLET_GOOGLE_CLIENT"]).exists():
        sys.exit("no .secrets/google-client.json: the MSI would have no Google sign-in")
    args = ["cargo", "build", "--release", "--locked", "--target", "x86_64-pc-windows-gnu"]
    for a in APPS:
        args += ["-p", f"glasslet-{a}"]
    sh(*args, cwd=src, env=env)
    rel = tdir / "x86_64-pc-windows-gnu" / "release"

    # stage: the layout glasslet-suite.wxs expects under Root
    st = work / "stage"
    shutil.rmtree(st, ignore_errors=True)
    for d in ["root/target/release", "root/packaging/windows", "root/packaging/icons", "wix", "ui"]:
        (st / d).mkdir(parents=True)
    for a in APPS:
        shutil.copy(rel / f"glasslet-{a}.exe", st / "root/target/release")
    for f in ["glasslet-suite.wxs", "package.txt", "License.rtf"]:
        shutil.copy(src / "packaging/windows" / f, st / "root/packaging/windows")
    for f in (src / "packaging/icons").glob("*.ico"):
        shutil.copy(f, st / "root/packaging/icons")
    shutil.copy(src / "LICENSE", st / "root")
    shutil.copy(src / "THIRD-PARTY-LICENSES.txt", st / "root")
    shutil.copytree(nupkg("wix") / "tools/net6.0/any", st / "wix", dirs_exist_ok=True)
    shutil.copy(nupkg("WixToolset.UI.wixext") / "wixext5/WixToolset.UI.wixext.dll", st / "ui")
    shutil.make_archive(str(work / "stage"), "zip", st)

    # 3. VM
    started = "실행 중" not in sh("virsh", "domstate", VM, capture_output=True).stdout and \
              "running" not in sh("virsh", "domstate", VM, capture_output=True).stdout
    if started:
        sh("virsh", "start", VM)
    for _ in range(60):
        try:
            qa({"execute": "guest-ping"})
            break
        except RuntimeError:
            time.sleep(5)
    srv = ThreadingHTTPServer((HOST_IP, PORT), partial(SimpleHTTPRequestHandler, directory=str(work)))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    vd = r"C:\glasslet-msi-build"
    msi = f"GlassletSuite-{version}-x86_64.msi"
    try:
        code, out = ps(f'''$ProgressPreference="SilentlyContinue"; $d="{vd}"
Remove-Item -Recurse -Force $d -ErrorAction SilentlyContinue; New-Item -ItemType Directory $d | Out-Null
Invoke-WebRequest http://{HOST_IP}:{PORT}/stage.zip -OutFile $d\\stage.zip; Expand-Archive $d\\stage.zip $d; cd $d\\root
& "C:\\Program Files\\dotnet\\dotnet.exe" $d\\wix\\wix.dll build -arch x64 -ext $d\\ui\\WixToolset.UI.wixext.dll -d Version={version} -d Root=$d\\root -o $d\\out\\{msi} $d\\root\\packaging\\windows\\glasslet-suite.wxs 2>&1
exit $LASTEXITCODE''')
        print(out[-3000:])
        if code:
            sys.exit(f"wix failed ({code})")
        h = qa({"execute": "guest-file-open", "arguments": {"path": vd + "\\out\\" + msi, "mode": "rb"}})
        with open(work / msi, "wb") as f:
            while True:
                r = qa({"execute": "guest-file-read", "arguments": {"handle": h, "count": 1 << 20}})
                f.write(base64.b64decode(r["buf-b64"]))
                if r["eof"] or r["count"] == 0:
                    break
        qa({"execute": "guest-file-close", "arguments": {"handle": h}})
    finally:
        srv.shutdown()
        try:
            ps(f'Remove-Item -Recurse -Force "{vd}" -ErrorAction SilentlyContinue')
        except Exception as e:
            print("VM cleanup failed:", e)
        if started:
            subprocess.run(["virsh", "shutdown", VM])

    # 4. name and split
    name = f"GlassletSuite-{version}-devel-{head}-{time.strftime('%Y%m%d')}-x86_64"
    shutil.copy(work / msi, work / f"{name}.msi")
    out = work / "split"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir()
    if split:
        sh("zip", "-q", "-0", "-j", "-s", "17m", str(out / f"{name}-split.zip"), str(work / f"{name}.msi"))
    print("MSI:", work / f"{name}.msi")
    for p in sorted(out.iterdir()):
        print("part:", p, p.stat().st_size)


if __name__ == "__main__":
    main()
