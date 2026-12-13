#!/bin/sh
# Glasslet Suite: one-touch install on Linux (x86_64).
#
#   curl -fsSL https://glasslet.atit.app/install.sh | sh
#   curl -fsSL https://glasslet.atit.app/install.sh | GLASSLET_FORMAT=flatpak sh
#   curl -fsSL https://glasslet.atit.app/install.sh | GLASSLET_VERSION=0.4.0 sh
#
# Takes the package of the latest GitHub release (or GLASSLET_VERSION), checks it against the
# release's SHA256SUMS and installs it. The format follows what is already installed, else the
# system: deb (apt), rpm (dnf, zypper), else Flatpak (per user). deb and rpm ask for sudo.
# Running it again updates, or does nothing when that version is in place.
set -eu

main() {
  repo=https://github.com/from104/glasslet
  app=io.github.from104.glasslet
  say() { printf 'glasslet: %s\n' "$*"; }
  die() { printf 'glasslet: %s\n' "$*" >&2; exit 1; }
  has() { command -v "$1" >/dev/null 2>&1; }

  [ "$(uname -s)" = Linux ] || die "this script is for Linux; Windows: irm https://glasslet.atit.app/install.ps1 | iex"
  case $(uname -m) in x86_64|amd64) ;; *) die "no package for $(uname -m) yet (x86_64 only); see $repo/releases" ;; esac

  if has curl; then get() { curl -fsSL --proto '=https' -o "$2" "$1"; }
  elif has wget; then get() { wget -q -O "$2" "$1"; }
  else die "needs curl or wget"; fi
  if has sha256sum; then sum() { sha256sum "$1" | cut -d' ' -f1; }
  elif has shasum; then sum() { shasum -a 256 "$1" | cut -d' ' -f1; }
  else die "needs sha256sum or shasum"; fi

  flatpak_scope() {
    has flatpak || return 1
    if flatpak info --user "$app" >/dev/null 2>&1; then echo --user
    elif flatpak info --system "$app" >/dev/null 2>&1; then echo --system
    else return 1; fi
  }

  scope=
  # What is installed now decides the format, so an update never puts a second copy beside it.
  now=
  if has dpkg-query && dpkg-query -W -f='${Status}' glasslet-suite 2>/dev/null | grep -q 'ok installed'; then
    fmt=deb; now=$(dpkg-query -W -f='${Version}' glasslet-suite)
  elif has rpm && rpm -q glasslet-suite >/dev/null 2>&1; then
    fmt=rpm; now=$(rpm -q --qf '%{VERSION}' glasslet-suite)
  elif scope=$(flatpak_scope); then
    fmt=flatpak
  else
    fmt=${GLASSLET_FORMAT:-}
    if [ -z "$fmt" ]; then
      if has apt-get && has dpkg; then fmt=deb
      elif { has dnf || has zypper || has yum; } && has rpm; then fmt=rpm
      elif has flatpak; then fmt=flatpak
      else die "no apt, dnf, zypper or flatpak here; get a package from $repo/releases"; fi
    fi
  fi
  [ -n "${GLASSLET_FORMAT:-}" ] && [ "$GLASSLET_FORMAT" != "$fmt" ] &&
    die "Glasslet is installed as $fmt; remove it first to switch to $GLASSLET_FORMAT"
  case $fmt in deb|rpm|flatpak) ;; *) die "GLASSLET_FORMAT must be deb, rpm or flatpak" ;; esac

  if [ -n "${GLASSLET_VERSION:-}" ]; then dl="$repo/releases/download/v${GLASSLET_VERSION#v}"
  else dl="$repo/releases/latest/download"; fi

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT INT TERM
  chmod 755 "$tmp"   # apt reads the file as the _apt user
  get "$dl/SHA256SUMS" "$tmp/SHA256SUMS" || die "no release at $dl"
  case $fmt in
    deb) pat='glasslet-suite_.*_amd64\.deb' ;;
    rpm) pat='glasslet-suite-.*\.x86_64\.rpm' ;;
    flatpak) pat='GlassletSuite-.*-x86_64\.flatpak' ;;
  esac
  line=$(grep -E "^[0-9a-f]{64}  $pat\$" "$tmp/SHA256SUMS" | head -n 1) || die "the release has no $fmt package"
  want=${line%% *}
  file=${line#*  }
  ver=$(printf '%s\n' "$file" | sed -E 's/^(glasslet-suite[_-]|GlassletSuite-)([0-9][^_-]*).*/\2/')

  if [ "$fmt" = flatpak ]; then
    now=$(flatpak info "$scope" "$app" 2>/dev/null | sed -n 's/^ *Version: *//p' | head -n 1) || now=
  fi
  if [ -n "$now" ] && [ -z "${GLASSLET_REINSTALL:-}" ]; then
    if [ "$now" = "$ver" ]; then say "Glasslet $ver ($fmt) is already installed"; return 0; fi
    if [ "$(printf '%s\n%s\n' "$now" "$ver" | sort -V | tail -n 1)" = "$now" ]; then
      say "Glasslet $now ($fmt) is installed, newer than $ver; nothing to do"; return 0
    fi
  fi

  say "downloading $file"
  get "$dl/$file" "$tmp/$file" || die "download failed: $file"
  [ "$(sum "$tmp/$file")" = "$want" ] || die "checksum mismatch: $file (nothing installed)"
  chmod 644 "$tmp/$file"

  if [ "$fmt" != flatpak ]; then
    if [ "$(id -u)" = 0 ]; then su_=; elif has sudo; then su_=sudo; else die "needs root or sudo for $fmt"; fi
  fi
  case $fmt in
    deb) $su_ apt-get install -y "$tmp/$file" ;;
    rpm)
      if has dnf; then $su_ dnf install -y "$tmp/$file"
      elif has zypper; then $su_ zypper --non-interactive install --allow-unsigned-rpm "$tmp/$file"
      else $su_ yum install -y "$tmp/$file"; fi ;;
    flatpak) flatpak install "${scope:---user}" --noninteractive --reinstall "$tmp/$file" ;;
  esac

  say "installed Glasslet $ver ($fmt)"
  say "agent skill for Claude Code, Codex, Gemini: curl -fsSL https://glasslet.atit.app/skill.sh | sh"
}

main "$@"
