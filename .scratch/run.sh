#!/usr/bin/env bash
# #3172: the new tests on the product as it was at 11ab4a6a5. The four of the ceiling have to fail, the case that is accepted and its controls have to show there.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
git fetch -q --depth=1 origin 11ab4a6a56c627674d95b4466ccf81deedc456e9 && git checkout -q FETCH_HEAD -- crates/knobas-sync/src || { echo "== no old product"; exit 1; }
grep -c FRUITLESS_AT_MOST crates/knobas-sync/src/expired_rows.rs
cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1
grep -E '^error|^test .*marked_pages|^test result|panicked|^  left|^ right' /tmp/o.log | cut -c1-220
echo "== what a failing test prints"; grep -E '^OPEN' /tmp/o.log | cut -c1-230 | head -30
bad=0
for t in the_vacuums_end_beside_a_writer_the_pass_cannot_see the_deletes_vacuums_end_beside_a_writer_the_pass_cannot_see vacuums_that_fail_end_beside_a_writer_the_pass_cannot_see the_deletes_vacuums_that_fail_end_too; do grep -q "^test marked_pages::$t ... FAILED" /tmp/o.log || { echo "-- NOT RED: $t"; bad=1; }; done
for t in marks_beside_a_writer_elsewhere a_writer_elsewhere_or_a_query_here_alone_holds_nothing_back; do grep -q "^test marked_pages::$t ... ok" /tmp/o.log || { echo "-- NOT GREEN: $t"; bad=1; }; done
echo "== bad $bad"; exit $bad
