#!/usr/bin/env bash
# #3249: knobas-sync and knobas-app whole, the two crates whose tests run from the stored position.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/w.log 2>&1 || { tail -40 /tmp/w.log; exit 1; }
cargo test --no-run -p knobas-sync -p knobas-app > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
red=0
for c in knobas-sync knobas-app; do
  cargo test --no-fail-fast -p $c > /tmp/t.log 2>&1; code=$?
  echo "== $c: exit $code"; grep -E '^test result: .* [1-9][0-9]* passed|FAILED|never_handed|added_again|handed_since|second_run|left_out' /tmp/t.log
  [ $code -eq 0 ] || { red=1; grep -A40 '^---- ' /tmp/t.log | head -300; }
done
exit $red
