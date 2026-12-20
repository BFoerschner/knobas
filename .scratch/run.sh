#!/usr/bin/env bash
# #3195: knobas-sync whole, and the app's tests that hold or refresh a source.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
first() { cargo test --no-run "$@" > /tmp/build.log 2>&1 && return 0; echo "BUILD FAILED: $*"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
first -p knobas-sync
just wasm-fixture > /tmp/fixture.log 2>&1 & fixture=$!
first -p knobas-app
wait $fixture || { echo "FIXTURE FAILED"; cat /tmp/fixture.log; exit 1; }
run() { echo "== $*"; "$@" > /tmp/t.log 2>&1; local c=$?; grep -E '^test result|FAILED' /tmp/t.log; if [ $c -ne 0 ]; then red=1; grep -A40 '^---- ' /tmp/t.log | head -300; fi; echo "exit $c"; }
run cargo test --no-fail-fast -p knobas-sync
run cargo test --no-fail-fast -p knobas-app --test it -- adapter_to_mirror refresh external_sink_notes external_yard external_kept ipc::
exit $red
