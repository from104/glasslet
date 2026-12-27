#!/usr/bin/env bash
# Build the Glasslet Suite packages into dist/.
#
#   packaging/build.sh [deb|rpm|flatpak|msi|sums|all]...
#
# Every package holds the whole Suite: glasslet-calc, glasslet-memo,
# glasslet-clock, glasslet-day, glasslet-todo and glasslet-cli (docs/PACKAGING-PLAN.md). The file names are
# fixed, because the apps' update check looks for them on the GitHub release.
#
# Linux packages wrap target/release/ (built here unless BIN_DIR= points at a
# folder with the six binaries). For packages that run on older systems,
# build on the oldest distribution you support (CI uses Ubuntu 22.04).
# Tools: deb needs dpkg-deb; rpm needs rpmbuild; flatpak needs flatpak-builder,
# the freedesktop 25.08 runtime and SDK and its rust-stable extension (it builds
# from source); msi needs the WiX CLI 4 or newer
# (`dotnet tool install --global wix`) on Windows, after a release build.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PKG="$ROOT/packaging"
DIST="$ROOT/dist"
VERSION="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
DEB_ARCH="$( [ "$ARCH" = x86_64 ] && echo amd64 || echo "$ARCH")"
APPS=(calc memo clock day todo)
BINS=(glasslet-calc glasslet-memo glasslet-clock glasslet-day glasslet-todo glasslet-cli)
mkdir -p "$DIST"

bin_dir() {
  if [ -n "${BIN_DIR:-}" ]; then echo "$BIN_DIR"; return; fi
  (cd "$ROOT" && cargo build --release --locked >&2)
  echo "$ROOT/target/release"
}

# The installed tree: /usr/bin, a desktop entry, metainfo and icons per app, docs.
stage() {
  local dest="$1" dir app id icon n b
  dir="$(bin_dir)"
  for b in "${BINS[@]}"; do
    install -Dm755 "$dir/$b" "$dest/usr/bin/$b"
  done
  # The 0.2 command name, for one release.
  ln -s glasslet-calc "$dest/usr/bin/glasslet"
  for app in "${APPS[@]}"; do
    id="io.github.from104.glasslet.$app"
    icon="glasslet-$app"; [ "$app" = calc ] && icon=glasslet
    install -Dm644 "$PKG/$id.desktop" "$dest/usr/share/applications/$id.desktop"
    install -Dm644 "$PKG/$id.metainfo.xml" "$dest/usr/share/metainfo/$id.metainfo.xml"
    for n in 16 32 48 64 128 256 512; do
      install -Dm644 "$PKG/icons/$icon-$n.png" "$dest/usr/share/icons/hicolor/${n}x${n}/apps/$id.png"
    done
    install -Dm644 "$PKG/icons/$icon.svg" "$dest/usr/share/icons/hicolor/scalable/apps/$id.svg"
  done
  install -Dm644 "$ROOT/LICENSE" "$dest/usr/share/doc/glasslet-suite/copyright"
  install -Dm644 "$ROOT/THIRD-PARTY-LICENSES.txt" "$dest/usr/share/doc/glasslet-suite/THIRD-PARTY-LICENSES.txt"
  install -Dm644 "$ROOT/README.md" "$dest/usr/share/doc/glasslet-suite/README.md"
  install -Dm644 "$ROOT/README-en.md" "$dest/usr/share/doc/glasslet-suite/README-en.md"
  gzip -9nc "$ROOT/CHANGELOG.md" > "$dest/usr/share/doc/glasslet-suite/changelog.gz"
}

DESC_SHORT="Glass desktop apps for the keyboard: calculator, sticky notes, clock"
DESC_LONG="Glasslet Calc (five calculators, the successor of QCalc), Glasslet Memo
(glass sticky notes kept as md files) and Glasslet Clock (an analog clock in
the tray with alarms, lunar dates, timers and stopwatches), with glasslet-cli
for scripts. Native, translucent windows built for the keyboard."

