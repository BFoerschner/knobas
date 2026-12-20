#!/usr/bin/env bash
# #3172, throwaway: what holds the vacuum back behind a run that failed. The pass says who is open before and after its vacuum.
set -o pipefail
python3 - <<'PY'
p='crates/knobas-sync/src/expired_rows.rs'; s=open(p).read()
probe='''{
            let open: Vec<(i32, String, String, i32, i32, String)> = sqlx::query_as(
                "select pid, backend_type, coalesce(state, '-'), coalesce(age(backend_xid), -1), coalesce(age(backend_xmin), -1), left(coalesce(query, '-'), 70)
                   from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid()").fetch_all(&mut *conn).await?;
            let marks: (i64, i64) = sqlx::query_as("select all_visible, pg_relation_size('sync.item') / 8192 from pg_visibility_map_summary('sync.item')").fetch_one(&mut *conn).await?;
            eprintln!("WHY @WHEN@: marked {marks:?}; here {open:?}");
        }
'''
a="        tokio::select! {\n            biased;\n            () = self.quit.cancelled() => return Ok(()),\n            vacuumed = sqlx::query(MARK)"
assert s.count(a)==1; s=s.replace(a,"        "+probe.replace("@WHEN@","before the vacuum")+a)
a="        let held_back_by = if self.marks_missing(conn).await? {"
assert s.count(a)==1; s=s.replace(a,"        "+probe.replace("@WHEN@","after it")+a)
open(p,'w').write(s)
PY
cargo test -p knobas-sync --test it --no-run 2>&1 | grep -E '^error|Executable'
echo "== under load: the whole binary until the test was red three times, at most fifteen times"
red=0
for n in $(seq 15); do
  cargo test -p knobas-sync --test it > /tmp/o.log 2>&1
  echo "-- time $n: $(grep '^test result' /tmp/o.log)"; grep -E '^test .* FAILED' /tmp/o.log
  if grep -q 'behind_a_run_that_failed.*FAILED' /tmp/o.log; then red=$((red+1)); sed -n '/^---- marked_pages::behind_a_run_that_failed/,/^$/p' /tmp/o.log | grep -E 'WHY|Pages' | cut -c1-1500; fi
  [ $red -lt 3 ] || break
done
echo "== done, red $red times"
