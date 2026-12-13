#!/bin/sh
# Runs in the test container as an ordinary user: private D-Bus, AT-SPI bus
# that reports a screen reader, headless compositor, scratch GLASSLET_* folders,
# then tools/e2e/e2e.py. Nothing here can reach the host's buses or desktop.
#   inside.sh OUT [app...]       COMPOSITOR=sway (default) | kwin
set -e
out=$1; shift
export XDG_RUNTIME_DIR=/tmp/rt; mkdir -p -m 700 $XDG_RUNTIME_DIR
s=/tmp/scratch
export GLASSLET_CONFIG_DIR=$s/config GLASSLET_STATE_DIR=$s/state GLASSLET_DATA_DIR=$s/data \
  GLASSLET_MEMO_DIR=$s/memo GLASSLET_SECRETS_DIR=$s/secrets
mkdir -p $s/config $s/state $s/data $s/memo $s/secrets
exec dbus-run-session -- sh -c '
  /usr/libexec/at-spi-bus-launcher --launch-immediately & sleep 0.7
  for p in IsEnabled ScreenReaderEnabled; do
    gdbus call --session -d org.a11y.Bus -o /org/a11y/bus -m org.freedesktop.DBus.Properties.Set org.a11y.Status $p "<true>" >/dev/null 2>&1 || true
  done
  export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 QT_ACCESSIBILITY=1
  if [ "${COMPOSITOR:-sway}" = kwin ]; then
    # The installed kwin_wayland has file capabilities, which a container
    # refuses to exec; a copy has none.
    # KWin gives clients neither virtual keyboard nor screencopy: smoke only.
    export E2E_MODE=smoke
    cp "$(command -v kwin_wayland)" /tmp/kwin_wayland
    /tmp/kwin_wayland --virtual --no-lockscreen --no-global-shortcuts --width 1280 --height 800 --socket wayland-1 >"$0/logs/compositor.log" 2>&1 &
  else
    cp "$(command -v sway)" /tmp/sway
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 /tmp/sway -c /e2e/linux/sway.conf >"$0/logs/compositor.log" 2>&1 &
  fi
  for _ in $(seq 1 60); do [ -S "$XDG_RUNTIME_DIR/wayland-1" ] && break; sleep 0.3; done
  [ -S "$XDG_RUNTIME_DIR/wayland-1" ] || { echo "no compositor socket; see logs/compositor.log" >&2; exit 3; }
  export WAYLAND_DISPLAY=wayland-1; unset DISPLAY
  SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock 2>/dev/null | head -n 1); export SWAYSOCK
  python3 /e2e/e2e.py "$0" "$@"
' "$out" "$@"
