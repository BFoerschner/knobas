#!/usr/bin/env bash
# #3172: the new tests by themselves, five times. Ends red if one time isn't green.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
red=0
for n in $(seq 5); do
  cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1 || red=$((red+1))
  grep -E '^error|^test .*marked_pages|^test result' /tmp/o.log; grep -A12 -E '^---- ' /tmp/o.log | cut -c1-600
done
echo "== red $red times of 5"; [ "$red" = 0 ]
