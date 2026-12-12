#!/usr/bin/env bash
# Puts the glasslet agent skill where agents look for it, as links to skills/glasslet,
# so a pull updates it.
#
#   tools/agent-skill/install.sh            ~/.claude/skills (Claude Code), ~/.agents/skills (Codex, Gemini CLI)
#   tools/agent-skill/install.sh --remove   takes the links away (only links that point here)
#   tools/agent-skill/install.sh --zip F    F = a zip for upload (claude.ai, ChatGPT skills)
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
src="$root/skills/glasslet"
targets=("$HOME/.claude/skills" "$HOME/.agents/skills")

case ${1:-} in
  --zip)
    out=${2:?--zip needs a file name}
    [[ $out == /* ]] || out="$PWD/$out"
    rm -f "$out"
    (cd "$root/skills" && zip -qr "$out" glasslet)
    echo "wrote $out"
    ;;
  --remove)
    for dir in "${targets[@]}"; do
      link="$dir/glasslet"
      if [[ -L $link && $(readlink "$link") == "$src" ]]; then
        rm "$link"
        echo "removed $link"
      fi
    done
    ;;
  "")
    for dir in "${targets[@]}"; do
      link="$dir/glasslet"
      if [[ -e $link && ! -L $link ]]; then
        echo "skip $link: a real folder is there" >&2
        continue
      fi
      mkdir -p "$dir"
      ln -sfn "$src" "$link"
      echo "linked $link -> $src"
    done
    ;;
  *)
    echo "usage: $0 [--remove | --zip FILE]" >&2
    exit 2
    ;;
esac
