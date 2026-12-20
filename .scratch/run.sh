#!/usr/bin/env bash
# #3208: the tests of the brought-in items and the sweep three times, then on round 27's module, where three have to be red.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format="%H %P %s"
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE "^ *(Compiling|Downloading|Downloaded) " /tmp/build.log | head -100; return 1; }; }
its() { cargo test -p knobas-sync --test it -- brought_in sweep > /tmp/o.log 2>&1; }
bad=0
build || exit 1
for n in 1 2 3; do its || bad=1; echo "== time $n"; grep -E '^test .* FAILED|^test result' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log; done
B=91adbf9642dba6754e506d17fc6b41b8f0192200
git cat-file -e $B 2>/dev/null || git fetch -q --depth=1 origin $B
git checkout -q $B -- crates/knobas-sync/src/brought_in.rs && build || exit 1
its; echo "== on round 27's module"; grep -E '^test .* FAILED|^test result|panicked' /tmp/o.log | cut -c1-200
for t in a_week_old_item_no_run_got_to_is_asked_by_the_next_run an_item_behind_a_failed_read_is_not_forgotten_by_its_age a_week_old_item_a_delete_held_is_asked_for_again; do grep -q "::$t ... FAILED" /tmp/o.log || { echo "-- NOT RED: $t"; bad=1; }; done
[ "$(grep -c '^test .* FAILED$' /tmp/o.log)" = 3 ] || { echo "-- others are red too"; bad=1; }
echo "== bad $bad"; exit $bad
