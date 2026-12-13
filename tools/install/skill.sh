#!/bin/sh
# Glasslet agent skill: one-touch install for Claude Code, Codex CLI and Gemini CLI.
#
#   curl -fsSL https://glasslet.atit.app/skill.sh | sh
#   curl -fsSL https://glasslet.atit.app/skill.sh | sh -s -- --remove
#
# Puts skills/glasslet of one pinned commit into ~/.claude/skills/glasslet and
# ~/.agents/skills/glasslet. Every file is checked against the SHA-256 below before
# anything is moved into place. No root, no package, no change outside those two folders.
# A folder that this script did not make (no .glasslet-skill file) or a link is left alone.
# The skill drives glasslet-cli; install the Suite first (https://glasslet.atit.app/install.sh).
set -eu

# --- pin: written by tools/install/pin-skill.sh ---
COMMIT=9b8608d37abfaf86f8213ac8af9f00aaf4e2da0d
FILES='0bcf5c9ff9a285cccc0361ba38415cf72fa441d19758037101e0970af3e30eec  SKILL.md
fceaa56dacbd4ce9e60fba8c440792734044cda441e112157740794db3438276  references/calc.md
ec59ce4cd11b0dce7d5c679f94662b4a0a453ac5ea660d178bb27fafe5003972  references/clock.md
0e638497169e6a8cf154b47f46858f091fb19ad3dec1172b731cc7a98196698f  references/day.md
94ef88fb8db2d9ee7fd7c2d7182838eb2fdcd55f4630f15a33778bd97c013666  references/memo.md
a2aec393ed3b613708cef2431086b39d460138a95f95dbca0b09cc187f0cf67d  references/overview.md
b1c9940cc3fa39033acf93fb1f6110251d3d1f5251b87e80aab1408f2e356bc0  references/sync.md
eec4765edecf376f7762a58240c7143268b1814c7b3fdec6f7ce57bd12e67c01  references/todo.md'
# --- end pin ---

main() {
  base="https://raw.githubusercontent.com/from104/glasslet/$COMMIT/skills/glasslet"
  targets="${HOME:?HOME is not set}/.claude/skills ${HOME}/.agents/skills"
  mark=.glasslet-skill

  say() { printf 'glasslet skill: %s\n' "$*"; }
  die() { printf 'glasslet skill: %s\n' "$*" >&2; exit 1; }

  case ${1:-} in
    --remove)
      for dir in $targets; do
        t="$dir/glasslet"
        if [ -L "$t" ]; then say "skip $t: a link, not made by this script"
        elif [ -f "$t/$mark" ]; then rm -rf "$t"; say "removed $t"
        elif [ -e "$t" ]; then say "skip $t: not made by this script"
        fi
      done
      return 0 ;;
    "") ;;
    *) die "unknown option $1 (only --remove)" ;;
  esac

  if command -v curl >/dev/null 2>&1; then get() { curl -fsSL --proto '=https' -o "$2" "$1"; }
  elif command -v wget >/dev/null 2>&1; then get() { wget -q -O "$2" "$1"; }
  else die "needs curl or wget"; fi
  if command -v sha256sum >/dev/null 2>&1; then sum() { sha256sum "$1" | cut -d' ' -f1; }
  elif command -v shasum >/dev/null 2>&1; then sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
  else die "needs sha256sum or shasum"; fi

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT INT TERM
  mkdir -p "$tmp/glasslet/references"
  while read -r want path; do
    get "$base/$path" "$tmp/glasslet/$path" || die "download failed: $path"
    have=$(sum "$tmp/glasslet/$path")
    [ "$have" = "$want" ] || die "checksum mismatch: $path (nothing installed)"
  done <<EOF
$FILES
EOF
  printf '%s\n' "$COMMIT" > "$tmp/glasslet/$mark"

  for dir in $targets; do
    t="$dir/glasslet"
    if [ -L "$t" ]; then say "skip $t: a link (a source checkout?), left as is"; continue; fi
    if [ -e "$t" ] && [ ! -f "$t/$mark" ]; then say "skip $t: a folder this script did not make"; continue; fi
    if [ -f "$t/$mark" ] && [ "$(cat "$t/$mark")" = "$COMMIT" ]; then say "up to date: $t"; continue; fi
    mkdir -p "$dir"
    rm -rf "$t.new"
    cp -R "$tmp/glasslet" "$t.new"
    rm -rf "$t"
    mv "$t.new" "$t"
    say "installed $t (${COMMIT%"${COMMIT#???????}"})"
  done

  if command -v glasslet-cli >/dev/null 2>&1 || \
     { command -v flatpak >/dev/null 2>&1 && flatpak info io.github.from104.glasslet >/dev/null 2>&1; }; then
    :
  else
    say "glasslet-cli not found: install the Suite first"
    say "  curl -fsSL https://glasslet.atit.app/install.sh | sh"
  fi
  say "Gemini CLI reads ~/.agents/skills only with its experimental skills setting on"
}

main "$@"
