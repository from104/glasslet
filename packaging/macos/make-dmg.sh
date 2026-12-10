#!/usr/bin/env bash
# Glasslet Calc.app in a .dmg (macOS). Run after `cargo build --release`.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
APP="$ROOT/dist/Glasslet Calc.app"
rm -rf "$APP" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$ROOT/target/release/glasslet-calc" "$APP/Contents/MacOS/glasslet-calc"
cp "$ROOT/LICENSE" "$ROOT/THIRD-PARTY-LICENSES.txt" "$APP/Contents/Resources/"
# Icon: an .iconset from the PNGs, then iconutil.
SET="$(mktemp -d)/glasslet.iconset"; mkdir -p "$SET"
for n in 16 32 128 256 512; do
  sips -z $n $n "$ROOT/packaging/icons/glasslet-512.png" --out "$SET/icon_${n}x${n}.png" >/dev/null
  d=$((n * 2)); [ $d -le 512 ] && sips -z $d $d "$ROOT/packaging/icons/glasslet-512.png" --out "$SET/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/glasslet.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Glasslet Calc</string>
  <key>CFBundleDisplayName</key><string>Glasslet Calc</string>
  <key>CFBundleIdentifier</key><string>io.github.from104.glasslet.calc</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleExecutable</key><string>glasslet-calc</string>
  <key>CFBundleIconFile</key><string>glasslet</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
hdiutil create -volname "Glasslet Calc" -srcfolder "$APP" -ov -format UDZO "$ROOT/dist/GlassletCalc-$VERSION-macos.dmg"
