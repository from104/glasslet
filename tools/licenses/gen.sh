#!/bin/sh
# Make THIRD-PARTY-LICENSES.txt: the Rust crates of the desktop workspace and
# of each Android app (cargo-about, about.toml), plus the fonts, icons and data
# in tools/licenses/merge.py. Run after changing a dependency.
#   cargo install --locked cargo-about --features cli
set -e
cd "$(dirname "$0")/../.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo about generate --format json --locked -c about.toml > "$tmp/desktop.json"
for app in calc memo day todo clock; do
    (cd "mobile/$app/rust" && cargo about generate --format json --locked -c ../../../about.toml) > "$tmp/$app.json"
done
python3 tools/licenses/merge.py THIRD-PARTY-LICENSES.txt "$tmp"/*.json
