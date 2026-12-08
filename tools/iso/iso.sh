#!/bin/bash
# iso.sh <cmd...>: run a command (a headless sway, a test app) in a session that
# cannot reach any input method or other desktop service. Never test against the
# user's live session: a test IME once took over dictation (2026-12-03) and a
# plain dbus-run-session still activated unim on the live display (2026-12-08).
# - a private bus with NO service directories (tools/iso/dbus.xml): nothing activates
# - no IM variables, no DISPLAY/WAYLAND_DISPLAY from the caller
# - XDG dirs point at an empty folder, the runtime dir is private
# ISO_DIR (default: a folder under $TMPDIR) holds the runtime dir.
here=$(cd "$(dirname "$0")" && pwd)
d=${ISO_DIR:-${TMPDIR:-/tmp}/glasslet-iso-$USER}
mkdir -p "$d/rt" "$d/empty" && chmod 700 "$d/rt"
exec env -u QT_IM_MODULES -u QT_IM_MODULE -u XMODIFIERS -u GTK_IM_MODULE -u SDL_IM_MODULE -u CLUTTER_IM_MODULE \
  -u DBUS_SESSION_BUS_ADDRESS -u DISPLAY -u WAYLAND_DISPLAY \
  XDG_RUNTIME_DIR="$d/rt" XDG_DATA_DIRS="$d/empty" XDG_DATA_HOME="$d/empty" XDG_CONFIG_DIRS="$d/empty" XDG_CURRENT_DESKTOP=none \
  dbus-run-session --config-file="$here/dbus.xml" -- "$@"
