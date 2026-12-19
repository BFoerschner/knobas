#!/usr/bin/env bash
# #3115: clippy and the tests on the head, then, on a green one, seven mutants.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
red=0; ran=0; killed=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
echo "== build"; cargo test -p knobas-search -p knobas-db --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part clippy cargo clippy --keep-going -p knobas-search -p knobas-db --all-targets -- -D warnings
part clippy-libs cargo clippy -p knobas-search -p knobas-db --lib -- -D warnings
part looks cargo test -p knobas-search --test it -- coverage_looks:: --nocapture
part verdicts cargo test -p knobas-search --test coverage
part search-lib cargo test -p knobas-search --lib
part search-it cargo test -p knobas-search --test it -- --skip coverage_looks::
part pin cargo test -p knobas-db --lib -- migrate
part schema cargo test -p knobas-db --test schema
part docs cargo doc -p knobas-search --no-deps --document-private-items
C=crates/knobas-search/src/coverage.rs M=crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql
swap() { python3 - "$@" <<'PY'
import sys
p, a, b = sys.argv[1:4]; s = open(p).read(); assert s.count(a) == 1, (s.count(a), a); open(p, 'w').write(s.replace(a, b))
PY
}
mutant() { echo "== mutant $1"; git --no-pager diff -U0 -- crates; git diff --quiet -- crates && { echo "NOT APPLIED"; red=1; }
  { cargo test -p knobas-search --lib -- coverage::; cargo test -p knobas-search --test coverage; cargo test -p knobas-search --test it -- coverage_looks::; } 2>&1 | tee ".scratch/out/$1.log" | grep -E 'test result|FAILED|panicked|^error'
  if ! grep -q 'test result' ".scratch/out/$1.log" || grep -qE '^error(\[|: could not compile)' ".scratch/out/$1.log"; then echo "NOT BUILT $1"; red=1; git checkout -q -- crates; return; fi
  grep -q 'test result: FAILED' ".scratch/out/$1.log" && { killed=$((killed + 1)); echo "killed $1"; } || { echo "SURVIVED $1"; red=1; }; git checkout -q -- crates; }
echo "== $ran of 9 parts ran"; [ $ran = 9 ] || red=1
[ $red = 0 ] || { echo "== the head is RED: no mutant is run"; exit 1; }
git add -A crates; git -c user.name=x -c user.email=x@x commit -q -m head --allow-empty
swap $C "(more_named || (!holds_one && more_held))" "(!holds_one && more_held)"; mutant a-short-look-is-taken-for-a-proof
swap $C "where (select e.deleted_at is null" "where (select true"; mutant a-withdrawn-item-vouches
swap $C "           and k.kind <> all(\$3::text[])) look" "           and (k.kind <> all(\$3::text[]) or true)) look"; mutant a-left-out-kind-vouches
swap $M "  where nullif(author, '') is not null;" "  where author is not null;"; mutant an-index-the-look-cannot-use
swap $C '    ", i.item_updated_at desc nulls last, i.entity_id",
' '    "",
'; mutant another-index-fits-the-look
swap $C "                                         offset 64" "                                         offset 65"; mutant a-full-look-is-taken-for-a-proof
swap $C "    sqlx::query(LOOK_PLANNING).execute(&mut *tx).await?;" '    sqlx::query("select 1").execute(&mut *tx).await?;'; mutant the-planner-is-left-to-its-estimates
[ $killed = 7 ] || red=1
echo "== $ran of 9 parts ran, $killed of 7 mutants killed, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
