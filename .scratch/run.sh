#!/usr/bin/env bash
# #3212 without a server: the local clone tests, a mutant of the stop that comes too late, then clippy.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
red=0
cargo fmt --all --check || exit 1
(just test-layout && just test-clock && just shell) > /tmp/q.log 2>&1 || { cat /tmp/q.log; exit 1; }; echo "layout, clock, shell: exit 0"
cargo test --no-run -p knobas-app --test it --test clone_live > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -200; exit 1; }
clones() { cargo test --no-fail-fast -p knobas-app --test it -- clone_ipc; }
clones > /tmp/t.log 2>&1; code=$?; grep '^test ' /tmp/t.log; echo "unchanged: exit $code"
[ $code -eq 0 ] || { grep -A30 '^---- ' /tmp/t.log | head -150; exit 1; }
P=crates/knobas-app/tests/held_pack/mod.rs
pack() { cargo test -p knobas-app --test clone_live; }
pack > /tmp/p.log 2>&1; code=$?; grep '^test ' /tmp/p.log; echo "the pack's test: exit $code"
[ $code -eq 0 ] || { grep -A30 '^---- ' /tmp/p.log | head -60; exit 1; }
python3 -I - <<'PY' || exit 1
p='crates/knobas-app/tests/held_pack/mod.rs'; s=open(p).read(); a='if digits > 0 => Some(digits + 4)'
assert s.count(a)==1; open(p,'w').write(s.replace(a,'if digits > 0 => Some(0)'))
PY
echo "== the pack is looked for as if no chunk ended inside it"; git diff -U0 -- $P | grep '^[-+][^-+]'
if pack > /tmp/m.log 2>&1; then echo SURVIVED; red=1; else grep -E '^test .*FAILED$|^error' /tmp/m.log; grep -q '^test .*a_pack_is_found.*FAILED' /tmp/m.log || red=1; fi
git checkout -q -- $P
C=crates/knobas-app/src/checkout/clone.rs
python3 -I - <<'PY' || exit 1
p='crates/knobas-app/src/checkout/clone.rs'; s=open(p).read()
a='''        let Some(entry) = running.get_mut(&repo_id) else {
            return Ok(CloneAnswer::NotCloning);'''
assert s.count(a)==1
open(p,'w').write(s.replace(a,a.replace('CloneAnswer::NotCloning','CloneAnswer::Stopped { path: String::new(), removed: true }')))
PY
echo "== a stop that came too late says it stopped the clone"; git diff -U0 -- $C | grep '^[-+][^-+]'
if clones > /tmp/m.log 2>&1; then echo SURVIVED; red=1; else grep -E '^test .*FAILED$|^error' /tmp/m.log; grep -q '^test .*a_stop_after_the_clone_ended.*FAILED' /tmp/m.log || red=1; fi
git checkout -q -- $C
just clippy > /tmp/c.log 2>&1; code=$?; echo "clippy: exit $code"; [ $code -eq 0 ] || { cat /tmp/c.log; red=1; }
exit $red
