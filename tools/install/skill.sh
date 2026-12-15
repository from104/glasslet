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
COMMIT=c2ed17856acfb48dacd6f5f86602298048a7be86
FILES='12e666b60466b44b8c19f05aef456eef3eb97d8c77793dd668086d3c8edf9e67  SKILL.md
fceaa56dacbd4ce9e60fba8c440792734044cda441e112157740794db3438276  references/calc.md
b593b83c1edb9fb6e019b450dbea6bbca221be35ce1a0680588f3a53704abac6  references/clock.md
fcb323a7a098e397004e1534915cd12fd7f72f304bf059a34b18b4df87971fd9  references/day.md
656ae2c7ab2c0b2ff4ff7814985719d3877f29b4ba08bda6af17e53c21cfaffd  references/memo.md
ae6225c37069089c43e0c2676bfbd6f90ec12cb0d737979b26c450e682b80774  references/overview.md
4413f8f3070d8225112d50afb39ec3ce7a7defbed41793b41c20d584aa6f4eaf  references/sync.md
3c21533c3bbbe661bbf895249c17ae82cebe1f6ff2fd01f9c1d737650a03ef44  references/todo.md'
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