build_deb() {
  local root; root="$(mktemp -d)"
  stage "$root"
  # Tells the update check how this copy was installed (glasslet-shell::update).
  install -Dm644 /dev/null "$root/usr/share/glasslet/package" && echo deb > "$root/usr/share/glasslet/package"
  mkdir -p "$root/DEBIAN"
  {
    cat <<EOF
Package: glasslet-suite
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Depends: libc6, libssl3 | libssl3t64, libfontconfig1, libfreetype6, libxkbcommon0, libgl1, libegl1, libqt6core6t64 | libqt6core6, libqt6gui6t64 | libqt6gui6, libqt6widgets6t64 | libqt6widgets6, libqt6dbus6t64 | libqt6dbus6, qt6-wayland
Recommends: unim-im-qt | ibus | fcitx5-frontend-qt6, libxkbcommon-x11-0, libxcursor1, libxi6, libxrandr2, pipewire-bin | pulseaudio-utils | alsa-utils
Provides: glasslet, glasslet-calc
Replaces: glasslet, glasslet-calc
Conflicts: glasslet, glasslet-calc
Maintainer: Seo Kihyun <from104@users.noreply.github.com>
Homepage: https://github.com/from104/glasslet
Description: $DESC_SHORT
EOF
    sed 's/^/ /' <<<"$DESC_LONG"
  } > "$root/DEBIAN/control"
  dpkg-deb --root-owner-group --build "$root" "$DIST/glasslet-suite_${VERSION}_${DEB_ARCH}.deb"
  rm -rf "$root"
}

build_rpm() {
  local top; top="$(mktemp -d)"
  stage "$top/root"
  install -Dm644 /dev/null "$top/root/usr/share/glasslet/package" && echo rpm > "$top/root/usr/share/glasslet/package"
  mkdir -p "$top/SPECS"
  cat > "$top/SPECS/glasslet-suite.spec" <<EOF
Name: glasslet-suite
Version: $VERSION
Release: 1
Summary: $DESC_SHORT
License: MIT
URL: https://github.com/from104/glasslet
Requires: openssl-libs, fontconfig, freetype, libxkbcommon, mesa-libGL, mesa-libEGL, qt6-qtbase, qt6-qtbase-gui, qt6-qtwayland
AutoReqProv: no
# No /usr/lib/.build-id links: they would clash with other packages' ids.
%define _build_id_links none
# Glasslet 0.2 was the calculator alone, under the name glasslet.
Provides: glasslet = %{version}-%{release}
Obsoletes: glasslet < 0.3
Provides: glasslet-calc = %{version}-%{release}
Obsoletes: glasslet-calc < 0.3.1
%description
$DESC_LONG
%install
cp -a $top/root/. %{buildroot}/
%files
/usr/bin/glasslet
/usr/bin/glasslet-calc
/usr/bin/glasslet-memo
/usr/bin/glasslet-clock
/usr/bin/glasslet-day
/usr/bin/glasslet-todo
/usr/bin/glasslet-cli
/usr/share/applications/io.github.from104.glasslet.*.desktop
/usr/share/metainfo/io.github.from104.glasslet.*.metainfo.xml
/usr/share/icons/hicolor/*/apps/io.github.from104.glasslet.*
/usr/share/doc/glasslet-suite
/usr/share/glasslet/package
EOF
  rpmbuild --define "_topdir $top" --define "_rpmdir $DIST" --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" -bb "$top/SPECS/glasslet-suite.spec"
  rm -rf "$top"
}

build_flatpak() {
  local work id=io.github.from104.glasslet; work="$(mktemp -d)"
  (cd "$PKG/flatpak" && flatpak-builder --user --force-clean --state-dir="$work/state" --repo="$work/repo" "$work/build" "$id.yml" \
    && flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
         "$work/repo" "$DIST/GlassletSuite-${VERSION}-${ARCH}.flatpak" "$id")
  rm -rf "$work"
}

# On Windows, after `cargo build --release`.
build_msi() {
  # A clean Windows has no VC++ runtime (.cargo/config.toml links it in).
  if grep -alis 'vcruntime140' target/release/glasslet-*.exe; then
    echo "these programs need VCRUNTIME140.dll: build them with crt-static" >&2
    return 1
  fi
  local root="$ROOT"
  # Git Bash paths (/c/…) mean nothing to wix.exe.
  command -v cygpath >/dev/null && root="$(cygpath -w "$ROOT")"
  (cd "$ROOT" && wix build -arch x64 -ext WixToolset.UI.wixext -d Version="$VERSION" -d Root="$root" \
    -o "$root\\dist\\GlassletSuite-${VERSION}-x86_64.msi" "$root\\packaging\\windows\\glasslet-suite.wxs")
}

# The checksums the update check verifies a download with.
build_sums() {
  (cd "$DIST" && shopt -s nullglob && files=(*.deb *.rpm *.flatpak *.msi *.apk) && rm -f SHA256SUMS \
    && sha256sum -- "${files[@]}" > SHA256SUMS)
  cat "$DIST/SHA256SUMS"
}

targets=("$@")
[ ${#targets[@]} -eq 0 ] && targets=(deb)
[ "${targets[0]}" = all ] && targets=(deb rpm flatpak sums)
for t in "${targets[@]}"; do
  echo "== $t"
  "build_$t"
done
ls -la "$DIST"
