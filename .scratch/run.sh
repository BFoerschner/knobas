#!/usr/bin/env bash
# #3118 changes what a search asks, so it owes the live runs: forgejo, started and seeded here and gone with the runner.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 KNOBAS_LIVE_TARGET=local
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
clean() { sed -E 's/[0-9a-f]{32,}/[hex]/g; s/([Tt]oken|password|PASSWORD)[=: ]+[^ ]+/\1 [redacted]/g'; }
just wasm-fixture || exit 1
cargo test --no-run -p knobas-source-gitea -p knobas-app > /tmp/build.log 2>&1 || { tail -60 /tmp/build.log; exit 1; }
just gitea-live forgejo > /tmp/live.log 2>&1
code=$?
grep -E '^test |^test result|^live:|^ *Running' /tmp/live.log | clean
echo "EXIT forgejo $code"
if [ $code -ne 0 ]; then tail -80 /tmp/live.log | clean; fi
exit $code
