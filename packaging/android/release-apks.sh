#!/bin/bash
# Adds the five Android APKs to a draft GitHub release and publishes it.
# The APKs are signed with the Suite's release key, which stays on this
# machine (MOBILE-BUILD.md); CI makes the draft from the tag.
#
#   packaging/android/release-apks.sh v0.4.5           build, check, upload, publish
#   packaging/android/release-apks.sh v0.4.5 --no-build  use the APKs already built
set -euo pipefail
TAG=${1:?usage: release-apks.sh vX.Y.Z [--no-build]}
VERSION=${TAG#v}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=$ROOT/dist-android
# The release key's certificate (MOBILE-DESIGN D14).
CERT=9b410d72
APKSIGNER=$(ls -d "${ANDROID_HOME:-$HOME/Android/Sdk}"/build-tools/*/apksigner | sort -V | tail -1)

[ "$(gh release view "$TAG" --json isDraft -q .isDraft)" = true ] || { echo "$TAG is not a draft release" >&2; exit 1; }
rm -rf "$OUT" && mkdir -p "$OUT"
for app in calc memo clock day todo; do
  [ "${2:-}" = --no-build ] || sh "$ROOT/mobile/$app/build.sh"
  apk=$ROOT/mobile/$app/android/app/build/outputs/apk/release/app-release.apk
  name=$(tr '[:lower:]' '[:upper:]' <<< "${app:0:1}")${app:1}
  # Read the whole output first: grep -q stops reading early, and with
  # pipefail the writer's SIGPIPE fails the check at random.
  certs=$("$APKSIGNER" verify --print-certs "$apk" 2>/dev/null)
  grep -q "SHA-256 digest: $CERT" <<< "$certs" \
    || { echo "$app: not signed with the release key" >&2; exit 1; }
  aapt=$(dirname "$APKSIGNER")/aapt2
  badging=$("$aapt" dump badging "$apk")
  grep -q "versionName='$VERSION'" <<< "$badging" \
    || { echo "$app: versionName is not $VERSION" >&2; exit 1; }
  cp "$apk" "$OUT/Glasslet$name-$VERSION-android.apk"
done
# SHA256SUMS covers every asset, the APKs too.
gh release download "$TAG" -p SHA256SUMS -D "$OUT"
(cd "$OUT" && sha256sum -- *.apk >> SHA256SUMS)
gh release upload "$TAG" "$OUT"/*.apk "$OUT/SHA256SUMS" --clobber
gh release edit "$TAG" --draft=false --latest
gh release view "$TAG" --json assets -q '.assets[].name'
