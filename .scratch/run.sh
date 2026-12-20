#!/usr/bin/env bash
# #3172: does it build, the new tests once, and what a failing one prints. Ends red if it doesn't build, a test is red or the print is missing.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1; code=$?
grep -E '^warning|^test .*marked_pages|^test result|panicked|^  left|^ right|^OPEN' /tmp/o.log | cut -c1-260
echo "== exit $code"
echo "== a test made to fail, for its print"
python3 - <<'PY'
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
a = '    assert!(cut.marked == cut.all && cut.known == 0, "{cut:?}");\n'
assert s.count(a) == 1
open(p, "w").write(s.replace(a, a + '    let open = open_run(&f).await;\n    tokio::time::sleep(Wait::from_millis(100)).await;\n    assert!(cut.all == 0, "made to fail");\n    drop(open);\n'))
PY
cargo test -p knobas-sync --test it -- --exact marked_pages::a_count_the_planner_has_wrong_is_put_right > /tmp/f.log 2>&1
grep -E '^error|^test result|panicked|made to fail|^OPEN' /tmp/f.log | cut -c1-260
grep -q '^OPEN the rows of sync.item: 400 written by' /tmp/f.log && grep -q '^OPEN .*open:' /tmp/f.log || { echo "== THE PRINT IS MISSING"; code=1; }
exit $code
