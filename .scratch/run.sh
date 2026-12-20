#!/usr/bin/env bash
# #3212 against a real forgejo: the old test and the new one thirty times each, in turn; then the rest of the clone tests,
# and the new test over a stop that leaves the folder. The forge is started and seeded here and goes with the runner.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 KNOBAS_LIVE_TARGET=local
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
clean() { sed -E 's/[0-9a-f]{32,}/[hex]/g; s/([Tt]oken|password|PASSWORD)[=: ]+[^ ]+/\1 [redacted]/g'; }
BASE=972e98e76d6d2308678e75b5b0ae46e785ad5b64 # main, before the fix; the runner has one commit only
git fetch -q --depth 1 origin $BASE || exit 1
git show $BASE:crates/knobas-app/tests/clone_live.rs > crates/knobas-app/tests/clone_live_old.rs || exit 1
grep -q held_pack crates/knobas-app/tests/clone_live_old.rs && { echo "that is not the old test"; exit 1; }
build() { cargo test --no-run -p knobas-app --test clone_live --test clone_live_old > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -200; exit 1; }; }
build
. testenv/live-lib.sh
# It may end this script itself, so what it says is shown as it comes.
live_session forgejo gitea-live > >(clean) 2>&1 || exit 1
[ -n "${KNOBAS_GITEA_URL:-}" ] || { echo "no forge to ask"; exit 1; }
one() { cargo test -p knobas-app --test "$1" -- --ignored --nocapture --test-threads=1 --exact stopping_a_clone_leaves_nothing_behind > "/tmp/$1.log" 2>&1; }
old=0 new=0 red=0
for n in $(seq 30); do
  one clone_live_old || { old=$((old + 1)); [ $old -gt 1 ] || { echo "-- the old test's first red"; grep -E 'left:|right:|panicked' /tmp/clone_live_old.log | clean | cut -c1-300; }; }
  one clone_live || { new=$((new + 1)); red=1; echo "-- the new test is red, time $n"; tail -25 /tmp/clone_live.log | clean | cut -c1-600; }
done
echo "== red of 30: the old test $old, the new test $new"
grep -o 'stopping after: .*' /tmp/clone_live.log | clean | cut -c1-600
cargo test -p knobas-app --test clone_live -- --ignored --test-threads=1 > /tmp/all.log 2>&1 || { red=1; tail -60 /tmp/all.log | clean; }
echo "== all clone tests"; grep '^test ' /tmp/all.log
python3 -I - <<'PY' || exit 1
p='crates/knobas-app/src/checkout/clone.rs'; s=open(p).read()
a='''            let removed = remove(&target).await;
            clones.release(&repo_id, run_id);
            send(CloneState::Stopped { removed });'''
assert s.count(a)==1
open(p,'w').write(s.replace(a,a.replace('remove(&target).await','true')))
PY
echo "== a stop that leaves the folder and says it is gone"; build
if one clone_live; then echo SURVIVED; red=1; else grep -E 'panicked|^test .*FAILED' /tmp/clone_live.log | clean | cut -c1-300; fi
exit $red
