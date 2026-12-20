#!/usr/bin/env bash
# #2954: `cargo test -p knobas-app` before and after the change, in turn on ONE runner that does nothing else.
# Everything is built before the first timing, and each commit keeps its own checkout and target folder.
OLDSHA=972e98e76d6d2308678e75b5b0ae46e785ad5b64
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=2
unset RUSTUP_TOOLCHAIN
NEW=$PWD; OLD=$(dirname "$PWD")/old
OUT=$PWD/.scratch/out; mkdir -p "$OUT"
ulimit -n "$(ulimit -Hn)"
red=0
now() { date +%s.%N; }
since() { awk -v a="$1" -v b="$(now)" 'BEGIN { printf "%.1f", b - a }'; }
load() { cut -d' ' -f1-3 /proc/loadavg; }
quiet() { # until the 1-minute load is under 1, at most 5 minutes
  local end=$((SECONDS + 300))
  until awk '{ exit !($1 < 1) }' /proc/loadavg || [ $SECONDS -ge $end ]; do sleep 1; done
}
echo "== machine: $(nproc) cores, $(awk '/MemTotal/ { printf "%.1f GiB", $2 / 1048576 }' /proc/meminfo), $(lscpu | sed -n 's/^Model name: *//p'), $(. /etc/os-release; echo "$PRETTY_NAME"), $(uname -m), $(rustc --version)"
echo "== new: the parent of this scratch commit, $(git cat-file -p HEAD | sed -n 's/^parent //p')"
echo "== old: $OLDSHA"

build() { # <old|new> <folder>
  local t code; cd "$2" || exit 1
  t=$(now)
  just wasm-fixture > "$OUT/$1-fixture.log" 2>&1 || { tail -60 "$OUT/$1-fixture.log"; echo "FIXTURE FAILED: $1"; exit 1; }
  echo "== $1 fixtures: $(since "$t") s"
  t=$(now)
  cargo test --locked -p knobas-app --no-run > "$OUT/$1-build.log" 2>&1; code=$?
  echo "== $1 build: $(since "$t") s, exit $code, $(grep -c '^ *Compiling' "$OUT/$1-build.log") crates compiled"
  [ $code -eq 0 ] || { cat "$OUT/$1-build.log"; exit 1; }
  # --no-run leaves out the plain library the doc tests link, which made the first timed run build for 73 s.
  cargo test --locked -p knobas-app --doc > "$OUT/$1-doc.log" 2>&1; code=$?
  echo "== $1 doc tests: exit $code"; [ $code -eq 0 ] || { tail -60 "$OUT/$1-doc.log"; exit 1; }
}
build new "$NEW"
# The old checkout is made only now, so every source file in it is newer than the copied build, and cargo builds all
# crates of the workspace again. The dependencies are the same and are taken over.
cd "$NEW" || exit 1
git fetch -q --depth 1 origin "$OLDSHA" && git worktree add -q --detach "$OLD" "$OLDSHA" || exit 1
git diff --stat "$OLDSHA" HEAD -- . ':!.scratch' ':!.github'
cp -a target "$OLD/target" || exit 1
build old "$OLD"
it() { sed -n 's/^ *Executable tests\/it\/main.rs (\(.*\))$/\1/p' "$OUT/$1-build.log"; }
grep -q 'Compiling knobas-wasm-host ' "$OUT/old-build.log" || { echo "THE OLD HOST WAS NOT BUILT"; exit 1; }
for w in new old; do
  [ $w = new ] && b=$NEW/$(it new) || b=$OLD/$(it old)
  echo "== $w binary $b: $(stat -c %s "$b") bytes, compiled_once $(grep -ac compiled_once "$b"), paths of new $(grep -acF "$NEW/crates/" "$b"), of old $(grep -acF "$OLD/crates/" "$b")"
done
if grep -qaF "$NEW/crates/" "$OLD/$(it old)" || grep -qa compiled_once "$OLD/$(it old)"; then echo "THE OLD BINARY HOLDS NEW CODE"; exit 1; fi
df -h / | tail -1

