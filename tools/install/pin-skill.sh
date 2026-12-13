#!/usr/bin/env bash
# Pins skill.sh and skill.ps1 to the skills/glasslet of one commit: writes the commit and the
# SHA-256 of every file between the "pin" markers. The commit must be on GitHub (raw download).
#
#   tools/install/pin-skill.sh [COMMIT]     default: origin/devel
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
rev=$(git rev-parse --verify "${1:-origin/devel}^{commit}")
git merge-base --is-ancestor "$rev" origin/devel 2>/dev/null ||
  git tag --points-at "$rev" | grep -q . ||
  { echo "pin-skill: $rev is not on origin/devel or a tag" >&2; exit 1; }

files=$(git ls-tree -r --name-only "$rev" skills/glasslet | while read -r f; do
  printf '%s  %s\n' "$(git show "$rev:$f" | sha256sum | cut -d' ' -f1)" "${f#skills/glasslet/}"
done)

REV=$rev FILES=$files python3 - "$here/skill.sh" "$here/skill.ps1" <<'PY'
import os, re, sys
rev, files = os.environ["REV"], os.environ["FILES"]
blocks = {
    ".sh": f"COMMIT={rev}\nFILES='{files}'\n",
    ".ps1": f"$Commit = '{rev}'\n$Files = @'\n{files}\n'@\n",
}
for path in sys.argv[1:]:
    text = open(path, encoding="utf-8").read()
    new, n = re.subn(r"(# --- pin: [^\n]*\n).*?(# --- end pin ---)",
                     lambda m: m.group(1) + blocks[os.path.splitext(path)[1]] + m.group(2),
                     text, flags=re.S)
    if n != 1:
        sys.exit(f"pin-skill: no pin block in {path}")
    open(path, "w", encoding="utf-8").write(new)
    print(f"pinned {os.path.basename(path)} to {rev[:7]}")
PY
