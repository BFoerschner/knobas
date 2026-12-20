#!/usr/bin/env bash
# #3118's reading: the mutants of knobas-search again, on the cured test, and the cure's own. Green first.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
first() { # build and stop here if it fails, so that the machine goes back at once
  cargo test --no-run "$@" > /tmp/build.log 2>&1 && return 0
  echo "BUILD FAILED: $*"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1
}
first -p knobas-search
cat > /tmp/m.py <<'PY'
import sys
path,a,b=sys.argv[1:4]; s=open(path).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(path,'w').write(s.replace(a,b))
PY
C=crates/knobas-search/src/coverage.rs
# The vouched read gets a text of its own, so that a mutant of it leaves the whole read alone.
cat > /tmp/own.py <<'PY'
import sys
path,a,b=sys.argv[1:4]; s=open(path).read()
i=s.index('macro_rules! coverage_sql {'); j=s.index('/// The grouped read over every item of the sources')
own=s[i:j].replace('coverage_sql','vouched_sql')
if own.count(a)!=1: sys.exit(f"NOT APPLIED: {own.count(a)} of {a!r}")
s=s[:j]+own.replace(a,b)+s[j:]
t='pub(crate) const VOUCHED_SQL: &str = coverage_sql!('
assert s.count(t)==1
open(path,'w').write(s.replace(t,t.replace('coverage_sql','vouched_sql')))
PY
suite() { cargo test --no-fail-fast -p knobas-search --lib -- coverage:: || return 1; cargo test --no-fail-fast -p knobas-search --test it -- coverage_looks || return 1; cargo test --no-fail-fast -p knobas-search --test coverage; }
app() { cargo test --no-fail-fast -p knobas-app --test it -- remembers_in_one_place; }
red=0
for s in suite; do
  $s > /tmp/b.log 2>&1 || { echo "BASE $s RED"; grep -E '^error|FAILED|panicked' -A12 /tmp/b.log | head -150; red=1; }
  grep '^test result' /tmp/b.log
done
[ $red -eq 0 ] || exit 1
mutant() { # <name> <suite> <patcher> <file> <from> <to>
  echo "== $1"
  python3 -I "$3" "$4" "$5" "$6" || { red=1; git checkout -q -- "$4"; return; }
  echo "   - $5"; echo "   + $6"
  if $2 > /tmp/m.log 2>&1; then echo "SURVIVED"; red=1
  elif grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  else grep -E '^test .* FAILED$' /tmp/m.log | sed 's/^/   killed by /'; fi
  git checkout -q -- "$4"
}
mutant "1 the vouched read sees withdrawn items" suite /tmp/m.py $C "from sync.live_item l" "from sync.item l"
mutant "2 the vouched read drops the kinds" suite /tmp/own.py $C "and (cardinality(\$2::text[]) = 0 or i.kind = any(\$2))
   and i.kind <> all(\$3::text[])" "and (cardinality(\$2::text[]) >= 0 or cardinality(\$3::text[]) >= 0)"
mutant "3 the vouched read drops the author test" suite /tmp/own.py $C "count(nullif(i.author, '')) > 0 " "count(*) > 0 "
mutant "4 any item settles a source that may name somebody" suite /tmp/m.py $C "(probe.authored || !source.may_name)" "(probe.authored || !source.may_name || true)"
mutant "5 the whole read keeps nothing" suite /tmp/m.py $C "vouchers.keep(&row.probe.source_id, item.clone());" "let _ = item;"
mutant "6 a source is asked about and never settled" suite /tmp/m.py $C "probe.source_id == source.source_id && (probe.authored" "false && probe.source_id == source.source_id && (probe.authored"
mutant "8 the kept items are looked for beside the source" suite /tmp/m.py $C "(select kept.source_id, kept.kind, kept.author, kept.entity_id
          from unnest(\$5::text[]) vouched(id)
         cross join lateral (
               select l.source_id, l.kind, l.author, l.entity_id
                 from sync.live_item l
                where l.entity_id = vouched.id
               offset 0) kept)" "(select l.source_id, l.kind, l.author, l.entity_id from sync.live_item l where l.entity_id = any(\$5))"
alone() { cargo test -p knobas-search --test it -- --nocapture --exact coverage_looks::an_older_transaction_s_end_is_not_taken_for_what_vouches; }
for i in 1 2 3; do alone > /tmp/a.log 2>&1 || red=1; grep -a '^an older transaction' /tmp/a.log; done
T=crates/knobas-search/tests/it/coverage_looks.rs
mutant "the first difference is taken, as before" alone /tmp/m.py $T "    of.sort_unstable();
    of[1]" "    of.reverse();
    of[2]"
mutant "the older transaction has no id" alone /tmp/m.py $T '    let _: i64 = sqlx::query_scalar(an_id)
        .fetch_one(&mut *older)' '    let _: i64 = sqlx::query_scalar("select 1::bigint")
        .fetch_one(&mut *older)'
exit $red
