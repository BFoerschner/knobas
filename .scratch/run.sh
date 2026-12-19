#!/usr/bin/env bash
# Why page_channels' held-write test found the channel stopped: the old helper and the new one, as they are, with the
# run's row closed 5 s before its source is let go, and on a loaded runner. Over the commit this runs on.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
FIX=e14b8e4f5ecfffb745be3a1a4ba468d2f4ad7254
T=page_channels::a_channel_write_whose_channel_changed_after_it_was_queued_is_held
F=crates/knobas-app/tests/it/page_channels.rs
red=0; ran=0
git fetch -q --depth 1 origin "$FIX" || { echo "NO FIX FETCHED"; exit 1; }
git show "$FIX:$F" > /tmp/new.rs; cp "$F" /tmp/old.rs
cat > /tmp/patch.py <<'PY'
p='crates/knobas-sync/src/scheduler.rs'; s=open(p).read()
def put(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
a='''        tracing::warn!(source_id, run_id, %error, "the run finished, but its log row did not close");
    }
'''
put(a,a+'''    if let Ok(ms) = std::env::var("PROVE_LATE_MS") {
        tokio::time::sleep(std::time::Duration::from_millis(ms.parse().unwrap())).await;
    }
''')
put('        settle(&self.deps, source_id, run_id, result).await;','        let prove_at = std::time::Instant::now();\n        settle(&self.deps, source_id, run_id, result).await;')
put('            watchers.close(ending);','            println!("WINDOW run {run_id}: {} ms from closing its row to letting the source go", prove_at.elapsed().as_millis());\n            watchers.close(ending);')
open(p,'w').write(s)
p='/tmp/old.rs'; s=open(p).read()
i=s.index("pub(crate) async fn synced_source("); j=s.index("\n}\n",i)
s=s[:j]+'''
    let row: (Option<String>, Option<String>, i64) = sqlx::query_as("select outcome, error, upserted from knobas.sync_run where id = $1")
        .bind(run).fetch_one(&state.pool).await.unwrap();
    println!("NAMED run {run}: {row:?}");'''+s[j:]
open(p,'w').write(s)
PY
python3 /tmp/patch.py || { echo "NOT PATCHED"; exit 1; }
one() { cargo test -p knobas-app --test it -- --exact "$T" --nocapture 2>&1 | grep -E '^(NAMED|WINDOW)|panicked|left:|right:|the schedule|the sync of|^never|^test result'; }
expect() { # what, pass|fail, then the command
  local what=$1 want=$2; shift 2; echo "== $what (expected to $want)"
  "$@" > /tmp/part.log 2>&1; cat /tmp/part.log; ran=$((ran + 1))
  if [ "$want" = fail ]; then grep -q 'test result: FAILED' /tmp/part.log && grep -q 'the schedule ran it again' /tmp/part.log || { echo "NOT AS EXPECTED"; red=1; }
  else grep -q 'test result: ok. 1 passed' /tmp/part.log || { echo "NOT AS EXPECTED"; red=1; }; fi; }
loaded() { # what: 30 rounds with three times as many busy processes as cores
  echo "== $1, loaded, 30 rounds"; local i bad=0 joined=0 pids= n=$(( $(nproc) * 3 ))
  for i in $(seq $n); do yes > /dev/null & pids="$pids $!"; done
  for i in $(seq 30); do one > /tmp/round.log 2>&1; grep -q 'test result: ok. 1 passed' /tmp/round.log || { bad=$((bad + 1)); cat /tmp/round.log; }
    [ "$(grep -o '^NAMED run [0-9]*' /tmp/round.log | sort | uniq -d | wc -l)" = 0 ] || joined=$((joined + 1)); grep -h '^WINDOW' /tmp/round.log >> /tmp/windows.log; done
  kill $pids; wait $pids 2>/dev/null; ran=$((ran + 1)); echo "LOADED $1: $bad of 30 failed, in $joined the second sync was the first run again"; BAD=$bad; }
cp /tmp/old.rs "$F"; echo "== build, old helper"; cargo test -p knobas-app --test it --no-run || { echo "NOT BUILT"; exit 1; }
expect "old helper" pass one
PROVE_LATE_MS=5000 expect "old helper, the source let go 5 s late" fail env PROVE_LATE_MS=5000 bash -c "$(declare -f one); T=$T; one"
: > /tmp/windows.log; loaded "old helper"
sort -t: -k2 -n /tmp/windows.log | sed -n '1p;$p' | sed 's/^/LOADED shortest and longest /'
cp /tmp/new.rs "$F"; echo "== build, new helper"; cargo test -p knobas-app --test it --no-run || { echo "NOT BUILT"; exit 1; }
expect "new helper" pass one
PROVE_LATE_MS=5000 expect "new helper, the source let go 5 s late" pass env PROVE_LATE_MS=5000 bash -c "$(declare -f one); T=$T; one"
loaded "new helper"; [ "$BAD" = 0 ] || red=1
echo "== every test that syncs through the helper"; cargo test -p knobas-app --test it -- page_channels:: page_forms:: bulk_writes:: page_recovery:: external_docs:: 2>&1 | grep -E '^test |panicked|^test result'; code=$?
ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1
[ $ran = 7 ] || red=1
echo "== $ran of 7 parts ran, all $([ $red = 0 ] && echo as expected || echo NOT AS EXPECTED)"; exit $red
