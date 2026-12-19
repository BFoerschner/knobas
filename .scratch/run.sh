#!/usr/bin/env bash
# #3127, the fix: clippy, the nine tests over the old engine (seven must fail, each for its own reason) and over the new
# one (all pass, also 20 times on a loaded runner), the crate's other tests, then eleven mutants. Over the commit this runs on.
set -o pipefail
export CARGO_TERM_COLOR=never
S=crates/knobas-sync/src/scheduler.rs
red=0; ran=0
NEW="a_sync_asked_for_while_a_run_is_closed_gets_a_run_of_its_own two_presses_while_a_run_is_being_closed_share_one_run two_syncs_after_a_write_while_a_run_is_being_closed_share_one_run a_backfill_pressed_while_a_run_is_being_closed_is_logged_as_one a_tick_while_a_run_is_being_closed_starts_nothing a_first_sync_asked_about_while_it_is_being_closed_is_told_its_ending_once a_quit_while_a_press_waits_refuses_it_and_opens_no_row a_source_deleted_while_a_press_waits_is_unknown_to_it a_deleted_sources_run_ending_leaves_the_new_sources_run_to_be_joined"
part() { ran=$((ran + 1)); echo "== part $ran: $1"; }
bad() { echo "NOT AS EXPECTED: $1"; red=1; }
build() { cargo test -p knobas-sync --test scheduler_loop --no-run > /tmp/build.log 2>&1 || { grep -E '^error' -A12 /tmp/build.log | head -60; echo "NOT BUILT: $1"; exit 1; }; }
tests() { cargo test -p knobas-sync --test scheduler_loop -- --exact "$@" > /tmp/t.log 2>&1; }
cp "$S" /tmp/new.rs
OLD=b8e5293739750a17ea5d22156cc4dce331320cb1
git fetch -q --depth 1 origin "$OLD" && git show "$OLD:$S" > /tmp/old.rs
grep -q 'verdict_in' /tmp/new.rs || { echo "THE FIX IS NOT HERE"; exit 1; }
[ -s /tmp/old.rs ] && ! grep -q 'verdict_in' /tmp/old.rs || { echo "NO OLD ENGINE"; exit 1; }

part "clippy"; cargo clippy -p knobas-sync --all-targets -- -D warnings 2>&1 | grep -E '^(error|warning: unused)|-->|Finished' | head -40; [ "${PIPESTATUS[0]}" = 0 ] || bad clippy

part "the old engine: seven of the nine fail"
cp /tmp/old.rs "$S"; build "old engine"; tests $NEW
grep -E '^test |^test result' /tmp/t.log; grep -A1 'panicked at crates/knobas-sync/tests' /tmp/t.log
grep -q 'test result: FAILED. 2 passed; 7 failed' /tmp/t.log || bad "seven should fail"
grep -q 'it was handed the run that had read the source before it asked' /tmp/t.log || bad "not red for the defect"
grep -q 'a_deleted_sources_run_ending_leaves_the_new_sources_run_to_be_joined ... ok' /tmp/t.log && grep -q 'two_syncs_after_a_write_while_a_run_is_being_closed_share_one_run ... ok' /tmp/t.log || bad "these two hold on the old engine too"

part "the new engine: the whole file"
cp /tmp/new.rs "$S"; touch "$S"; build "new engine"
cargo test -p knobas-sync --test scheduler_loop > /tmp/t.log 2>&1; code=$?; grep -E '^test |panicked|^test result' /tmp/t.log
[ $code = 0 ] && grep -q 'test result: ok. 28 passed; 0 failed' /tmp/t.log || bad "28 should pass"

part "the nine, 20 rounds with three busy processes a core"
pids=; for i in $(seq $(($(nproc) * 3))); do yes > /dev/null & pids="$pids $!"; done
fell=0; for i in $(seq 20); do tests $NEW && grep -q 'test result: ok. 9 passed' /tmp/t.log || { fell=$((fell + 1)); tail -40 /tmp/t.log; }; done
kill $pids; wait $pids 2> /dev/null; echo "LOADED: $fell of 20 rounds failed"; [ $fell = 0 ] || bad loaded

