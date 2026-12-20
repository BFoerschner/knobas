#!/usr/bin/env bash
# #3145's opening commit: the host's, the SDK's and the fixture's tests whole, and the app's install tests.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
just wasm-fixture || { echo "FIXTURE FAILED"; exit 1; }
cargo test --no-run -p knobas-wasm-host -p knobas-adapter-sdk -p knobas-wasm-fixture -p knobas-app > /tmp/build.log 2>&1 || { cat /tmp/build.log; exit 1; }
run() { echo "== $*"; "$@" > /tmp/t.log 2>&1; local c=$?; grep -E '^test result|FAILED|panicked' /tmp/t.log; if [ $c -ne 0 ]; then red=1; grep -A30 '^---- ' /tmp/t.log | head -200; fi; echo "exit $c"; }
run cargo test --no-fail-fast -p knobas-wasm-host -p knobas-adapter-sdk -p knobas-wasm-fixture
run cargo test --no-fail-fast -p knobas-app --test it -- external_adapter
exit $red
