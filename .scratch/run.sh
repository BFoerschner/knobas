#!/usr/bin/env bash
# #3110 PR 3: clippy, the tests beside the change and the boards that share the keys' fragments, then five mutants.
set -o pipefail
mkdir -p .scratch/out
red=0
green() { [ "$2" = 0 ] || red=1; echo "$1 exit $2"; }
echo "== clippy"; cargo clippy --keep-going -p knobas-search --all-targets -- -D warnings; green clippy $?
echo "== clippy-lib"; cargo clippy -p knobas-search --lib -- -D warnings; green clippy-lib $?
echo "== tests"
cargo test -p knobas-search --lib; green lib $?
cargo test -p knobas-search --test it; green search-it $?
cargo test -p knobas-app --test it -- board_narrowed:: item_card:: item_field:: ticket_views docs_ipc:: search_ipc:: mini_board; green app-it $?
C=crates/knobas-search/src/corpus.rs Q=crates/knobas-search/src/sql.rs
swap() { python3 - "$@" <<'PY'
import sys
p, a, b = sys.argv[1:4]; s = open(p).read(); assert s.count(a) >= 1, a; open(p, 'w').write(s.replace(a, b))
PY
}
mutant() { echo "== mutant $1"; git --no-pager diff -U0 -- crates; git diff --quiet -- crates && echo "NOT APPLIED"
  cargo test -p knobas-search --test it -- ticket_keys:: 2>&1 | tee ".scratch/out/$1.log" | grep -E 'test result|FAILED|panicked|^error'; grep -q 'test result: FAILED' ".scratch/out/$1.log" || { echo "SURVIVED $1"; red=1; }; git checkout -q -- crates; }
swap $C 'declares!("fp", ' 'declares!("fsu", '; mutant an-unstored-value-is-not-read
swap $C "(select dp.source_id, dp.kind from " "(select dp.source_id, dp.source_id from "; mutant a-declared-path-is-not-found
swap $Q "{} as kind, \\
                 {} as item_updated_at) i\"" "{} as kind, \\
                 {} - interval '9 days' as item_updated_at) i\""; mutant the-copys-date-is-another
swap $Q "&& (bound.fields.is_empty() || !narrower.fields.is_empty())" "&& bound.fields.is_empty()"; mutant the-mirror-is-joined-again
swap $C "where ip.path <> '[]'::jsonb and \"," "where false and \","; mutant a-parent-project-takes-in-nothing
echo "== all $([ $red = 0 ] && echo green || echo RED)"; exit $red
