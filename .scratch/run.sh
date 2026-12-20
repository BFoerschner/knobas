#!/usr/bin/env bash
# #3172: a server for each of the new tests. Does it build, is the file green three times, does a killed binary leave anything, does the test of the
# newest id catch its mutant. For Linux and macOS.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; uname -sm
cat > /tmp/mut.py <<'PY'
import sys
E="crates/knobas-sync/src/expired_rows.rs"; C="crates/knobas-sync/src/scheduler.rs"
OFF="greatest(f.pages - m.all_visible, abs(c.relallvisible - m.all_visible)) as off"
CALL="if let Err(error) = self.mark_where_due(conn, held, deletes).await {"
M={
 "a:without-the-step-as-before":[(E,CALL,"if held && !held && let Err(error) = self.mark_where_due(conn, held, deletes).await {")],
 "a:asks-the-dead-rows":[(E,OFF,"(select s.n_dead_tup from pg_stat_user_tables s where s.relid = c.oid) as off")],
 "a:asks-the-planner-alone":[(E,OFF,"(f.pages - c.relallvisible) as off")],
 "a:asks-the-map-alone":[(E,OFF,"(f.pages - m.all_visible) as off")],
 "a:analyzes-only":[(E,'const MARK: &str = "vacuum (analyze) sync.item";','const MARK: &str = "analyze sync.item";')],
 "a:vacuums-only":[(E,'const MARK: &str = "vacuum (analyze) sync.item";','const MARK: &str = "vacuum sync.item";')],
 "a:vacuums-the-copies-too":[(E,'const MARK: &str = "vacuum (analyze) sync.item";','const MARK: &str = "vacuum (analyze) sync.item, sync.item_search";')],
 "a:the-run-awaits-it":[(C,"        self.expired_rows.request();\n        let ending","        self.expired_rows.request();\n        self.expired_rows.idle().await;\n        let ending")],
 "a:only-a-run-that-went-well-asks":[(C,"        self.expired_rows.request();\n        let ending","        if result.outcome == SyncOutcome::Ok {\n            self.expired_rows.request();\n        }\n        let ending")],
 "b:vacuums-at-every-pass-beside-a-run":[(E,'select exists(select from pg_stat_activity a\n  where a.pid = $1 and a.xact_start = $2)','select false and exists(select from pg_stat_activity a\n  where a.pid = $1 and a.xact_start = $2)')],
 "b:lists-no-holder":[(E,"and a.xact_start is not null\n    and greatest","and a.xact_start is null\n    and greatest")],
 "b:waits-for-the-connection-not-the-transaction":[(E,"where a.pid = $1 and a.xact_start = $2)","where a.pid = $1 and $2 is not null)")],
 "b:no-least-number":[(E,"select off >= $1 and off","select $1 > 0 and off")],
 "b:no-share":[(E,"and off >= $2 * pages","and $2 > 0")],
 "b:a-high-share":[(E,"    share: 0.02,\n};","    share: 0.5,\n};")],
 "b:a-high-number":[(E,"    at_least: 1_000,\n","    at_least: 5_000,\n")],
 "a:the-tick-asks-for-none":[(C,"        if inner.expired_rows.held_back() {","        if inner.cancel.is_cancelled() && inner.expired_rows.held_back() {")],
 "b:remembers-who-began-later":[(E,"> age($1::bigint::text::xid8::xid)","> age($1::bigint::text::xid8::xid) - 1000000")],
 "b:forgets-when-it-first-tried":[(E,"            Some(Waiting::For { before, .. }) => before,\n            Some(Waiting::OneMore) | None => {","            _ => {")],
 "b:no-tie-break":[(E,"desc,\n           age(a.backend_xid) desc nulls last","desc")],
 "b:the-last-finished-id-and-one":[(E,"select x.seen::text::bigint + age(x.seen::xid)","select x.seen::text::bigint")],
 "a:leaves-the-deleted-rows-when-the-marks-came":[(E,"        if held && self.waiting().is_none() {","        if held && !held && self.waiting().is_none() {")],
 "b:leaves-out-a-later-snapshot":[(E,"    and greatest(age(a.backend_xid), age(a.backend_xmin)) > age(","    and age(a.backend_xid) > age(")],
 "a:forgets-a-pass-without-a-connection":[(E,"self.inner.waiting().is_some() || self.inner.in_full.load(Ordering::Acquire)","self.inner.waiting().is_some()")],
 "a:a-tick-starts-over":[(E,"        if !in_full && self.waiting().is_none() {","        if !in_full && self.quit.is_cancelled() {")],
 "a:a-failed-vacuum-is-tried-for-ever":[(E,"                    return Ok(Marks::Missing(beside));","                    self.wait_for(Some(Waiting::OneMore));\n                    return Ok(Marks::Untouched);")],
 "a:the-quit-waits-for-the-deletes-vacuum":[(E,"        if self.quit.is_cancelled() {\n            return Ok(());\n        }\n        if let Err(error) = self.mark_where_due","        if let Err(error) = self.mark_where_due")],
 "a:the-tick-leaves-out-the-one-more":[(E,"self.inner.waiting().is_some() ||","matches!(self.inner.waiting(), Some(Waiting::For { .. })) ||")],
 "b:keeps-a-holder-when-the-marks-are-there":[(E,"            Ok(false) => return Ok(Marks::Settled),","            Ok(false) => return Ok(Marks::Untouched),")],
 "b:waits-for-the-first-to-begin":[(E,"order by greatest(age(a.backend_xid), age(a.backend_xmin)) desc,\n           age(a.backend_xid) desc nulls last","order by a.xact_start")],
 "b:a-quit-does-not-cut-the-vacuum":[(E,"            () = self.quit.cancelled() => return Ok(Marks::Untouched),\n            vacuumed = sqlx::query(MARK)","            () = std::future::pending::<()>() => return Ok(Marks::Untouched),\n            vacuumed = sqlx::query(MARK)")],
 "b:ignores-the-quit":[(E,"        if self.quit.is_cancelled() {\n            return Ok(());\n        }\n        // A tick during","        // A tick during"),(E,"        if self.quit.is_cancelled() {\n            return Ok(());\n        }\n        if let Err(error) = self.mark_where_due","        if let Err(error) = self.mark_where_due"),(E,"            () = self.quit.cancelled() => return Ok(Marks::Untouched),\n            vacuumed = sqlx::query(MARK)","            () = std::future::pending::<()>() => return Ok(Marks::Untouched),\n            vacuumed = sqlx::query(MARK)")],
 "b:again-behind-the-deletes-vacuum":[(E,"let vacuumed = deletes == DeletesVacuum::Made;","let vacuumed = deletes == DeletesVacuum::Made && held;")],
 "b:forgets-what-the-deletes-vacuum-left":[(E,"        if vacuumed {\n            return Ok(Marks::Missing(beside));","        if vacuumed {\n            return Ok(Marks::Settled);")],
 "b:the-deletes-vacuum-does-not-look-at-the-holder":[(E,"        let deletes = if held {\n","        let deletes = if held && !held {\n")],
 "b:never-asks-again":[(E,"            _ => Some(beside.unwrap_or(Waiting::OneMore)),","            _ => beside,")],
 "b:asks-for-ever":[(E,"            Some(Waiting::OneMore) => None,\n","")],
 "a:no-ceiling":[(E,"            _ if fruitless >= FRUITLESS_AT_MOST => None,\n","")],
 "a:a-tick-starts-the-count-again":[(E,"        let (deleted, ended) = if in_full {\n            self.fruitless.store(0, Ordering::Relaxed);","        self.fruitless.store(0, Ordering::Relaxed);\n        let (deleted, ended) = if in_full {")],
 "a:a-run-does-not-start-the-count-again":[(E,"            self.fruitless.store(0, Ordering::Relaxed);\n","")],
 "a:the-deletes-vacuum-does-not-count":[(E,"let fruitless = self.fruitless.fetch_add(1, Ordering::Relaxed) + 1;","let one = u32::from(!vacuumed);\n        let fruitless = self.fruitless.fetch_add(one, Ordering::Relaxed) + one;")],
 "b:a-failed-vacuum-does-not-count":[(E,"                    return Ok(Marks::Missing(beside));","                    self.wait_for(Some(beside.unwrap_or(Waiting::OneMore)));\n                    return Ok(Marks::Untouched);")],
 "b:a-pass-without-a-vacuum-counts":[(E,"        if held {\n            return Ok(Marks::Untouched);","        if held {\n            self.fruitless.fetch_add(1, Ordering::Relaxed);\n            return Ok(Marks::Untouched);")],
 "b:no-vacuum-of-the-mirror-behind-the-deletes-that-failed":[(E,"let vacuumed = deletes == DeletesVacuum::Made;","let vacuumed = deletes != DeletesVacuum::NotDue;")],
 "a:an-error-behind-the-vacuum-does-not-count":[(E,"            Err(error) if deletes != DeletesVacuum::NotDue => {","            Err(error) if deletes != DeletesVacuum::NotDue && held => {")],
 "b:marks-that-cannot-be-asked-for-are-taken-for-there":[(E,"after a vacuum failed\");\n                true","after a vacuum failed\");\n                false")],
 "b:the-failed-one-counts-beside-it":[(E,"let fruitless = self.fruitless.fetch_add(1, Ordering::Relaxed) + 1;","let many = 1 + u32::from(deletes == DeletesVacuum::Failed);\n        let fruitless = self.fruitless.fetch_add(many, Ordering::Relaxed) + many;")],
 "a:a-run-leaves-the-owed-try":[(E,"            if matches!(self.waiting(), Some(Waiting::OneMore)) {","            if deleted_nothing() && matches!(self.waiting(), Some(Waiting::OneMore)) {"),(E,"/// What one batch did.\n","fn deleted_nothing() -> bool {\n    false\n}\n\n/// What one batch did.\n")],
 "a:an-error-counts-behind-a-failed-vacuum-alone":[(E,"            Err(error) if deletes != DeletesVacuum::NotDue => {","            Err(error) if deletes == DeletesVacuum::Failed => {")],
 "a:an-error-behind-the-marks-own-vacuum-is-handed-on":[(E,"                tracing::warn!(%error, \"asking for the marks after a vacuum failed\");\n                true\n","                return Err(error);\n")],
 "b:creates-no-extension":[(E,'sqlx::query("create extension if not exists pg_visibility")','sqlx::query("select \'pg_visibility\'::regnamespace")')],
}
if sys.argv[1]=="list":
    print("\n".join(k for k in M if k.startswith(sys.argv[2]))); sys.exit()
