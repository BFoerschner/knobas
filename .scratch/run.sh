#!/usr/bin/env bash
# #3232: green first, then one mutation at a time. The first is the code before the fix.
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
suite() { cargo test --no-fail-fast -p knobas-sync --lib --test it -- brought_in tombstone_hold hold_floor health::; }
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
C='if stored.is_none() && holds_a_live_item(tx, source_id).await? {'
mutant "as before: the threshold for every run" "$C" "if false && stored.is_none() && holds_a_live_item(tx, source_id).await? {"
mutant "every run without a position, whatever is live" "$C" 'if stored.is_none() {'
mutant "every run over live items, whatever its position" "$C" 'if holds_a_live_item(tx, source_id).await? {'
mutant "a tombstoned item counts as live" 'i.source_id = $1 and e.deleted_at is null)",' 'i.source_id = $1)",'
mutant "only what a view shows counts" 'from sync.item i
               join knobas.entity e on e.id = i.entity_id
              where i.source_id = $1 and e.deleted_at is null)",' 'from sync.live_item i
              where i.source_id = $1)",'
mutant "run_once counts too" 'CursorSource::Explicit(cursor) => (cursor.clone(), cursor),' 'CursorSource::Explicit(cursor) => {
            if cursor.is_none() && holds_a_live_item(tx, source_id).await? {
                hold_at = HoldAt::AnyItem;
            }
            (cursor.clone(), cursor)
        }'
mutant "a backfill counts too" 'if discards_the_stored_position {
                (None, stored)' 'if discards_the_stored_position {
                if holds_a_live_item(tx, source_id).await? {
                    hold_at = HoldAt::AnyItem;
                }
                (None, stored)'
mutant "this run asks for brought-in items" 'let asks_again = may_sweep && hold_at != HoldAt::AnyItem;' 'let asks_again = may_sweep && refused_before.is_none();'
mutant "the reason is lost" '            no_position,
            ..hold' '            ..hold'
mutant "an accept lets no such run through" '.is_some_and(|accepted| accepted.covers(&hold))' '.is_some_and(|accepted| !no_position && accepted.covers(&hold))'
mutant "only what the sweep takes is judged" 'if swept + deleted >= hold_at.floor()' 'if swept >= hold_at.floor()'
L=crates/knobas-sync/src/health.rs
mutant "the line is the old one" 'if self.no_position {' 'if false {'
mutant "an accept is for the reason" 'self.accepted
            &&' 'self.accepted
            && self.no_position == now.no_position
            &&'
mutant "the reason is written when there is none" '#[serde(default, skip_serializing_if = "std::ops::Not::not")]' '#[serde(default)]'
exit $red
