#!/usr/bin/env bash
# #3191: the tests of the pass three times, then on the product of main, where the three new ones that ask for a pass made again have to be red. The other two hold the mutants' lines and are green there.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; return 1; }; }
build || exit 1
bad=0
for n in 1 2 3; do
  cargo test -p knobas-sync --test it -- marked_pages expired_rows expiry > /tmp/o.log 2>&1 || bad=1
  echo "== time $n"; grep -E '^test .* FAILED|^test result|^test_util: attempt' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log
done
git fetch -q --depth=1 origin 9aca4d5ad19731d17b269c360a6fbb2b32c96ba6 && git checkout -q FETCH_HEAD -- crates/knobas-sync/src && build || exit 1
cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1
echo "== on the product of main"; grep -E '^test .* FAILED|^test result|panicked|^  left|^ right' /tmp/o.log | cut -c1-200
for t in a_pass_whose_connection_broke_is_made_again a_pass_that_always_breaks_is_made_three_times a_holder_the_broken_pass_could_not_see_is_waited_for; do grep -q "^test marked_pages::$t ... FAILED" /tmp/o.log || { echo "-- NOT RED: $t"; bad=1; }; done
[ "$(grep -c '^test .* FAILED$' /tmp/o.log)" = 3 ] || { echo "-- others are red too"; bad=1; }
echo "== bad $bad"; exit $bad
