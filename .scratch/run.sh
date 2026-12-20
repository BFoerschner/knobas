#!/usr/bin/env bash
# #3172: what holds the new tests apart, and what it costs. The same file three ways, five times each, one after the other, nothing else on the runner:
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
for n in 1 2 3 4 5; do for way in A B C; do
  rm -f /tmp/one.* /tmp/all.log; t=$(now)
  case $way in
    A) RUST_TEST_THREADS=4 "$exe" marked_pages > /tmp/all.log 2>&1 || echo "RED the file" >> /tmp/all.log ;;
    B) RUST_TEST_THREADS=1 "$exe" marked_pages > /tmp/all.log 2>&1 || echo "RED the file" >> /tmp/all.log ;;
    C) xargs -P 4 -I{} bash -c 'l=$(mktemp /tmp/one.XXXXXX); "$0" --exact "$1" > "$l" 2>&1 || echo "RED $1" >> "$l"' "$exe" {} < /tmp/tests; cat /tmp/one.* > /tmp/all.log ;;
  esac
  ms=$(( $(now) - t ))
  echo "-- $way, time $n: $ms ms, passed $(grep -c '^test marked_pages.* ok$' /tmp/all.log), red $(grep -c '^RED' /tmp/all.log), setups over again but for the forced one $(grep 'set up in' /tmp/all.log | grep -vc somebody_older_came), waits of 15 ms and more $(grep -c 'waited' /tmp/all.log), longest $(grep -oE 'waited [0-9]+' /tmp/all.log | awk '{if($2>m)m=$2} END {print m+0}') ms"
  grep -E '^RED|panicked|^Pages' /tmp/all.log | cut -c1-200
done; done
