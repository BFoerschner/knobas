#!/usr/bin/env bash
# #3110 PR 2, its head: the ignored pins the gate does not run, then two mutants of how an author is read,
# which only they can see. Ends red where a pin is red or a mutant survives.
red=0; mkdir -p .scratch/out
pins() { cargo test -p knobas-search --test perf -- --ignored --nocapture --test-threads=1 a_word_with_an_author a_rare_author a_date_that_moves the_match_set_is_not the_saved_lists_are_read > ".scratch/out/$1.log" 2>&1; }
echo "== clippy"; cargo clippy -p knobas-search --all-targets --all-features -- -D warnings > .scratch/out/clippy.log 2>&1; code=$?; grep -E -A8 "^(error|warning)" .scratch/out/clippy.log | head -40; echo "exit $code"; [ $code = 0 ] || red=1
echo "== head"; pins head; code=$?; grep -E 'buffers|docs:|test result|panicked|allowed|^error' .scratch/out/head.log | cut -c1-200; echo "exit $code"; [ $code = 0 ] || red=1
mutant() {
  python3 - "$2" "$3" <<'PY'
import sys
p = 'crates/knobas-search/src/lib.rs'; s = open(p).read(); assert s.count(sys.argv[1]) == 1; open(p, 'w').write(s.replace(sys.argv[1], sys.argv[2]))
PY
  echo "== mutant $1"; git --no-pager diff -U0 -- crates; git diff --quiet -- crates && { echo "NOT APPLIED"; red=1; }
  cargo test -p knobas-search --test perf -- --ignored --nocapture a_rare_author > ".scratch/out/$1.log" 2>&1
  grep -E 'docs:|buffers of|test result|allowed|^error' ".scratch/out/$1.log" | cut -c1-200
  grep -q 'test result: FAILED' ".scratch/out/$1.log" || { echo "SURVIVED $1"; red=1; }; git checkout -q -- crates; }
mutant few-items-ask-the-copy 'corpus::Written::Few => Some(stored.by_their_items()),' 'corpus::Written::Few => Some(stored),'
mutant an-unknown-name-asks-the-copy 'corpus::Written::Nothing => None,' 'corpus::Written::Nothing => Some(stored),'
echo "== all $([ $red = 0 ] && echo green || echo RED)"; exit $red
