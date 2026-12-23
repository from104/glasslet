#!/usr/bin/env python3
"""freshen.py restore|save: lets Cargo reuse a cached target/ in CI.

Cargo compares file times, and a checkout gives every file the time of the
checkout, so each run compiled the vendored Slint and all our crates again.
`save` writes the git blob id of every file into target/, for the cache.
`restore` gives the files whose id is still the same an old time; a changed
file keeps the time of the checkout and is compiled. Run `save` only after the
whole workspace has been built: a crate not compiled yet would count as done.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

TREE = Path("target/ci-tree")
OLD = 946684800  # 2000-01-01


def tracked():
    """Path -> "mode blob" of every tracked file (as `git ls-files -s`)."""
    out = subprocess.run(["git", "ls-files", "-sz"], check=True, capture_output=True)
    files = {}
    for entry in out.stdout.decode().split("\0"):
        if entry:
            meta, path = entry.split("\t", 1)
            files[path] = meta
    return files


def folders(path):
    return [str(p) for p in Path(path).parents if str(p) != "."]


def save():
    TREE.parent.mkdir(exist_ok=True)
    text = "".join(f"{meta}\t{path}\0" for path, meta in tracked().items())
    TREE.write_bytes(text.encode())


def restore():
    now = tracked()
    if not TREE.exists():
        print("no cached tree: everything is compiled")
        return
    before = {}
    for entry in TREE.read_bytes().decode().split("\0"):
        if entry:
            meta, path = entry.split("\t", 1)
            before[path] = meta
    changed = {p for p in now.keys() | before.keys() if now.get(p) != before.get(p)}
    # A folder counts as changed with anything in it: build scripts watch some.
    changed_dirs = {d for p in changed for d in folders(p)}
    same = [p for p in now if p not in changed and not os.path.islink(p)]
    dirs = {d for p in now for d in folders(p)} - changed_dirs
    for path in [*same, *dirs]:
        os.utime(path, (OLD, OLD))
    # A new version number gives our crates new folders; drop the old ones.
    if "Cargo.lock" in changed:
        for old in Path("target").glob("*/build/glasslet-*"):
            shutil.rmtree(old)
    print(f"{len(same)} files unchanged, {len(changed)} changed")
    for path in sorted(changed)[:40]:
        print(" ", path)


if __name__ == "__main__":
    {"restore": restore, "save": save}[sys.argv[1]]()
