#!/usr/bin/env bash
# #3172, throwaway, on the test code that was red (66822943d): why a_run_is_over_before_its_pages_are_marked has 1,300 of 1,301 pages marked.
set -uo pipefail
python3 - <<'PY'
p='crates/knobas-sync/src/expired_rows.rs'; s=open(p).read()
WHO='''"select format('%s | %s | %s | %s | xid age %s | xmin age %s | since %s | %s', pid, backend_type, application_name, coalesce(state, '-'),
                    coalesce(age(backend_xid)::text, '-'), coalesce(age(backend_xmin)::text, '-'), coalesce(xact_start::time(3)::text, '-'), left(coalesce(query, '-'), 90))
               from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid() and (xact_start is not null or backend_xmin is not null)"'''
MAP='''"select format('%s of %s pages marked, planner %s, %s dead, inserted %s updated %s deleted %s', m.all_visible, pg_relation_size(c.oid) / 8192, c.relallvisible, s.n_dead_tup, s.n_tup_ins, s.n_tup_upd, s.n_tup_del)
               from pg_class c join pg_stat_user_tables s on s.relid = c.oid, lateral pg_visibility_map_summary(c.oid::regclass) m where c.oid = 'sync.item'::regclass"'''
a="        tokio::select! {\n            biased;\n            () = self.quit.cancelled() => return Ok(()),\n            vacuumed = sqlx::query(MARK)"
assert s.count(a)==1
s=s.replace(a,'''        let at: String = sqlx::query_scalar("select clock_timestamp()::time(3)::text").fetch_one(&mut *conn).await?;
        let before: String = sqlx::query_scalar('''+MAP+''').fetch_one(&mut *conn).await?;
        let mut other = self.connections.open().await?;
        let over = CancellationToken::new();
        let seen = tokio::spawn({ let over = over.clone(); async move {
            let mut seen: Vec<String> = Vec::new();
            while !over.is_cancelled() {
                let now: Vec<String> = sqlx::query_scalar('''+WHO+''').fetch_all(&mut other).await.unwrap_or_default();
                for one in now { if !seen.contains(&one) { seen.push(one); } }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            seen
        }});
        tokio::time::sleep(Duration::from_millis(3)).await;
'''+a)
a="        let held_back_by = if self.marks_missing(conn).await? {"
assert s.count(a)==1
s=s.replace(a,'''        let ended: String = sqlx::query_scalar("select clock_timestamp()::time(3)::text").fetch_one(&mut *conn).await?;
        over.cancel();
        let seen = seen.await.unwrap_or_default();
        let after: String = sqlx::query_scalar('''+MAP+''').fetch_one(&mut *conn).await?;
        eprintln!("WHY vacuum {at} to {ended}\\nWHY before: {before}\\nWHY after: {after}");
        for one in seen { eprintln!("WHY open meanwhile: {one}"); }
'''+a)
open(p,'w').write(s)
t='crates/knobas-sync/tests/it/marked_pages.rs'; s=open(t).read()
a='''    let after = pages(&f).await;
    assert!(after.whole(), "{after:?}");
    scheduler.shutdown().await;
}
'''
i=s.index("async fn a_run_is_over_before"); j=s.index(a,i)
s=s[:j]+'''    let after = pages(&f).await;
    if !after.whole() { on_the_pages(&f, "the red test").await; }
'''+s[j+len("    let after = pages(&f).await;\n"):]
s+='''
/// The rows on the pages without a mark: by whose transactions they were written, against the stamp's.
async fn on_the_pages(f: &Fixture, what: &str) {
    execute(f, "create extension if not exists pageinspect").await;
    let rows: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "with p as (select blkno from pg_visibility_map('sync.item') where not all_visible)
         select format('written by %s (age %s), ended by %s', i.t_xmin, age(i.t_xmin), i.t_xmax), count(*), count(distinct p.blkno), min(p.blkno)
           from p, lateral heap_page_items(get_raw_page('sync.item', p.blkno::int)) i where i.lp_flags = 1 group by 1 order by 2 desc limit 8")
        .fetch_all(&f.pool).await.unwrap();
    let (least, most): (Option<i64>, Option<i64>) = sqlx::query_as("select min(blkno), max(blkno) from pg_visibility_map('sync.item') where all_visible").fetch_one(&f.pool).await.unwrap();
    println!("WHY {what}: marked are pages {least:?} to {most:?}; on the others {rows:?}");
}

'''
open(t,'w').write(s)
PY
cargo test -p knobas-sync --test it --no-run 2>&1 | grep -E '^error|^ +-->|Executable'
echo "== the crate's binary until the test was red three times, at most a hundred times"
red=0
for n in $(seq 100); do
  cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1
  echo "-- time $n: $(grep '^test result' /tmp/o.log | cut -c1-70)"
  if grep -q 'a_run_is_over_before.*FAILED' /tmp/o.log; then red=$((red+1)); sed -n '/^---- marked_pages::a_run_is_over_before/,/^---- [^m]/p' /tmp/o.log | grep -E 'WHY|Pages|panicked' | cut -c1-900; fi
  [ $red -lt 3 ] || break
done
echo "== red $red times"
[ $red -gt 0 ]