for path,old,new in M[sys.argv[1]]:
    s=open(path).read()
    if s.count(old)!=1: sys.exit(f"NOT APPLIED: {s.count(old)} places for {old[:60]!r}")
    open(path,"w").write(s.replace(old,new))

PY
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; exit 1; }
grep Executable /tmp/build.log
exe=$PWD/$(sed -n 's/.*(\(.*\)).*/\1/p' /tmp/build.log | tail -1); [ -x "$exe" ] || { echo "== no binary: $exe"; exit 1; }
want=$(grep -c '^#\[tokio::test' crates/knobas-sync/tests/it/marked_pages.rs)

unset KNOBAS_TEST_DB_URL; export RUST_TEST_THREADS=4
tmp=${TMPDIR:-/tmp}; tmp=${tmp%/}
supervisors() { ps ax -o command= | grep -c '[k]nobas-test-supervisor .*-own-'; }
servers() { ps ax -o command= | grep -c '[p]ostgres.* -D .*knobas-test-.*-own-'; }
segments() { ipcs -m | grep -c '0x'; }
left() { ls -d "$tmp"/knobas-test-*-own-* 2>/dev/null | wc -l | tr -d ' '; }
watch() { most=0; seg=0; while :; do n=$(servers); [ "$n" -gt "$most" ] && most=$n; n=$(segments); [ "$n" -gt "$seg" ] && seg=$n; echo "$most $seg" > /tmp/most; sleep 0.1; done; }
bad=0; before=$(segments); echo "before: $(servers) servers, $before segments, $(left) folders and locks"
for n in 1 2 3; do
  watch & w=$!; s=$(python3 -c 'import time; print(int(time.time()*1000))')
  ( cd crates/knobas-sync && exec "$exe" marked_pages </dev/null ) > /tmp/o.log 2>&1 || bad=1
  ms=$(( $(python3 -c 'import time; print(int(time.time()*1000))') - s )); kill $w; wait $w 2>/dev/null
  echo "== the file, time $n: $ms ms, $(grep '^test result' /tmp/o.log | cut -c1-70), most servers and segments at one time: $(cat /tmp/most); afterwards $(servers) servers, $(segments) segments, $(left) folders and locks"
  grep -q "^test result: ok. $want passed" /tmp/o.log || bad=1
  [ "$(servers)" = 0 ] && [ "$(segments)" = "$before" ] && [ "$(left)" = 0 ] || { echo "-- SOMETHING IS LEFT"; ls -d "$tmp"/knobas-test-* 2>/dev/null; bad=1; }
  sed -n '/^failures:$/,$p' /tmp/o.log; grep -E 'supervisor|^warning|^test_util' /tmp/o.log | head
