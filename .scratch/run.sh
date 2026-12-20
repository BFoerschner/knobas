#!/usr/bin/env bash
# #3195 after its rebase: the app tests of a refused cursor, then clippy on its final head.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/fixture.log 2>&1 & fixture=$!
cargo test --no-run -p knobas-app --test it > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -200; exit 1; }
wait $fixture || { echo "FIXTURE FAILED"; cat /tmp/fixture.log; exit 1; }
notes() { cargo test --no-fail-fast -p knobas-app --test it -- external_sink_notes; }
notes > /tmp/b.log 2>&1; code=$?
grep -E '^test ' /tmp/b.log; echo "unchanged: exit $code"
[ $code -eq 0 ] || { grep -A30 '^---- ' /tmp/b.log | head -150; exit 1; }
cargo fmt --all --check || exit 1
just clippy > /tmp/c.log 2>&1; code=$?; echo "clippy: exit $code"; [ $code -eq 0 ] || cat /tmp/c.log
exit $code
