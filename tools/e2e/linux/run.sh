#!/bin/sh
# tools/e2e/linux/run.sh ubuntu|fedora PACKAGE OUT [app...]
# Installs the deb or rpm in a fresh container made from Dockerfile.<distro>,
# then drives the apps (inside.sh, e2e.py). OUT gets results.tsv, shots, logs.
# The container gets no host bus, runtime dir, display or network after install.
set -e
here=$(cd "$(dirname "$0")" && pwd)
distro=$1 pkg=$(realpath "$2") out=$(realpath -m "$3"); shift 3
mkdir -p "$out/logs"
docker image inspect glasslet-e2e:$distro >/dev/null 2>&1 ||
  docker build -q -t glasslet-e2e:$distro -f "$here/Dockerfile.$distro" "$here"
case $distro in
  ubuntu) install="apt-get update -qq && apt-get install -y -qq '/pkg/$(basename "$pkg")'" ;;
  fedora) install="dnf -y -q install '/pkg/$(basename "$pkg")'" ;;
  *) echo "usage: run.sh ubuntu|fedora PACKAGE OUT [app...]" >&2; exit 2 ;;
esac
comp=sway; [ "$distro" = fedora ] && comp=${COMPOSITOR:-kwin}
# E2E_BIN=dir: run these binaries instead of the installed ones (the package
# still brings the libraries), for a quick check of a fix before packaging.
extra=""; [ -n "${E2E_BIN:-}" ] && extra="-v $(realpath "$E2E_BIN"):/bin-test:ro -e GLASSLET_BIN=/bin-test"
cid=$(docker create $extra -v "$(dirname "$pkg")":/pkg:ro -v "$here/..":/e2e:ro -v "$here/../../vp":/vp:ro -v "$out":/out \
  -e COMPOSITOR=$comp -e GLASSLET_DEBUG_KEYS=${GLASSLET_DEBUG_KEYS:-} -e LANG=${E2E_LANG:-C.UTF-8} -e LANGUAGE=${E2E_LANGUAGE:-} -e E2E_DEBUG=${E2E_DEBUG:-} glasslet-e2e:$distro sleep infinity)
trap 'docker rm -f $cid >/dev/null' EXIT
docker start $cid >/dev/null
docker exec $cid sh -c "$install" >"$out/logs/install.log" 2>&1
docker exec $cid sh -c 'dpkg -s glasslet-suite 2>/dev/null | grep -E "^(Version|Depends)" || rpm -q glasslet-suite' >>"$out/logs/install.log"
docker network disconnect bridge $cid 2>/dev/null || true
docker exec $cid chown -R 1000 /out
docker exec -u 1000 $cid sh /e2e/linux/inside.sh /out "$@" || status=$?
exit ${status:-0}
