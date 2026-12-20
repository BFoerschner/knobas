#!/usr/bin/env bash
# #3118: knobas-search whole, the app's search tests, and the buffers of the new look in every state.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
first() { # build and stop here if it fails, so that the machine goes back at once
  cargo test --no-run "$@" > /tmp/build.log 2>&1 && return 0
  echo "BUILD FAILED: $*"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1
}
first -p knobas-search
# The fixture has a target folder of its own, so it and the app build side by side.
just wasm-fixture > /tmp/fixture.log 2>&1 & fixture=$!
first -p knobas-app
wait $fixture || { echo "FIXTURE FAILED"; cat /tmp/fixture.log; exit 1; }
run() { echo "== $*"; "$@" > /tmp/t.log 2>&1; local c=$?; grep -E '^test result|FAILED' /tmp/t.log; if [ $c -ne 0 ]; then red=1; grep -A40 '^---- ' /tmp/t.log | head -300; fi; echo "exit $c"; }
run cargo test --no-fail-fast -p knobas-search
run cargo test --no-fail-fast -p knobas-app --test it -- search_ipc:: ticket_views external_code_host everything_fixture
echo "== the buffers, by state and plan"
cargo test -p knobas-search --test it -- --nocapture coverage_looks::a_live_item_behind 2>&1 | grep -E 'buffers of|^test '
exit $red
