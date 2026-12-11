#!/bin/sh
# tab-walk.sh <app> [presses] [key]: start an app in a private a11y session,
# press Tab (or <key>) again and again, and print what has the focus after
# each press: the keyboard path through the first screen. A control that never
# shows up cannot be reached with Tab.
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
app=${1:?app}
n=${2:-40}
key=${3:-Tab}
exec "$here/session.sh" sh -c "
  # SEED: a shell command run first in the scratch dirs, e.g.
  # SEED='glasslet-cli todo add A; glasslet-cli todo add B'.
  [ -n \"\$SEED\" ] && PATH='$root/target/release':\$PATH sh -c \"\$SEED\" >/dev/null 2>&1
  '$root/target/release/glasslet-$app' >/dev/null 2>&1 & p=\$!
  sleep \${A11Y_WAIT:-4}
  # PRE: keys to press first (wtype arguments), e.g. PRE='-k Escape'.
  [ -n \"\$PRE\" ] && { wtype -k Shift_R \$PRE; sleep 0.5; }
  i=0
  while [ \$i -lt $n ]; do
    # wtype drops the first key of each call: send a harmless one first.
    wtype -k Shift_R -k '$key'
    sleep 0.25
    printf '%2d ' \$i; '$here/atspi-dump.py' --focused glasslet-$app
    i=\$((i + 1))
  done
  kill \$p"
