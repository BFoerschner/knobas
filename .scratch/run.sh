#!/usr/bin/env bash
# #3127, test first: on the code as it is, a sync asked for while a run is being closed is handed that run.
# The test must fail on its assert_ne, three times out of three: the window is held open by the test, not by luck.
set -o pipefail
export CARGO_TERM_COLOR=never
T=a_sync_asked_for_while_a_run_is_closed_gets_a_run_of_its_own
red=0; ran=0
echo "== build"; cargo test -p knobas-sync --test scheduler_loop --no-run || { echo "NOT BUILT"; exit 1; }
for i in 1 2 3; do
  echo "== round $i (expected to fail on being handed the ended run)"
  cargo test -p knobas-sync --test scheduler_loop -- --exact "$T" --nocapture > /tmp/round.log 2>&1
  grep -E 'panicked|it was handed|left:|right:|^test |^test result' /tmp/round.log
  ran=$((ran + 1))
  grep -q 'it was handed the run that had read the source before it asked' /tmp/round.log && grep -q 'test result: FAILED. 0 passed; 1 failed' /tmp/round.log || { echo "NOT AS EXPECTED"; tail -40 /tmp/round.log; red=1; }
done
echo "== every other test of the file"
cargo test -p knobas-sync --test scheduler_loop -- --skip "$T" 2>&1 | grep -E 'FAILED|panicked|^test result'; code=$?
ran=$((ran + 1)); [ "$code" = 0 ] || red=1
[ "$ran" = 4 ] || red=1
echo "== $ran of 4 parts ran, all $([ "$red" = 0 ] && echo as expected || echo NOT AS EXPECTED)"; exit "$red"
