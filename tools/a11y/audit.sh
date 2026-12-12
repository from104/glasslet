#!/bin/sh
# audit.sh [out-dir] [app...]: start each app in a private a11y session
# (tools/a11y/session.sh), dump its AT-SPI tree and list the nodes a screen
# reader user cannot use. Writes <out>/<app>.tree and <out>/<app>.issues.
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
out=${1:-$root/target/a11y}
[ $# -gt 0 ] && shift
apps=${*:-calc memo day todo clock}
mkdir -p "$out"
status=0
for app in $apps; do
  bin="${BIN_DIR:-$root/target/release}/glasslet-$app"
  [ -x "$bin" ] || { echo "$app: no $bin"; continue; }
  "$here/session.sh" sh -c "
    '$bin' >'$out/$app.log' 2>&1 & p=\$!
    sleep \${A11Y_WAIT:-4}
    '$here/atspi-dump.py' glasslet-$app >'$out/$app.tree' 2>/dev/null
    '$here/atspi-dump.py' --issues glasslet-$app >'$out/$app.issues' 2>/dev/null
    kill \$p" >/dev/null 2>&1
  if grep -q '<gone' "$out/$app.tree"; then
    echo "$app: the dump failed (<gone> nodes), see $out/$app.tree"; status=1
  fi
  printf '%s: %s nodes, %s unusable\n' "$app" \
    "$(grep -c '\[' "$out/$app.tree")" "$(grep -c '\[' "$out/$app.issues")"
done
exit $status
