#!/usr/bin/env bash
# #3172: the whole crate ten times on one runner, every time green. Ends red if one isn't.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; exit 1; }
grep Executable /tmp/build.log
red=0; green=0
for n in $(seq 10); do
  if cargo test -p knobas-sync > /tmp/o.log 2>&1; then green=$((green+1)); else red=$((red+1)); fi
  echo "-- time $n: $(grep '^test result' /tmp/o.log | sed 's/; 0 measured.*//' | tr '\n' ' ')"
  echo "   starts tried again: $(grep -c '^test_util: attempt .* at a server of its own failed' /tmp/o.log)"
  grep -E '^test .* FAILED' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log
done
echo "== green $green times of 10, red $red"; [ "$green" = 10 ]