done
echo "== the binary killed with kill -9, at many moments of its run"
own() { ps ax -ww -o command= | grep -v grep | grep -c 'knobas-test-[0-9]*-own-'; }
gone() { [ "$(own)" = 0 ] && [ "$(segments)" = "$before" ] && [ "$(left)" = 0 ]; }
initdbs() { ps ax -ww -o command= | grep -v grep | grep -c 'initdb.*-own-'; }
starts() { ps ax -ww -o command= | grep -v grep | grep -c 'pg_ctl.*start.*-own-'; }
killed() { # killed <name> <what is asked until it answers a number of at least> <the number>
  ( cd crates/knobas-sync && exec "$exe" marked_pages </dev/null ) > /tmp/k.log 2>&1 & pid=$!
  if [ "$2" = sleep ]; then sleep "$3"; else for _ in $(seq 3000); do [ "$($2)" -ge "$3" ] && break; kill -0 $pid 2>/dev/null || break; sleep 0.01; done; fi
  kill -0 $pid 2>/dev/null || { echo "-- $1: the run was over before"; bad=1; }
  kill -9 $pid; at="$(servers) servers, $(initdbs) initdb, $(starts) pg_ctl start, $(left) folders and locks"; wait $pid 2>/dev/null; t=$SECONDS
  for _ in $(seq 900); do gone && break; sleep 0.1; done
  if gone; then echo "$1: at the kill $at; nothing left after $((SECONDS-t)) s"; else echo "-- $1: at the kill $at; STILL THERE: $(own) processes, $(segments) segments, $(left) folders and locks"; ls -d "$tmp"/knobas-test-*; ps ax -ww -o pid=,command= | grep -v grep | grep 'knobas-test'; bad=1; fi
}
killed "its first folder" left 1
for n in 1 2 3; do killed "an initdb running, $n" initdbs 1; done
for n in 1 2 3 4 5; do killed "a pg_ctl start running, $n" starts 1; done
killed "the first server" servers 1
for n in 1 2 3; do killed "four servers, $n" servers 4; done
for s in 0.2 0.4 0.6 0.8 1 1.2 1.4 1.6 1.8 2 2.5 3 4 5 7; do killed "after $s s" sleep $s; done
echo "== the mutant of the newest id, the whole file three times"
python3 /tmp/mut.py b:the-last-finished-id-and-one || exit 1
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || exit 1
for n in 1 2 3; do
  ( cd crates/knobas-sync && exec "$exe" marked_pages </dev/null ) > /tmp/o.log 2>&1 && { echo "-- SURVIVED"; bad=1; }
  echo "time $n: $(grep '^test result' /tmp/o.log | cut -c1-70)"; grep -E '^test .* FAILED' /tmp/o.log
  grep -q '^test marked_pages::a_holder_with_the_newest_id_is_waited_for .*FAILED' /tmp/o.log || bad=1
done
echo "== bad $bad"; exit $bad
