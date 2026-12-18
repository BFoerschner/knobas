#!/usr/bin/env bash
# #3115: the new tests on the old code (they must fail), then clippy and the tests on the head, then four mutants.
set -o pipefail
mkdir -p .scratch/out
TESTS=ce5a2ca86e116253f835b5fafdb04973b151dd7e
HEAD_SHA=$(git rev-parse HEAD)
red=0
part() { echo "== $1"; shift; "$@"; code=$?; echo "exit $code"; [ $code = 0 ] || red=1; }
echo "== old code, new tests (expected red)"
git fetch -q --depth 1 origin "$TESTS"; echo "fetch exit $?"
git checkout -q "$TESTS" -- crates; git rm -q --cached crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql; rm -f crates/knobas-db/migrations/0123_the_items_that_name_somebody.sql
cargo test -p knobas-search --test it -- coverage_looks:: --nocapture 2>&1 | tee .scratch/out/old-looks.log | grep -vE '^ *(Compiling|Downloaded|Downloading)'; grep -q 'test result: FAILED' .scratch/out/old-looks.log || { echo "OLD CODE PASSES"; red=1; }
cargo test -p knobas-search --test coverage 2>&1 | tee .scratch/out/old-verdicts.log | grep -E '^test |test result|panicked|^error'
git checkout -q "$HEAD_SHA" -- crates; git status --short; echo "back on the head"
part clippy cargo clippy --keep-going -p knobas-search -p knobas-db --all-targets -- -D warnings
part clippy-libs cargo clippy -p knobas-search -p knobas-db --lib -- -D warnings
part looks cargo test -p knobas-search --test it -- coverage_looks:: --nocapture
part verdicts cargo test -p knobas-search --test coverage
part search-lib cargo test -p knobas-search --lib
part search-it cargo test -p knobas-search --test it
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
  grep -q 'test result: FAILED' ".scratch/out/$1.log" || { echo "SURVIVED $1"; red=1; }; git checkout -q -- crates; }
git add -A crates; git -c user.name=x -c user.email=x@x commit -q -m head --allow-empty
swap $C "(more_named || (!holds_one && more_held))" "(!holds_one && more_held)"; mutant a-short-look-is-taken-for-a-proof
swap $C "where (select e.deleted_at is null" "where (select true"; mutant a-withdrawn-item-vouches
swap $C "           and k.kind <> all(\$3::text[])) look" "           and (k.kind <> all(\$3::text[]) or true)) look"; mutant a-left-out-kind-vouches
swap $M "  where nullif(author, '') is not null;" "  where author is not null;"; mutant an-index-the-look-cannot-use
echo "== all $([ $red = 0 ] && echo green || echo RED)"; exit $red
