#!/usr/bin/env bash
# #3235: the app's tests of removals, keep times and expiry, four mutants, then clippy and the docs.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
(cargo fmt --all --check && just docs-check && just shell) > /tmp/q.log 2>&1 || { cat /tmp/q.log; exit 1; }; echo "format, docs, shell: exit 0"
just wasm-fixture > /tmp/w.log 2>&1 || { tail -40 /tmp/w.log; exit 1; }
cargo test --no-run -p knobas-app > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -200; exit 1; }
cargo test --no-fail-fast -p knobas-app > /tmp/t.log 2>&1; code=$?
grep -E '^test result: .* [1-9][0-9]* passed|FAILED|^test external_yard' /tmp/t.log; echo "knobas-app: exit $code"
[ $code -eq 0 ] || { grep -A20 '^---- ' /tmp/t.log | cut -c1-300 | head -150; exit 1; }
red=0 F=crates/knobas-app/src/sources/crud.rs
mutant() { # <name> <from> <to>
  python3 -I -c 'import sys
p,a,b=sys.argv[1:]; s=open(p).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(p,"w").write(s.replace(a,b))' $F "$2" "$3" || { red=1; return; }
  echo "== $1"; git diff -U0 -- $F | grep '^[-+][^-+]'
  if cargo test --no-fail-fast -p knobas-app --test it -- external_yard:: sources_crud:: > /tmp/m.log 2>&1; then echo SURVIVED; red=1
  else grep -E '^test .*FAILED$|^error\[|could not compile' /tmp/m.log; grep -qE '^error\[|could not compile' /tmp/m.log && red=1; fi
  git checkout -q -- $F
}
mutant "the times go though the items stay, as before" '    if purge_items {
        knobas_sync::expiry::forget' '    if true {
        knobas_sync::expiry::forget'
mutant "the times never go" '    if purge_items {
        knobas_sync::expiry::forget' '    if false {
        knobas_sync::expiry::forget'
mutant "a new source finds the old times" 'where key = $1 and not exists' 'where false and key = $1 and not exists'
mutant "an added source always starts without" '"delete from knobas.setting
          where key = $1 and not exists (select 1 from sync.item where source_id = $2)",' '"delete from knobas.setting where key = $1 and $2 <> $1",'
just clippy > /tmp/c.log 2>&1; code=$?; echo "clippy: exit $code"; [ $code -eq 0 ] || { cat /tmp/c.log; red=1; }
exit $red
