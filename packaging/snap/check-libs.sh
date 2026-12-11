#!/bin/bash
# check-libs.sh <glasslet.snap>: resolve the snap's libraries the way they load
# at run time (the snap's own dirs first, then gnome-42-2204, then core22) and
# report missing libraries or symbols. Needs the gnome-42-2204 and core22 snaps
# installed. A 0.4.0 snap failed here: its staged harfbuzz shadowed the
# platform's, so gnome-42-2204's pango lacked hb_ot_color_has_paint.
set -eu
snap_file=$1
A=x86_64-linux-gnu
G=/snap/gnome-42-2204/current
C=/snap/core22/current
LD=$C/lib64/ld-linux-x86-64.so.2
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unsquashfs -q -d "$work/s" "$snap_file" >/dev/null
S=$work/s
L=/var/lib/snapd/lib/gl:$S/lib:$S/usr/lib:$S/usr/lib/$A:$G/lib/$A:$G/usr/lib/$A:$G/usr/lib:$G/lib:$C/lib/$A:$C/usr/lib/$A
bad=0
total=0
while IFS= read -r f; do
  total=$((total + 1))
  out=$(LD_TRACE_LOADED_OBJECTS=1 LD_WARN=1 LD_BIND_NOW=1 "$LD" --library-path "$L" "$f" 2>&1 |
    grep -E 'not found|undefined symbol' || true)
  if [ -n "$out" ]; then
    bad=$((bad + 1))
    echo "${f#"$S"/}: $(printf '%s\n' "$out" | head -1)"
  fi
done < <(find "$S/usr/lib/$A" -name '*.so*' -type f; ls "$S"/usr/bin/glasslet-*;
  echo "$G/usr/lib/$A/libpango-1.0.so.0"; echo "$G/usr/lib/$A/libgtk-3.so.0")
shadow=$(cd "$S/usr/lib/$A" && for f in *.so.*; do
  s=$(printf '%s' "$f" | sed 's/\(\.so\.[0-9]*\).*/\1/')
  [ -e "$G/usr/lib/$A/$s" ] && echo "$s"; done | sort -u)
if [ -n "$shadow" ]; then
  bad=$((bad + 1))
  echo "shadows gnome-42-2204: $(echo $shadow)"
fi
if ls "$S/usr/lib/$A" | grep -qE '^(dri|libLLVM-.*)$'; then
  bad=$((bad + 1))
  echo "old Mesa stack staged: $(ls "$S/usr/lib/$A" | grep -E '^(dri|libLLVM-.*)$' | tr '\n' ' ')"
fi
echo "checked $total files, $bad problems"
[ "$bad" -eq 0 ]