part "every other test of the crate"
cargo test -p knobas-sync 2>&1 | grep -E 'FAILED|panicked|^test result|^error'; [ "${PIPESTATUS[0]}" = 0 ] || bad "the crate"

[ $red = 0 ] || { echo "== the head is red, no mutants"; exit 1; }
cat > /tmp/mutate.py <<'PY'
import sys
p='crates/knobas-sync/src/scheduler.rs'; s=open('/tmp/new.rs').read()
MARK=s[s.index("        if let Some(entry) = self\n            .claims\n            .lock()\n            .await\n            .runs\n            .get_mut(source_id)\n            .filter(|entry| entry.watchers.run_id() == run_id)\n"):]
MARK=MARK[:MARK.index("entry.verdict_in = true;\n        }\n")+len("entry.verdict_in = true;\n        }\n")]
SETTLE="        settle(&self.deps, source_id, run_id, result).await;\n"
M={
 "press-joins": [("        self.verdict_in\n            && match trigger {","        self.verdict_in && std::hint::black_box(false)\n            && match trigger {")],
 "ticker-waits": [("SyncTrigger::Schedule => false,\n                SyncTrigger::FirstRun => asks","SyncTrigger::Schedule => true,\n                SyncTrigger::FirstRun => asks")],
 "backfill-joins": [("SyncTrigger::Manual | SyncTrigger::Backfill => true,\n            }","SyncTrigger::Manual => true,\n                SyncTrigger::Backfill => false,\n            }")],
 "retry-joins": [("asks_for_the_first_sync && self.first_run_claimed,","false,")],
 "first-sync-waits": [("asks_for_the_first_sync && self.first_run_claimed,","asks_for_the_first_sync,")],
 "callers-sink-on-the-old-run": [("                    let (sink, ended) = RunEnded::sink();\n                    (entry","                    let (sink, ended) = RunEnded::sink();\n                    entry.watchers.attach(progress.clone());\n                    (entry")],
 "marked-by-source": [(".filter(|entry| entry.watchers.run_id() == run_id)\n        {\n            entry.verdict_in",".filter(|_| true)\n        {\n            entry.verdict_in")],
 "quit-not-heard": [("                () = self.cancel.cancelled() => return Err(TriggerError::ShuttingDown),\n                _ = ended","                _ = ended")],
 "stands-aside-when-over": [("            !self.verdict_in\n                && !aside","            !aside")],
 "waited-for-run-taken-for-stale": [("_ = ended => waited = true,","_ = ended => waited = false,")],
 "marked-after-the-row": [(MARK+SETTLE,SETTLE+MARK)],
}
if sys.argv[1]=="list": print(*M); sys.exit()
for a,b in M[sys.argv[1]]:
    assert s.count(a)==1,(sys.argv[1],a,s.count(a)); s=s.replace(a,b)
open(p,'w').write(s)
PY
killed=0; all=0
for m in $(python3 /tmp/mutate.py list); do
  all=$((all + 1)); python3 /tmp/mutate.py "$m" || { echo "MUTANT $m NOT APPLIED"; red=1; continue; }
  build "mutant $m"; tests $NEW; code=$?
  if [ $code != 0 ] && grep -q '^test result: FAILED' /tmp/t.log; then killed=$((killed + 1)); echo "KILLED $m by $(grep -E '^test .*FAILED' /tmp/t.log | awk '{print $2}' | tr '\n' ' ')"; else echo "SURVIVED $m"; fi
done
part "mutants: $killed of $all killed"; [ $all = 11 ] && [ $killed = 11 ] || bad mutants
[ $ran = 6 ] || bad "$ran parts ran"
echo "== $ran of 6 parts ran, all $([ $red = 0 ] && echo as expected || echo NOT AS EXPECTED)"; exit $red
