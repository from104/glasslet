#!/bin/bash
# tools/e2e/linux/flatpak.sh WORK
# Tests the Flatpak built into WORK/repo (docs/E2E-TEST.md "Flatpak") without
# touching the user's Flatpak: a separate user installation in WORK/user, HOME
# and every GLASSLET_* folder in WORK/scratch, a headless sway in tools/iso/iso.sh.
# The KDE runtime comes from the system installation, or is copied into the repo
# from the user's one (build-commit-from, read only).
set -e
W=$(realpath "$1"); here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd)
if [ -z "$INSIDE" ]; then
  for ref in runtime/org.kde.Platform/x86_64/6.10 runtime/org.freedesktop.Platform.GL.default/x86_64/25.08; do
    ostree --repo="$W/repo" refs | grep -qx "$ref" ||
      flatpak build-commit-from --src-repo="$HOME/.local/share/flatpak/repo" --src-ref="flathub:$ref" "$W/repo" "$ref"
  done
  export FLATPAK_USER_DIR="$W/user"
  flatpak --user remote-add --if-not-exists --no-gpg-verify local "$W/repo"
  flatpak --user install -y --noninteractive --or-update local io.github.from104.glasslet
  exec "$root/tools/iso/iso.sh" env INSIDE=1 APPS="${APPS:-}" bash "$0" "$W"
fi
S=$W/scratch; rm -rf "$S"; mkdir -p "$S/home" "$S/shots"
export HOME=$S/home FLATPAK_USER_DIR=$W/user GLASSLET_CONFIG_DIR=$S/c GLASSLET_STATE_DIR=$S/s \
  GLASSLET_DATA_DIR=$S/d GLASSLET_MEMO_DIR=$S/m GLASSLET_SECRETS_DIR=$S/k
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$root/docs/sway-headless.conf" >"$S/sway.log" 2>&1 &
sw=$!
for _ in $(seq 1 200); do ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null 2>&1 && break; sleep 0.3; done
ls "$XDG_RUNTIME_DIR"/wayland-? >/dev/null || { echo "FAIL no headless sway"; kill $sw; exit 1; }
WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -n 1)"); export WAYLAND_DISPLAY
fail=0
for a in ${APPS:-calc memo clock day todo}; do
  flatpak run --filesystem="$S" --command="glasslet-$a" io.github.from104.glasslet >"$S/$a.log" 2>&1 &
  p=$!; sleep 7
  if kill -0 $p 2>/dev/null; then echo "PASS $a runs"; else echo "FAIL $a runs"; fail=1; fi
  # Shift_L first: a wtype call drops its first key.
  case $a in
    calc) wtype -d 150 -k Shift_L -k Escape -s 300 -k Delete '12*3' -k Return ;;
    todo) wtype -d 150 -k Shift_L -k Escape -s 300 -k n -s 800 'TEST flatpak' -k Return -k Escape; sleep 1.5
          if grep -rq "TEST flatpak" "$S/d"; then echo "PASS todo N saves"; else echo "FAIL todo N saves"; fail=1; fi ;;
  esac
  sleep 1; grim "$S/shots/$a.png"
  kill $p; wait $p 2>/dev/null || true
done
kill $sw
echo "shots: $S/shots (calc should show 12 × 3 = 36)"
exit $fail
