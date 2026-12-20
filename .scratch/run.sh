#!/usr/bin/env bash
# #3172: the new tests eighty times on one runner. Every failure with its name and what it saw. Ends red if one time isn't green.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cargo test -p knobas-sync --test it --no-run 2>&1 | grep -E '^error|Executable'; [ "${PIPESTATUS[0]}" = 0 ] || { echo "== does not build"; exit 1; }
red=0; : > /tmp/names
for n in $(seq 80); do
  if cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1; then continue; fi
  red=$((red+1)); echo "-- time $n: $(grep '^test result' /tmp/o.log | cut -c1-60)"
  grep -E '^test .* FAILED' /tmp/o.log | tee -a /tmp/names
  grep -E 'panicked|Pages \{|^ +left|^ +right|cleared them|never|is over' /tmp/o.log | cut -c1-240
done
echo "== each by itself, on a quiet server"
for t in $(cargo test -p knobas-sync --test it -- marked_pages --list 2>/dev/null | sed -n 's/: test$//p'); do
  cargo test -p knobas-sync --test it -- --exact "$t" > /tmp/o.log 2>&1 || { red=$((red+1)); echo "-- alone"; grep -E '^test .* FAILED' /tmp/o.log | tee -a /tmp/names; grep -E 'panicked|Pages \{|^ +left|^ +right|never|is over' /tmp/o.log | cut -c1-240; }
done
echo "== by test"; sort /tmp/names | uniq -c | sort -rn
echo "== red $red times of 80"; [ "$red" = 0 ]
