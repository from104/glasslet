#!/bin/sh
# deny.sh: cargo-deny (deny.toml) over the desktop workspace and each Android
# app's own workspace. Reads the lock files only; nothing is built.
root=$(cd "$(dirname "$0")/.." && pwd)
fail=0
for m in Cargo.toml mobile/calc/rust/Cargo.toml mobile/clock/rust/Cargo.toml \
  mobile/day/rust/Cargo.toml mobile/memo/rust/Cargo.toml mobile/shared/rust/Cargo.toml \
  mobile/todo/rust/Cargo.toml; do
  echo ">> $m" >&2
  cargo deny --locked --manifest-path "$root/$m" --config "$root/deny.toml" check || fail=1
done
exit $fail
