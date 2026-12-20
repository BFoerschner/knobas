#!/usr/bin/env bash
# #3145: the two app tests of a refused cursor, green, and then each red without the code it is about.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/fixture.log 2>&1 & fixture=$!
cargo test --no-run -p knobas-app --test it > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -200; exit 1; }
wait $fixture || { echo "FIXTURE FAILED"; cat /tmp/fixture.log; exit 1; }
notes() { cargo test --no-fail-fast -p knobas-app --test it -- external_sink_notes; }
notes > /tmp/b.log 2>&1; code=$?
grep -E '^test ' /tmp/b.log; echo "unchanged: exit $code"
[ $code -eq 0 ] || { grep -A30 '^---- ' /tmp/b.log | head -150; exit 1; }
L=crates/knobas-sync/src/lib.rs; red=0
mutant() { # <name> <the test that must die> <from> <to>
  echo "== $1"
  python3 -I -c 'import sys
p,a,b=sys.argv[1:]; s=open(p).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(p,"w").write(s.replace(a,b))' "$L" "$3" "$4" || { red=1; return; }
  git diff -U0 -- "$L" | grep '^[-+][^-+]'
  notes > /tmp/m.log 2>&1; local c=$?
  if grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  elif [ $c -ne 0 ] && grep -qE "^test external_sink_notes::$2 \.\.\. FAILED" /tmp/m.log; then
    echo "   killed by $2"; grep -E '^test ' /tmp/m.log; grep -E 'left:|right:' /tmp/m.log
  else echo "SURVIVED for $2"; grep -E '^test ' /tmp/m.log; red=1; fi
  git checkout -q -- "$L"
}
mutant "the accept's run does not read from the top" an_accept_carries_the_removal_out_past_a_cursor_the_component_refuses \
  '&& let Some(why) = sink.position_refused.take()' '&& let Some(why) = sink.position_refused.take().filter(|_| false)'
mutant "an older component is treated as if it had said it" a_component_before_1_22_stays_held_on_a_cursor_it_refuses \
  '&& let Some(why) = sink.position_refused.take()' '&& let why = sink.position_refused.take().unwrap_or_default()'
exit $red
