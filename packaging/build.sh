#!/usr/bin/env bash
# Build Glasslet packages into dist/.
#
#   packaging/build.sh [deb|rpm|appimage|flatpak|snap|nsis|msi|all]...
#
# Linux packages wrap target/release/glasslet (built here unless BIN= points
# at a binary). For packages that run on older systems, build on the oldest
# distribution you support (CI uses Ubuntu 22.04).
# Tools: deb needs dpkg-deb; rpm needs rpmbuild; appimage needs appimagetool
# (APPIMAGETOOL=path); flatpak needs flatpak-builder, the freedesktop 25.08
# runtime and SDK and its rust-stable extension (it builds from source); snap needs snapcraft; nsis needs makensis and a
# Windows build (WIN_BIN=path to glasslet.exe); msi runs `cargo wix` on Windows.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PKG="$ROOT/packaging"
DIST="$ROOT/dist"
ID=io.github.from104.glasslet
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
DEB_ARCH="$( [ "$ARCH" = x86_64 ] && echo amd64 || echo "$ARCH")"
mkdir -p "$DIST"

binary() {
  if [ -n "${BIN:-}" ]; then echo "$BIN"; return; fi
  (cd "$ROOT" && cargo build --release --locked >&2)
  echo "$ROOT/target/release/glasslet"
}

# The installed tree: /usr/bin, the desktop entry, metainfo, icons, docs.
stage() {
  local dest="$1" bin
  bin="$(binary)"
  install -Dm755 "$bin" "$dest/usr/bin/glasslet"
  install -Dm644 "$PKG/$ID.desktop" "$dest/usr/share/applications/$ID.desktop"
  install -Dm644 "$PKG/$ID.metainfo.xml" "$dest/usr/share/metainfo/$ID.metainfo.xml"
  for n in 16 32 48 64 128 256 512; do
    install -Dm644 "$PKG/icons/glasslet-$n.png" "$dest/usr/share/icons/hicolor/${n}x${n}/apps/$ID.png"
  done
  install -Dm644 "$PKG/icons/glasslet.svg" "$dest/usr/share/icons/hicolor/scalable/apps/$ID.svg"
  install -Dm644 "$ROOT/LICENSE" "$dest/usr/share/doc/glasslet/copyright"
  install -Dm644 "$ROOT/README.md" "$dest/usr/share/doc/glasslet/README.md"
  gzip -9nc "$ROOT/CHANGELOG.md" > "$dest/usr/share/doc/glasslet/changelog.gz"
}

build_deb() {
  local root; root="$(mktemp -d)"
  stage "$root"
  mkdir -p "$root/DEBIAN"
  cat > "$root/DEBIAN/control" <<EOF
Package: glasslet
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Depends: libc6, libssl3 | libssl3t64, libfontconfig1, libfreetype6, libxkbcommon0, libgl1, libegl1
Recommends: libxkbcommon-x11-0, libxcursor1, libxi6, libxrandr2
Maintainer: Seo Kihyun <from104@users.noreply.github.com>
Homepage: https://github.com/from104/glasslet
Description: Keyboard-first glass-panel calculator
 Five calculators (standard, unit, currency, radix, formula) in one native,
 translucent window, built for the keyboard and for screen readers. The
 successor of QCalc.
EOF
  dpkg-deb --root-owner-group --build "$root" "$DIST/glasslet_${VERSION}_${DEB_ARCH}.deb"
  rm -rf "$root"
}

build_rpm() {
  local top; top="$(mktemp -d)"
  stage "$top/root"
  mkdir -p "$top/SPECS"
  cat > "$top/SPECS/glasslet.spec" <<EOF
Name: glasslet
Version: $VERSION
Release: 1
Summary: Keyboard-first glass-panel calculator
License: MIT
URL: https://github.com/from104/glasslet
Requires: openssl-libs, fontconfig, freetype, libxkbcommon, mesa-libGL, mesa-libEGL
AutoReqProv: no
%description
Five calculators (standard, unit, currency, radix, formula) in one native,
translucent window, built for the keyboard and for screen readers.
%install
cp -a $top/root/. %{buildroot}/
%files
/usr/bin/glasslet
/usr/share/applications/$ID.desktop
/usr/share/metainfo/$ID.metainfo.xml
/usr/share/icons/hicolor/*/apps/$ID.*
/usr/share/doc/glasslet
EOF
  rpmbuild --define "_topdir $top" --define "_rpmdir $DIST" --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" -bb "$top/SPECS/glasslet.spec"
  rm -rf "$top"
}

build_appimage() {
  local dir tool="${APPIMAGETOOL:-appimagetool}"
  dir="$(mktemp -d)/Glasslet.AppDir"
  stage "$dir"
  ln -s usr/bin/glasslet "$dir/AppRun"
  cp "$PKG/$ID.desktop" "$dir/$ID.desktop"
  cp "$PKG/icons/glasslet-256.png" "$dir/$ID.png"
  ln -s "$ID.png" "$dir/.DirIcon"
  ARCH="$ARCH" "$tool" "$dir" "$DIST/Glasslet-${VERSION}-${ARCH}.AppImage"
}

build_flatpak() {
  local work; work="$(mktemp -d)"
  (cd "$PKG/flatpak" && flatpak-builder --user --force-clean --state-dir="$work/state" --repo="$work/repo" "$work/build" "$ID.yml" \
    && flatpak build-bundle "$work/repo" "$DIST/Glasslet-${VERSION}-${ARCH}.flatpak" "$ID")
  rm -rf "$work"
}

build_snap() {
  build_deb
  mkdir -p "$PKG/snap/local"
  cp "$DIST/glasslet_${VERSION}_${DEB_ARCH}.deb" "$PKG/snap/local/glasslet.deb"
  echo "$VERSION" > "$PKG/snap/local/version"
  (cd "$PKG" && snapcraft pack --output "$DIST/glasslet_${VERSION}_${DEB_ARCH}.snap")
}

build_nsis() {
  : "${WIN_BIN:?set WIN_BIN to a Windows glasslet.exe}"
  makensis -DVERSION="$VERSION" -DBIN="$WIN_BIN" -DROOT="$ROOT" -DOUT="$DIST/Glasslet-${VERSION}-setup.exe" "$PKG/windows/glasslet.nsi"
}

build_msi() {
  (cd "$ROOT" && cargo wix -p glasslet-calc --nocapture --output "$DIST/Glasslet-${VERSION}-x86_64.msi")
}

targets=("$@")
[ ${#targets[@]} -eq 0 ] && targets=(deb)
[ "${targets[0]}" = all ] && targets=(deb rpm appimage flatpak snap)
for t in "${targets[@]}"; do
  echo "== $t"
  "build_$t"
done
ls -la "$DIST"
