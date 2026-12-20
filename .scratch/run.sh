#!/usr/bin/env bash
# #3145's opening commit: format, the interface gates, the docs checks and clippy over the whole workspace.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
red=0
part() { local t=$SECONDS; echo "== $1"; shift; "$@" > /tmp/part.log 2>&1; local c=$?; if [ $c -ne 0 ]; then red=1; cat /tmp/part.log; else tail -3 /tmp/part.log; fi; echo "exit $c, $((SECONDS - t)) s"; }
git fetch -q --unshallow origin || true
git fetch -q --tags origin
part gates python3 -I scripts/interface-gates.py v3.4.0-rc19 HEAD
part "frozen copy" git diff --exit-code --no-index <(git ls-tree v3.4.0-rc19:crates/knobas-wasm-host/wit) <(git ls-tree HEAD:crates/knobas-adapter-sdk/wit-1.21.0)
part fmt cargo fmt --all --check
part docs just docs-check
part shell just shell
part clippy just clippy
exit $red
