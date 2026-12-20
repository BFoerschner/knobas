#!/usr/bin/env bash
# #2954: how much memory knobas-app's integration tests take at most, with the shared components and without, at the
# landing gate's two threads. One runner that does nothing else. VmHWM is the kernel's own peak of the process.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
M=crates/knobas-wasm-host/src/compiled_once.rs
just wasm-fixture > /tmp/w.log 2>&1 || { tail -40 /tmp/w.log; exit 1; }
bin() { # <name>: build tests/it as the sources are now and keep its binary
  cargo test --no-run -p knobas-app --test it > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/b.log | head -100; exit 1; }
  cp "$(sed -n 's/^ *Executable tests\/it\/main.rs (\(.*\))$/\1/p' /tmp/b.log)" "/tmp/$1"
}
bin shared
# Without: what was compiled is handed out and not remembered, as before the change.
python3 -I - "$M" <<'PY' || exit 1
import sys
p=sys.argv[1]; s=open(p).read(); a='artifact.component = Some(component.clone());'
assert s.count(a)==1; open(p,'w').write(s.replace(a,'let _ = &mut artifact.component;'))
PY
bin alone
git checkout -q -- "$M"
cmp -s /tmp/shared /tmp/alone && { echo "THE TWO BINARIES ARE ONE"; exit 1; }
echo "== machine: $(nproc) cores, $(awk '/MemTotal/ { printf "%.1f GiB", $2 / 1048576 }' /proc/meminfo), $(lscpu | sed -n 's/^Model name: *//p')"
red=0
for i in 1 2; do for w in alone shared; do
  (builtin cd crates/knobas-app && exec "/tmp/$w") > /tmp/t.log 2>&1 & pid=$!
  peak=0
  while kill -0 $pid 2>/dev/null; do
    now=$(awk '/^VmHWM/ { print $2 }' "/proc/$pid/status" 2>/dev/null); [ -n "$now" ] && peak=$now
    sleep 0.5
  done
  wait $pid; code=$?; [ $code -eq 0 ] || red=1
  echo "$w $i: exit $code, peak $((peak / 1024)) MiB, $(grep '^test result' /tmp/t.log)"
done; done
exit $red
