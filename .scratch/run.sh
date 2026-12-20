#!/usr/bin/env bash
# #3205: green first, then one mutation at a time. The first is the code before the fix.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
L=crates/knobas-sync/src/lib.rs red=0
change() { # <from> <to>
  python3 -I -c 'import sys
p,a,b=sys.argv[1:]; s=open(p).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(p,"w").write(s.replace(a,b))' "$L" "$1" "$2"
}
suite() { cargo test --no-fail-fast -p knobas-sync --lib --test it -- brought_in tombstone_hold health::; }
mutant() { # <name> <from> <to>
  echo "== $1"
  change "$2" "$3" || { red=1; git checkout -q -- "$L"; return; }
  [ -z "${CHECK_ONLY:-}" ] || { echo applies; git checkout -q -- "$L"; return; }
  git diff -U0 -- "$L" | grep '^[-+][^-+]'
  if suite > /tmp/m.log 2>&1; then echo "SURVIVED"; red=1
  elif grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  else grep -E '^test .* FAILED$' /tmp/m.log | sed 's/^/   killed by /'; fi
  git checkout -q -- "$L"
}
if [ -z "${CHECK_ONLY:-}" ]; then
  cargo test --no-run -p knobas-sync > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -300; exit 1; }
  suite > /tmp/b.log 2>&1 || { echo "BASE RED"; grep -E 'FAILED|panicked' -A12 /tmp/b.log | head -200; exit 1; }
  grep '^test result' /tmp/b.log
fi
mutant "the walk from the top asks, as before" 'let asked = if asks_again {' 'let asked = if may_sweep {'
mutant "a backfill asks" 'self.may_sweep() && self.holds_at() != HoldAt::AnyItem' 'self.holds_at() != HoldAt::AnyItem'
mutant "the walk forgets by age, though it asked nobody" 'brought_in::settle(tx, source_id, asked.as_ref()).await?;' 'let asked = asked.or_else(|| (hold_at == HoldAt::AnyItem).then(brought_in::Asked::default));
    brought_in::settle(tx, source_id, asked.as_ref()).await?;'
mutant "no run under a hold asks" 'let asked = if asks_again {' 'let asked = if asks_again && standing.is_none() {'
mutant "the walk asks where the hold is gone" 'let asked = if asks_again {' 'let asked = if asks_again || (may_sweep && standing.is_none()) {'
mutant "the walk forgets nothing it handed" 'brought_in::settle(tx, source_id, asked.as_ref()).await?;' 'if hold_at != HoldAt::AnyItem {
        brought_in::settle(tx, source_id, asked.as_ref()).await?;
    }'
mutant "the walk sweeps a brought-in item in its first day" 'sqlx::query(SWEEP)' 'sqlx::query(sqlx::AssertSqlSafe(if hold_at == HoldAt::AnyItem { SWEEP.replace("24 hours", "0 hours") } else { SWEEP.to_owned() }))'
mutant "the row gives no counts" 'Some(read_anew(&why, fewer, left_out))' 'Some(read_anew(&why, fewer.filter(|_| false), left_out))'
exit $red
