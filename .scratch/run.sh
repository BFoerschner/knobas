#!/usr/bin/env bash
# #3231: green first, then one mutation at a time. The first is the code before the fix.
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
suite() { cargo test --no-fail-fast -p knobas-sync --lib --test it -- run:: refresh_payload tombstone_hold not_stored passwords_run a_walk_finds_a_parent; }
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
mutant "as before: the run fails" 'Err(error) if not_stored::too_large(&error) => {' 'Err(error) if false && not_stored::too_large(&error) => {'
mutant "the whole batch is left out" 'if batch.len() > 1' 'if batch.len() > 100_000'
mutant "the second half is forgotten" 'waiting.push(rest);' 'drop(rest);'
mutant "an id loses its NUL" 'if not_stored::holds_nul(&item.entity.key) {' 'item.entity.key = item.entity.key.replace(char::from(0), "");
        if not_stored::holds_nul(&item.entity.key) {'
mutant "the copy is not stamped" '        sqlx::query(ITEM_STAMP)
            .bind(std::slice::from_ref(&id))' '        sqlx::query(ITEM_STAMP)
            .bind(Vec::<String>::new())'
mutant "its kind did not arrive" '        self.emitted.insert(item.kind);
        if !item.deleted {' '        if !item.deleted {'
mutant "a refused tombstone is ignored" 'if item.deleted && held {' 'if item.deleted && held && false {'
mutant "any number may go unstored" 'Some(line) if self.not_stored.count() > not_stored::AT_MOST => {' 'Some(line) if self.not_stored.count() > 100_000 => {'
mutant "the adapter s line hides it" 'let left_out = not_stored.before(left_out);' 'let left_out = left_out.or_else(|| not_stored.line());'
mutant "the activity line says nothing" 'if let Some(not_stored) = not_stored.detail() {' 'if let Some(not_stored) = not_stored.detail().filter(|_| false) {'
mutant "a run that stored nothing writes no line" '        && not_stored.count() == 0
' ''
mutant "an item gone later is still named" 'if batch.get(id).is_none_or(|item| item.deleted) {' 'if batch.get(id).is_none() {'
mutant "the line is joined before the hold" '            left_out,
            ..hold' '            left_out: not_stored.before(left_out),
            ..hold'
L=crates/knobas-sync/src/not_stored.rs
mutant "a payload s key keeps its NUL" '                without_nul(&mut key);
' ''
mutant "the web address keeps its NUL" '[item.author.as_mut(), item.web_url.as_mut()]' '[item.author.as_mut(), None]'
mutant "a date is moved to the first one known" 'item.updated_at = None;' 'item.updated_at = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, -4711, 1, 1, 0, 0, 0).single();'
mutant "every refusal is about the item" 'code == Some(PROGRAM_LIMIT_EXCEEDED)' 'code.is_some() || code == Some(PROGRAM_LIMIT_EXCEEDED)'
mutant "ninety-nine and no more" 'AT_MOST: usize = 100;' 'AT_MOST: usize = 99;'
mutant "an item dealt with later is still named" 'self.too_large.remove(id);' 'let _ = id;'
mutant "an id loses its NUL in the line" 'cut.replace(' 'cut.replace(char::from(0), "").replace('
L=crates/knobas-sync/src/refresh.rs
mutant "a refresh says nothing changed" 'if let Some(refusal) = sink.not_stored.refusal() {' 'if let Some(refusal) = sink.not_stored.refusal().filter(|_| false) {'
mutant "a refresh looks for a parent first" '    items.iter_mut().for_each(crate::not_stored::repair);
' '    let _ = &mut items;
'
exit $red
