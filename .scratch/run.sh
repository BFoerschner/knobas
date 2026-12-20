#!/usr/bin/env bash
# #3118's reading: format, docs, guards and knobas-search whole, then its suite under load six times more, then clippy.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
(cargo fmt --all --check && just docs-check && just test-clock && just test-layout) > /tmp/q.log 2>&1 || { cat /tmp/q.log; exit 1; }; echo "format, docs, clock, layout: exit 0"
cargo test --no-run -p knobas-search > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/b.log | head -200; exit 1; }
red=0
cargo test --no-fail-fast -p knobas-search > /tmp/t.log 2>&1; code=$?; echo "== whole: exit $code"; grep -aE '^test result: .* [1-9][0-9]* passed|FAILED' /tmp/t.log
[ $code -eq 0 ] || { red=1; grep -a -A12 '^---- ' /tmp/t.log | cut -c1-400 | head -80; }
for i in 1 2 3 4 5 6; do
  RUST_TEST_THREADS=24 cargo test -p knobas-search --test it -- --nocapture > /tmp/l.log 2>&1; code=$?
  echo "== under load $i: exit $code, the differences: $(grep -aoE '\[-?[0-9]+, -?[0-9]+, -?[0-9]+\] for what vouches' /tmp/l.log | sort | uniq -c | sort -rn | head -8 | tr -s ' ' | paste -sd';' -)"
  [ $code -eq 0 ] || { red=1; grep -aE 'FAILED|panicked' /tmp/l.log | cut -c1-300 | head; }
done
just clippy > /tmp/c.log 2>&1; code=$?; echo "clippy: exit $code"; [ $code -eq 0 ] || { cat /tmp/c.log; red=1; }
exit $red
