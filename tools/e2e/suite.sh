#!/bin/bash
# tools/e2e/suite.sh NEW OLD OUT [lane...]
# The release check: the very packages to publish, on Docker (Linux), emulators
# (Android) and a wintest machine (Windows). Lanes run one after another, for a
# busy host makes keys and frames late. docs/REAL-DEVICE-TEST.md has the list.
#   NEW, OLD   folders with *.deb *.rpm *.flatpak *.msi and calc.apk ... todo.apk
#              (OLD: the last release, for the upgrade checks)
#   lane       upgrade deb-ko deb-en rpm-sway rpm-kwin flatpak phone tablet windows desktop
# A lane that fails runs once more. Only then passing is FLAKY, not PASS.
set -u
here=$(cd "$(dirname "$0")" && pwd)
new=$(realpath "$1") old=$(realpath "$2") out=$(realpath -m "$3"); shift 3
lanes=${*:-upgrade deb-ko deb-en rpm-sway rpm-kwin flatpak phone tablet windows desktop}
export PATH=$PATH:$HOME/Android/Sdk/platform-tools
vm=glasslet-suite
mkdir -p "$out"
one() { set -- "$1"/*."$2"; [ -e "$1" ] && echo "$1" || { echo "no $2 package" >&2; return 1; }; }

upgrade() {
  docker run --rm -v "$old:/old:ro" -v "$new:/new:ro" glasslet-e2e:ubuntu sh -ec '
    apt-get update -qq; apt-get install -y -qq /old/*.deb >/dev/null; dpkg -s glasslet-suite | grep ^Version
    apt-get install -y -qq /new/*.deb >/dev/null; dpkg -s glasslet-suite | grep ^Version
    glasslet-cli --version; glasslet-cli calc "12*3" | grep 36
    apt-get remove -y -qq glasslet-suite >/dev/null; hash -r; ! command -v glasslet-cli' &&
  docker run --rm -v "$old:/old:ro" -v "$new:/new:ro" glasslet-e2e:fedora sh -ec '
    dnf -y -q install /old/*.rpm >/dev/null; rpm -q glasslet-suite
    dnf -y -q install /new/*.rpm >/dev/null; rpm -q glasslet-suite
    glasslet-cli --version; glasslet-cli calc "12*3" | grep 36
    dnf -y -q remove glasslet-suite >/dev/null; hash -r; ! command -v glasslet-cli'
}
flatpak_lane() {
  [ -d "$1/repo" ] || { ostree --repo="$1/repo" init --mode=archive-z2 && flatpak build-import-bundle "$1/repo" "$(one "$new" flatpak)"; } || return 1
  "$here/linux/flatpak.sh" "$1"
}
lane() {
  case $1 in
    upgrade) upgrade ;;
    deb-ko) E2E_LANG=ko_KR.UTF-8 E2E_LANGUAGE=ko "$here/linux/run.sh" ubuntu "$(one "$new" deb)" "$2" ;;
    deb-en) "$here/linux/run.sh" ubuntu "$(one "$new" deb)" "$2" ;;
    rpm-sway) COMPOSITOR=sway "$here/linux/run.sh" fedora "$(one "$new" rpm)" "$2" ;;
    rpm-kwin) COMPOSITOR=kwin "$here/linux/run.sh" fedora "$(one "$new" rpm)" "$2" ;;
    flatpak) flatpak_lane "$2" ;;
    phone) python3 "$here/android/suite.py" "${AVD_PHONE:-glasslet35}" 5560 "$old" "$new" "$2" ;;
    tablet) python3 "$here/android/suite.py" "${AVD_TABLET:-qcalc35tab}" 5562 "$old" "$new" "$2" ;;
    windows) wintest reset -n $vm >/dev/null; wintest up -n $vm && E2E_VM=wintest-$vm E2E_USER=tester python3 "$here/windows/e2e-win.py" "$(one "$new" msi)" "$2"
             s=$?; wintest down -n $vm; return $s ;;
    desktop) python3 "$here/windows/desktop.py" $vm "$(one "$old" msi)" "$(one "$new" msi)" "$2" ;;
    *) echo "unknown lane $1" >&2; return 2 ;;
  esac
}
(cd "$new" && sha256sum -- *.*) >"$out/SHA256SUMS"
bad=0
for l in $lanes; do
  state=FAIL t=$SECONDS
  for try in 1 2; do
    d=$out/$l-$try; mkdir -p "$d"
    if lane "$l" "$d" >"$d/log.txt" 2>&1; then [ $try = 1 ] && state=PASS || state=FLAKY; break; fi
  done
  [ $state = FAIL ] && bad=1
  printf '%s\t%s\t%ss\t%s\n' "$l" "$state" $((SECONDS - t)) "$(grep -hE '(^|	)FAIL' "$out/$l-1/log.txt" | sort -u | head -3 | tr '\t\n' '  ' | cut -c1-240)" | tee -a "$out/summary.tsv"
done
exit $bad
