#!/usr/bin/env bash
# #3172: where the new tests' time goes: for each its turn, its waits for other databases' writers and the rest. And the file as it was at 11ab4a6a5, on the same runner.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
git fetch -q --depth=1 origin 11ab4a6a56c627674d95b4466ccf81deedc456e9 || exit 1; old=$(git rev-parse FETCH_HEAD); new=$(git rev-parse HEAD)
cat > /tmp/clock.py <<'PY'
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
def r(a, b, n=1):
    global s
    assert s.count(a) == n or (n == 0 and s.count(a) > 0), (s.count(a), a)
    s = s.replace(a, b)
r("TURN.lock().await;", "{ let begun = std::time::Instant::now(); let turn = TURN.lock().await; clock(\"turn\", begun); turn };", 0)
r("        if open.is_empty() {\n            return;\n", "        if open.is_empty() {\n            clock(\"others\", begun);\n            return;\n")
r("        let seen = Seen::default();\n", "        clock(\"start\", std::time::Instant::now());\n        let seen = Seen::default();\n")
r("        self.watch.abort();\n", "        self.watch.abort();\n        clock(\"end\", std::time::Instant::now());\n")
s += """
fn clock(what: &str, begun: std::time::Instant) {
    use std::io::Write as _;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let name = std::thread::current().name().unwrap_or("-").to_owned();
    let line = format!("{what} {} {now} {name}\\n", begun.elapsed().as_millis());
    std::fs::OpenOptions::new().create(true).append(true).open("/tmp/clock.log").unwrap().write_all(line.as_bytes()).unwrap();
}
"""
open(p, "w").write(s)
PY
python3 /tmp/clock.py || exit 1
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
for n in 1 2 3; do
  rm -f /tmp/clock.log; cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1 || echo "-- red"
  echo "== new, time $n: $(grep '^test result' /tmp/o.log)"
  [ $n = 3 ] && python3 - <<'PY'
import collections
t = collections.defaultdict(lambda: collections.Counter())
for line in open("/tmp/clock.log"):
    what, ms, now, name = line.split(); ms, now = int(ms), int(now)
    if what in ("start", "end"): t[name][what] = now
    else: t[name][what] += ms
first = min(c["start"] for c in t.values())
print("test | begins | ms in all | its turn | others' writers | the rest")
tot = collections.Counter()
for name, c in sorted(t.items(), key=lambda x: x[1]["start"]):
    whole = c["end"] - c["start"]; rest = whole - c["turn"] - c["others"]
    tot["whole"] += whole; tot["turn"] += c["turn"]; tot["others"] += c["others"]; tot["rest"] += rest
    print(name.split("::")[-1], "|", c["start"] - first, "|", whole, "|", c["turn"], "|", c["others"], "|", rest)
print("all together", dict(tot))
PY
done
git checkout -q $old -- crates/knobas-sync
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || exit 1
for n in 1 2 3; do cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1; echo "== old, time $n: $(grep '^test result' /tmp/o.log)"; done
