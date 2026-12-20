#!/usr/bin/env bash
# #3145: the crates the change touches, whole, and the app's tests of external adapters.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
just wasm-fixture || { echo "FIXTURE FAILED"; exit 1; }
P="-p knobas-source -p knobas-sync -p knobas-wasm-host -p knobas-adapter-sdk -p knobas-wasm-fixture"
cargo test --no-run $P -p knobas-app > /tmp/build.log 2>&1 || { grep -A14 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
run() { echo "== $*"; "$@" > /tmp/t.log 2>&1; local c=$?; grep -E '^test result|FAILED' /tmp/t.log; if [ $c -ne 0 ]; then red=1; grep -A30 '^---- ' /tmp/t.log | head -250; fi; echo "exit $c"; }
run cargo test --no-fail-fast $P
run cargo test --no-fail-fast -p knobas-app --test it -- external_ ipc:: adapter_to_mirror
exit $red
