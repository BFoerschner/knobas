#!/usr/bin/env bash
# #3205: knobas-sync whole.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
cargo test --no-run -p knobas-sync > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
cargo test --no-fail-fast -p knobas-sync > /tmp/t.log 2>&1; code=$?
grep -E '^test result|FAILED|^test brought_in::' /tmp/t.log; echo "exit $code"
[ $code -eq 0 ] || grep -A40 '^---- ' /tmp/t.log | head -300
exit $code
