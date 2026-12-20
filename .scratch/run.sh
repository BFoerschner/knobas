#!/usr/bin/env bash
# #2954: how long `cargo test -p knobas-app` runs at a landing gate's settings, binaries built, on a runner that does
# nothing else. One thing at a time from the build on: every part here is a reading.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=2
unset RUSTUP_TOOLCHAIN
OUT=$PWD/.scratch/out; mkdir -p "$OUT"
ulimit -n "$(ulimit -Hn)"
red=0
now() { date +%s.%N; }
since() { awk -v a="$1" -v b="$(now)" 'BEGIN { printf "%.1f", b - a }'; }
load() { cut -d' ' -f1-3 /proc/loadavg; }
quiet() { # until the 1-minute load is under 1, at most 5 minutes
  local end=$((SECONDS + 300))
  until awk '{ exit !($1 < 1) }' /proc/loadavg || [ $SECONDS -ge $end ]; do sleep 2; done
}
echo "== machine: $(nproc) cores, $(awk '/MemTotal/ { printf "%.1f GiB", $2 / 1048576 }' /proc/meminfo), $(lscpu | sed -n 's/^Model name: *//p'), $(. /etc/os-release; echo "$PRETTY_NAME"), $(uname -m)"
echo "== commit $(git rev-parse HEAD^) ($(rustc --version))"
echo "== cache: $(ls target/debug/deps 2>/dev/null | wc -l) files in target/debug/deps before the build"
just wasm-fixture || { echo "FIXTURE FAILED"; exit 1; }
cargo fetch --locked || exit 1

t=$(now)
cargo test -p knobas-app --no-run > "$OUT/build.log" 2>&1
code=$?
echo "== build: $(since "$t") s, exit $code"
if [ $code -ne 0 ]; then cat "$OUT/build.log"; exit 1; fi
grep -c '^ *Compiling' "$OUT/build.log" | sed 's/^/== crates compiled: /'
grep Executable "$OUT/build.log"

# PostgreSQL unpacked and the files in the page cache, so that the first reading pays for neither.
cargo test -p knobas-app --test it -- entity:: > "$OUT/warm.log" 2>&1; echo "== warm-up: exit $?, $(grep '^test result' "$OUT/warm.log")"

run() { # <name> <threads> [args after --]
  local name=$1 threads=$2 t code; shift 2
  quiet
  echo "== $name: $threads threads, load before: $(load)"
  t=$(now)
  RUST_TEST_THREADS=$threads cargo test -p knobas-app --no-fail-fast "$@" > "$OUT/$name.log" 2>&1
  code=$?
  echo "   wall $(since "$t") s, exit $code, load after: $(load)"
  grep -E '^ *(Running|Doc-tests)|^test result' "$OUT/$name.log" | sed 's/^ */   /'
  if [ $code -ne 0 ]; then red=1; grep -E '^test .*FAILED|^error' "$OUT/$name.log"; grep -A12 '^---- ' "$OUT/$name.log" | head -120; fi
}
run run-1 2
run run-2 2
run run-3 2
run four-threads 4
# The per-test times. The runner variable is no part of what cargo fingerprints, so nothing is built again.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="env RUSTC_BOOTSTRAP=1"
run per-test 2 --tests -- -Z unstable-options --report-time
grep -cE '^ *Compiling' "$OUT/per-test.log" | sed 's/^/== compiled again for per-test: /'
python3 - "$OUT/per-test.log" <<'PY'
import re, sys
tests, binary = [], '?'
for line in open(sys.argv[1], errors='replace'):
    m = re.match(r'\s*Running (.*?) \(', line)
    if m: binary = m[1]; continue
    m = re.search(r'^test (\S+).*?<([\d.]+)s>', line)
    if m: tests.append((float(m[2]), m[1], binary))
tests.sort(reverse=True)
total = sum(t for t, _, _ in tests)
top = sum(t for t, _, _ in tests[:20])
print(f'== per test: {len(tests)} timed, {total:.1f} s in all; the 20 slowest {top:.1f} s')
if total: print(f'   share of all test time {100 * top / total:.1f} %')
for t, name, binary in tests[:40]: print(f'   {t:8.3f} s  {name}  [{binary}]')
for lo, hi in [(0, .1), (.1, .25), (.25, .5), (.5, 1), (1, 2), (2, 5), (5, 1e9)]:
    part = [t for t, _, _ in tests if lo <= t < hi]
    print(f'   {lo}-{hi} s: {len(part)} tests, {sum(part):.1f} s')
PY
exit $red
