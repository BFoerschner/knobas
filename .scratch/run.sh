#!/bin/bash
# #2966 part 2: the host's and the app's tests beside the change, over the built fixture
unset RUSTUP_TOOLCHAIN; red=0
# Each part has its own limit: a part that hangs costs minutes, and the next one still runs.
part() { local min=$1; echo "== $2 $(date -u +%T)"; shift 2; timeout -k 30 "${min}m" "$@" 2>&1; local e=$?; echo "exit $e"; [ $e = 0 ] || red=1; }
part 20 "wasm-fixture" just wasm-fixture
part 20 "knobas-wasm-host, lib" cargo test --no-fail-fast -p knobas-wasm-host --lib
part 25 "knobas-wasm-host, it" cargo test --no-fail-fast -p knobas-wasm-host --test it -- values_as_read:: adapter_check:: direct:: docs_contract:: host:: mirrors:: pages:: page_draws::
part 35 "knobas-app, it" cargo test --no-fail-fast -p knobas-app --test it -- page_forms:: page_recover_with_changes:: external_adapter_install::
echo "DONE red=$red"; exit $red
