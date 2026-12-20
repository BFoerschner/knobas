#!/usr/bin/env bash
# #3118: knobas-search whole, the app's search tests, and the buffers of the new look in every state.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
just wasm-fixture || { echo "FIXTURE FAILED"; exit 1; }
cargo test --no-run -p knobas-search -p knobas-app > /tmp/build.log 2>&1 || { grep -A14 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
run() { echo "== $*"; "$@" > /tmp/t.log 2>&1; local c=$?; grep -E '^test result|FAILED' /tmp/t.log; if [ $c -ne 0 ]; then red=1; grep -A40 '^---- ' /tmp/t.log | head -300; fi; echo "exit $c"; }
run cargo test --no-fail-fast -p knobas-search
run cargo test --no-fail-fast -p knobas-app --test it -- search_ipc:: ticket_views external_code_host everything_fixture
echo "== the buffers, by state and plan"
cargo test -p knobas-search --test it -- --nocapture coverage_looks::a_live_item_behind 2>&1 | grep -E 'buffers of|^test '
exit $red
