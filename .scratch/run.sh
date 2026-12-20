#!/usr/bin/env bash
# #3145: each mutant must be killed by the tests beside the change. Green first, then one mutation at a time.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture || exit 1
cat > /tmp/m.py <<'PY'
import sys
path,a,b=sys.argv[1:4]; s=open(path).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(path,'w').write(s.replace(a,b))
PY
L=crates/knobas-sync/src/lib.rs
engine() { cargo test --no-fail-fast -p knobas-sync --lib --test it --test scheduler_loop -- tombstone_hold progress:: health:: an_accept_ends_a_hold; }
host() { cargo test --no-fail-fast -p knobas-wasm-host --test it -- sink_notes parity; }
battery() { cargo test --no-fail-fast -p knobas-source --lib -- contract::tests; }
red=0
for suite in engine host battery; do
  $suite > /tmp/b.log 2>&1 || { echo "BASE $suite RED"; grep -E '^error|FAILED|panicked' -A12 /tmp/b.log | head -150; red=1; }
  grep '^test result' /tmp/b.log
done
[ $red -eq 0 ] || exit 1
n=0
mutant() { # <name> <suite> <file> <from> <to>
  n=$((n + 1)); [ $((n % 2)) -eq 1 ] || return 0
  echo "== $1"
  python3 -I /tmp/m.py "$3" "$4" "$5" || { red=1; return; }
  git diff -U0 -- "$3" | grep '^[-+][^-+]'
  if $2 > /tmp/m.log 2>&1; then echo "SURVIVED"; red=1
  elif grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  else grep -E '^test .* FAILED$' /tmp/m.log | sed 's/^/   killed by /'; fi
  git checkout -q -- "$3"
}
mutant "the walk from the top does not sweep" engine $L '!matches!(self, CursorSource::Backfill)
    }

    /// Whether the position stored' '!matches!(self, CursorSource::Backfill | CursorSource::Anew { .. })
    }

    /// Whether the position stored'
mutant "it does not settle the hold" engine $L "    fn settles_a_hold(&self) -> bool {
        !matches!(self, CursorSource::Backfill)" "    fn settles_a_hold(&self) -> bool {
        !matches!(self, CursorSource::Backfill | CursorSource::Anew { .. })"
mutant "it asks sync with no position" engine $L "matches!(self, CursorSource::Backfill | CursorSource::Anew { .. })" "matches!(self, CursorSource::Backfill)"
mutant "the refused walk is committed" engine $L "if let Err(rollback) = tx.rollback().await {
            // The lock" "if let Err(rollback) = tx.commit().await {
            // The lock"
mutant "nothing from the top is held" engine $L "if swept + deleted >= hold_at.floor()
" "if refused_before.is_none()
        && swept + deleted >= hold_at.floor()
"
mutant "any accept covers it" engine crates/knobas-sync/src/health.rs "goes.tombstones <= shown.tombstones" "goes.tombstones <= shown.tombstones + 99"
mutant "with no hold it reads from the top too" engine $L "standing.as_ref().and(cursor.clone())" "cursor.clone()"
mutant "any failure under a hold reads from the top" engine $L "&& let Some(why) = sink.position_refused.take()" "&& let why = sink.position_refused.take().unwrap_or_default()"
mutant "the sink's failure too" engine $L "&& !matches!(error, SourceError::Sink(_))" "&& !matches!(error, SourceError::Unauthorized { .. })"
mutant "the row does not give the two counts" engine $L "line = format!(\"{line}. This sync removed fewer than were held back: {fewer}\");" "let _ = fewer;"
mutant "the gate keeps ten for the walk from the top" engine $L "if swept + deleted >= hold_at.floor()" "if swept + deleted >= HOLD_AT_LEAST"
mutant "the hold's kinds keep the floor of ten" engine $L ".filter(|(_, tombstones)| *tombstones >= at.floor())" ".filter(|(_, tombstones)| *tombstones >= HOLD_AT_LEAST)"
mutant "it keeps more than half" engine $L "&& (self == HoldAt::AnyItem || tombstones.saturating_mul(2) > live)" "&& tombstones.saturating_mul(2) > live"
mutant "a run from a position is held for one item" engine $L "_ => HoldAt::MostOfAKind," "_ => HoldAt::AnyItem,"
mutant "it is careful only while a hold stands" engine $L "    let refused_before = match &from {" "    let hold_at = if standing_hold(tx, source_id).await?.is_some() { hold_at } else { HoldAt::MostOfAKind };
    let refused_before = match &from {"
mutant "an accept of anything lets it through" engine $L ".is_some_and(|accepted| accepted.covers(&hold))" ".is_some_and(|accepted| accepted.accepted)"
mutant "an empty kind holds it" engine $L "        live > 0
            && tombstones" "        tombstones"
mutant "a kind of which as many went is named" engine crates/knobas-sync/src/health.rs "(removed < held.tombstones)" "(removed <= held.tombstones)"
mutant "the line subtracts" engine crates/knobas-sync/src/health.rs "format!(\"{removed} of {} {}\", held.tombstones, held.plural)" "format!(\"{} of {} {}\", held.tombstones - removed, held.tombstones, held.plural)"
mutant "the count sink keeps the note" engine crates/knobas-sync/src/progress.rs "self.inner.position_refused(why).await;" "let _ = why;"
mutant "the host drops the note" host crates/knobas-wasm-host/src/source.rs "self.note(Emit::PositionRefused(why)).await;" "let _ = why;"
mutant "the host hands the secret on" host crates/knobas-wasm-host/src/source.rs "sink.position_refused(&self.needles().redact_text(&why))" "sink.position_refused(&why)"
mutant "the battery asks for no line" battery crates/knobas-source/src/contract.rs "sink.0.is_some_and(|why| !why.trim().is_empty())," "sink.0.is_some(),"
exit $red
