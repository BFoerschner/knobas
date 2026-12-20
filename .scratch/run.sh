#!/usr/bin/env bash
# #3235: does a source removed with its items kept lose items the reader chose to keep? Red means yes.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/w.log 2>&1 || { tail -40 /tmp/w.log; exit 1; }
cargo test --no-run -p knobas-app --test it > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -200; exit 1; }
cargo test --no-fail-fast -p knobas-app --test it -- external_yard:: > /tmp/t.log 2>&1; code=$?
grep -E '^test ' /tmp/t.log; grep -A14 panicked /tmp/t.log | cut -c1-250 | head -40; echo "exit $code"
exit $code
