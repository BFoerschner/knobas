#!/usr/bin/env bash
# #3172: what the wait for other databases' writers adds to a whole `just test`, and whom it waits for. New, old, new, old on one runner that does nothing else.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; new=$(git rev-parse HEAD)
git fetch -q --depth=1 origin 11ab4a6a56c627674d95b4466ccf81deedc456e9 || exit 1; old=$(git rev-parse FETCH_HEAD)
cat > /tmp/log.py <<'PY'
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
def r(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)
r("const SAID_FROM: Wait = Wait::from_secs(10);", "const SAID_FROM: Wait = Wait::from_millis(0);")
r("    let _ = std::io::stderr().write_all(", """    std::fs::OpenOptions::new().create(true).append(true).open("/tmp/waits.log").unwrap()
        .write_all(format!("{what} | {test}\\n").as_bytes()).unwrap();
    let _ = std::io::stderr().write_all(""")
open(p, "w").write(s)
PY
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
red=0
for which in new old new old; do
  git checkout -q "${!which}" -- crates/knobas-sync; rm -f /tmp/waits.log
  [ $which = old ] || python3 /tmp/log.py || exit 1
  echo "== $which"; just test > /tmp/t.log 2>&1 || { red=1; echo "-- red"; }
  grep -E '^test: |^error|FAILED|panicked' /tmp/t.log | cut -c1-260 | head -40
  grep -A14 'slowest binaries' /tmp/t.log | cut -c1-160
  [ -f /tmp/waits.log ] || continue
  grep '^waited' /tmp/waits.log | awk '{n++; t+=$2; if ($2>m) m=$2; if ($2>=10000) l++} END {print "waits " n ", together " t " ms, longest " m " ms, of 10 s and more " l+0}'
  echo "setups over again: $(grep -c '^set up' /tmp/waits.log)"; grep '^set up' /tmp/waits.log
  echo "-- the ten longest"; grep '^waited' /tmp/waits.log | sort -k2 -n -r | head -10 | cut -c1-330
  echo "-- whose writers, by how many waits met one at last"; grep -oE '"(knobas_[a-z_]+|postgres|template1)' /tmp/waits.log | sort | uniq -c | sort -rn | head -50
done
echo "== red $red"; exit $red
