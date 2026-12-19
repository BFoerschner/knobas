#!/bin/bash
# #2966 part 2: the core, source and sync tests beside the change
unset RUSTUP_TOOLCHAIN; red=0
# Each part has its own limit: a part that hangs costs minutes, and the next one still runs.
part() { local min=$1; echo "== $2 $(date -u +%T)"; shift 2; timeout -k 30 "${min}m" "$@" 2>&1; local e=$?; echo "exit $e"; [ $e = 0 ] || red=1; }
part 20 "knobas-source, lib" cargo test --no-fail-fast -p knobas-source --lib
part 25 "knobas-core, the queue" cargo test --no-fail-fast -p knobas-core --test it -- write_queue::
part 15 "knobas-core, lib queue" cargo test --no-fail-fast -p knobas-core --lib -- write_queue::
part 25 "knobas-sync, the queue" cargo test --no-fail-fast -p knobas-sync --test it -- write_queue::
echo "DONE red=$red"; exit $red
