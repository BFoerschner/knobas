#!/usr/bin/env bash
# #2954: knobas-app whole, the crate beside the host's own whose tests share the compiled components.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/w.log 2>&1 & fixture=$!
cargo test --no-run -p knobas-app > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
wait $fixture || { echo "FIXTURE FAILED"; tail -40 /tmp/w.log; exit 1; }
cargo test --no-fail-fast -p knobas-app > /tmp/t.log 2>&1; code=$?
grep -E '^test result: .* [1-9][0-9]* passed|FAILED' /tmp/t.log; echo "knobas-app: exit $code"
[ $code -eq 0 ] || grep -A40 '^---- ' /tmp/t.log | head -300
exit $code
