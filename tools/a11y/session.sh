#!/bin/sh
# session.sh <cmd...>: run <cmd> inside tools/iso/iso.sh with a private AT-SPI
# bus that reports "screen reader on", and a headless sway. Nothing reaches the
# live desktop or its input method. Example:
#   tools/a11y/session.sh sh -c 'target/release/glasslet-calc & sleep 3; tools/a11y/atspi-dump.py'
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
if [ -z "$GLASSLET_A11Y_INNER" ]; then
  export GLASSLET_A11Y_INNER=1
  exec "$root/tools/iso/iso.sh" "$0" "$@"
fi
set -e
cfg=$(mktemp -d)
export GLASSLET_CONFIG_DIR="$cfg/config" GLASSLET_STATE_DIR="$cfg/state" GLASSLET_DATA_DIR="$cfg/data" \
  GLASSLET_MEMO_DIR="$cfg/memo" GLASSLET_SECRETS_DIR="$cfg/secrets"
GSETTINGS_SCHEMA_DIR=/usr/share/glib-2.0/schemas GSETTINGS_BACKEND=memory \
  /usr/libexec/at-spi-bus-launcher --launch-immediately &
bus=$!
sleep 0.5
# Tell toolkits a screen reader runs (what GNOME sets when Orca starts).
gdbus call --session -d org.a11y.Bus -o /org/a11y/bus -m org.freedesktop.DBus.Properties.Set \
  org.a11y.Status IsEnabled '<true>' >/dev/null
gdbus call --session -d org.a11y.Bus -o /org/a11y/bus -m org.freedesktop.DBus.Properties.Set \
  org.a11y.Status ScreenReaderEnabled '<true>' >/dev/null
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 QT_ACCESSIBILITY=1
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$root/docs/sway-headless.conf" >/dev/null 2>&1 &
sw=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.3; done
export WAYLAND_DISPLAY=wayland-1
# swaymsg works inside, e.g. `swaymsg output HEADLESS-1 resolution 1280x800`.
SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock 2>/dev/null | head -n 1)
export SWAYSOCK
unset DISPLAY
cd "$root"
status=0
"$@" || status=$?
kill "$sw" "$bus" 2>/dev/null || true
rm -rf "$cfg"
exit $status