# PostgreSQL unpacked and both trees' files in the page cache, so that the first reading pays for neither.
for w in old new; do
  [ $w = new ] && cd "$NEW" || cd "$OLD" || exit 1
  cargo test --locked -p knobas-app --test it -- entity:: > "$OUT/warm-$w.log" 2>&1; code=$?
  echo "== warm-up $w: exit $code, $(grep '^test result' "$OUT/warm-$w.log")"
  [ $code -eq 0 ] || { tail -60 "$OUT/warm-$w.log"; exit 1; }
done

: > "$OUT/times"
run() { # <old|new> <name> [args]
  local w=$1 name=$1-$2 t s code before; shift 2
  [ "$w" = new ] && cd "$NEW" || cd "$OLD" || exit 1
  quiet; before=$(load)
  t=$(now)
  cargo test --locked -p knobas-app --no-fail-fast "$@" > "$OUT/$name.log" 2>&1
  code=$?; s=$(since "$t")
  echo "== $name: wall $s s, exit $code, load before $before, after $(load), crates built $(grep -c '^ *Compiling' "$OUT/$name.log"), $(awk '/^test result/ { p += $4; f += $6; i += $8 } END { print p " passed, " f " failed, " i " ignored" }' "$OUT/$name.log"), tests/it $(sed -n '/Running tests\/it\//,/^test result/ s/^test result.*finished in //p' "$OUT/$name.log")"
  case $name in *-run-*) echo "$w $s" >> "$OUT/times";; esac
  if [ $code -ne 0 ]; then red=1; grep -E '^test .*FAILED|^error' "$OUT/$name.log"; grep -A12 '^---- ' "$OUT/$name.log" | head -80; fi
}
# Three pairs, then more up to five while the job's three hours hold them and the two per-test runs.
pair=0
for i in 1 2 3 4 5; do
  if [ $i -gt 3 ] && [ $((SECONDS + 2 * pair + 600)) -gt 9600 ]; then echo "== no pair $i: the time is up"; break; fi
  start=$SECONDS; run old run-$i; run new run-$i; pair=$((SECONDS - start))
done
python3 - "$OUT/times" <<'PY'
import statistics as st, sys
t = {'old': [], 'new': []}
for line in open(sys.argv[1]): w, s = line.split(); t[w].append(float(s))
for w, v in t.items(): print(f'== {w}: {v}, median {st.median(v):.1f} s, {min(v)} to {max(v)}')
print(f"== R fell by {st.median(t['old']) - st.median(t['new']):.1f} s; pair by pair {[round(a - b, 1) for a, b in zip(t['old'], t['new'])]}")
PY
# The per-test times. The runner variable is no part of what cargo fingerprints, so nothing is built again.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="env RUSTC_BOOTSTRAP=1"
for w in old new; do
  run $w per-test --tests -- -Z unstable-options --report-time
  python3 - "$OUT/$w-per-test.log" $w <<'PY'
import collections, re, sys
tests, binary = [], '?'
for line in open(sys.argv[1], errors='replace'):
    m = re.match(r'\s*Running (.*?) \(', line)
    if m: binary = m[1]; continue
    m = re.search(r'^test (\S+).*?<([\d.]+)s>', line)
    if m: tests.append((float(m[2]), m[1], binary))
tests.sort(reverse=True)
total = sum(t for t, _, _ in tests)
top = sum(t for t, _, _ in tests[:20])
slow = [t for t, _, _ in tests if t >= 2]
print(f'== {sys.argv[2]} per test: {len(tests)} timed, {total:.1f} s in all; the 20 slowest {top:.1f} s, {100 * top / max(total, .001):.1f} %; 2 s or more: {len(slow)} tests, {sum(slow):.1f} s')
for t, name, b in tests[:20]: print(f'   {t:8.3f} s  {name}  [{b}]')
by = collections.defaultdict(list)
for t, name, b in tests:
    if b.startswith('tests/it/'): by[name.split('::')[0]].append(t)
print('   by file of tests/it:', '; '.join(f'{m} {len(v)} {sum(v):.1f}' for m, v in sorted(by.items(), key=lambda x: -sum(x[1]))))
PY
done
exit $red
