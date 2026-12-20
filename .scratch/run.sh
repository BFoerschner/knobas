#!/usr/bin/env bash
# #3249: green first, then one mutation at a time. The first is the code before the fix.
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
suite() { cargo test --no-fail-fast -p knobas-sync --lib --test it -- brought_in tombstone_hold hold_floor health:: expiry::; }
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
mutant "as before: no later run is held for it" 'if tells_never_handed && swept > 0 {' 'if false && tells_never_handed && swept > 0 {'
mutant "every swept item counts" '
            and i.synced_at < c.created_at",' '",'
mutant "one that was dead before counts" 'e.deleted_at = now() and not e.expired
            and i.synced_at' 'e.deleted_at is not null and not e.expired
            and i.synced_at'
mutant "every kind is held from one on" 'if from_one_on.contains(kind) {' 'if from_one_on.contains(kind) || !from_one_on.is_empty() {'
mutant "run_once counts too" 'CursorSource::Explicit(cursor) => (cursor.clone(), cursor),' 'CursorSource::Explicit(cursor) => {
            tells_never_handed = true;
            (cursor.clone(), cursor)
        }'
mutant "a first run says it too" 'tells_never_handed = stored.is_some();' 'tells_never_handed = true;'
mutant "asked only from ten on" ' || !never_handed.is_empty())' ')'
mutant "the reason is lost" 'never_handed: !never_handed.is_empty(),' 'never_handed: false,'
mutant "an accept lets no such run through" '.is_some_and(|accepted| accepted.covers(&hold))' '.is_some_and(|accepted| never_handed.is_empty() && accepted.covers(&hold))'
mutant "the line is lost" '            left_out,
            ..hold' '            ..hold'
mutant "the line is kept for a first run alone" '            left_out,
            ..hold' '            left_out: left_out.filter(|_| no_position),
            ..hold'
mutant "the walk from the top does not say it" 'let mut tells_never_handed = matches!(from, CursorSource::Anew { .. });' 'let mut tells_never_handed = false;'
mutant "one that expired counts" 'e.deleted_at = now() and not e.expired
            and i.synced_at' 'e.deleted_at = now()
            and i.synced_at'
mutant "a line keeps its NUL" "self.left_out = Some(why.replace('\\0', \"\"));" 'self.left_out = Some(why.to_owned());'
L=crates/knobas-sync/src/refresh.rs
mutant "a refresh notes only what was not there" 'let brought_in = never_handed.unwrap_or(true);' 'let brought_in = never_handed.is_none();'
mutant "a refresh notes every item" 'coalesce(i.synced_at < c.created_at, false)' 'true'
mutant "a refresh notes only what it changed" 'if brought_in && tombstoned' 'if brought_in && rewritten > 0 && tombstoned'
L=crates/knobas-sync/src/health.rs
mutant "the words are the old ones" '} else if self.never_handed {' '} else if false {'
mutant "the line is not said" 'match &self.left_out {' 'match &self.left_out.clone().filter(|_| false) {'
exit $red
