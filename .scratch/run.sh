#!/usr/bin/env bash
# #3172: the new tests twice, the forced second round by itself five times, and once with the fixed id put back, which has to be red.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
bad=0
for n in 1 2; do
  cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1 || bad=1
  echo "== the new tests, time $n"; grep -E '^warning|^test .* FAILED|^test result|^SAID' /tmp/o.log | cut -c1-200; sed -n '/^failures:$/,$p' /tmp/o.log
done
t=marked_pages::a_setup_that_somebody_older_came_into_is_done_over
for n in 1 2 3 4 5; do cargo test -p knobas-sync --test it -- --exact $t > /tmp/o.log 2>&1 || bad=1; echo "== the second round, time $n"; grep -E '^test result|^SAID|panicked' /tmp/o.log | cut -c1-200; done
python3 - <<'PY' || exit 1
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
i = s.index("    async fn writes(database")
a = "values ('open:' || gen_random_uuid(), 'run')"
j = s.index(a, i)
open(p, "w").write(s[:j] + "values ('open:elsewhere', 'run')" + s[j + len(a):])
PY
cargo test -p knobas-sync --test it -- --exact $t > /tmp/o.log 2>&1 && bad=1
echo "== with the fixed id, red expected"; grep -E '^error|^test result|duplicate key' /tmp/o.log | cut -c1-240 | head; grep -q 'duplicate key' /tmp/o.log || bad=1
echo "== bad $bad"; exit $bad
