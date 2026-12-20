#!/usr/bin/env bash
# #3231: knobas-sync and knobas-app whole, the two crates whose tests run from the stored position.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/w.log 2>&1 || { tail -40 /tmp/w.log; exit 1; }
cargo test --no-run -p knobas-sync -p knobas-app > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
red=0
for c in knobas-sync knobas-app; do
  cargo test --no-fail-fast -p $c > /tmp/t.log 2>&1; code=$?
  echo "== $c: exit $code"; grep -E '^test result: .* [1-9][0-9]* passed|FAILED|not_stored|too_large|nul_|ceiling|refused_tombstone|cannot_hold|entry_not|whose_only_item' /tmp/t.log
  [ $code -eq 0 ] || { red=1; grep -A40 '^---- ' /tmp/t.log | head -300; }
done
exit $red
