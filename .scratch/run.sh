#!/usr/bin/env bash
# #3172: did every test run in the three ways? By the test binary's own result line, and by name. The same file three ways, twice each, one after the other, nothing else on the runner:
# A one server for the file, four at a time, as now. B one server for the file, one test at a time. C a server for each test, four at a time.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; uname -sm
python3 - <<'PY' || exit 1
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
a = "const SAID_FROM: Wait = Wait::from_secs(10);"; assert s.count(a) == 1
open(p, "w").write(s.replace(a, "const SAID_FROM: Wait = Wait::from_millis(15);"))
PY
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
exe=$PWD/$(sed -n 's/.*(\(.*\)).*/\1/p' /tmp/build.log | grep '/it-' | tail -1); [ -x "$exe" ] || { echo "no binary: $exe"; exit 1; }
unset KNOBAS_TEST_DB_URL; cd crates/knobas-sync || exit 1
"$exe" marked_pages --list 2>/dev/null | sed -n 's/: test$//p' > /tmp/tests; echo "$(wc -l < /tmp/tests) tests"
now() { python3 -c 'import time; print(int(time.time()*1000))'; }
one() { l=$(mktemp /tmp/one.XXXXXX); "$0" --exact "$1" > "$l" 2>&1 || echo "RED $1" >> "$l"; }
bad=0
for n in 1 2; do for way in A B C; do
  rm -f /tmp/one.* /tmp/all.log; t=$(now)
  case $way in
    A) RUST_TEST_THREADS=4 "$exe" marked_pages > /tmp/all.log 2>&1 || echo "RED the file" >> /tmp/all.log ;;
    B) RUST_TEST_THREADS=1 "$exe" marked_pages > /tmp/all.log 2>&1 || echo "RED the file" >> /tmp/all.log ;;
    C) xargs -P 4 -I{} bash -c 'l=$(mktemp /tmp/one.XXXXXX); "$0" --exact "$1" > "$l" 2>&1 || echo "RED $1" >> "$l"' "$exe" {} < /tmp/tests; cat /tmp/one.* > /tmp/all.log ;;
  esac
  ms=$(( $(now) - t ))
  echo "-- $way, time $n: $ms ms"
  python3 - "$way" <<'PY' || bad=1
import re, sys
log = open("/tmp/all.log", errors="replace").read(); names = open("/tmp/tests").read().split()
results = re.findall(r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored", log, re.M)
passed, failed, ignored = (sum(int(r[k]) for r in results) for k in (1, 2, 3))
started = [n for n in names if re.search(r"^test " + re.escape(n) + r"( - .*)? \.\.\. ", log, re.M)]
whole = [n for n in names if re.search(r"^test " + re.escape(n) + r" \.\.\. ok$", log, re.M)]
print(f"   {len(results)} result lines: {passed} passed, {failed} failed, {ignored} ignored, of {len(names)} tests; named as run {len(started)}; with 'ok' on the same line {len(whole)}")
for n in names:
    if n not in whole:
        at = re.search(r"^test " + re.escape(n) + r".*\n?.*", log, re.M)
        print("   cut:", (at[0] if at else "NOT NAMED AT ALL " + n).replace("\n", " // ")[:230])
sys.exit(0 if (passed, failed, ignored, len(started)) == (len(names), 0, 0, len(names)) else 1)
PY
  grep -E '^RED|panicked|^Pages' /tmp/all.log | cut -c1-200
done; done
echo "== bad $bad"; exit $bad
