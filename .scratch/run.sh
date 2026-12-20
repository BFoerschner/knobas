#!/usr/bin/env bash
# #3172, throwaway, on the head: the app's own server under its own bring-up, and who in another database has an id or a snapshot.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat >> crates/knobas-app/tests/it/bring_up.rs <<'RS'

/// Throwaway: the app's own server under the app's own bring-up, and who on it has an id or a snapshot, by database.
#[tokio::test(flavor = "multi_thread")]
async fn who_is_on_the_apps_server() {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    type Seen = BTreeMap<(String, String, String, bool, bool, String), (u64, f64)>;

    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());
    let orphan = provisioned(&profile, async |_| {}).await;
    let connector = orphan.connector();
    orphan.abandon();
    let mut here = connector.connect().await.unwrap();
    // A look of autovacuum's every second and not every minute, so that minutes show what hours would.
    for sql in [
        "alter system set autovacuum_naptime = '1s'",
        "select pg_reload_conf()",
    ] {
        sqlx::query(sql).execute(&mut here).await.unwrap();
    }
    let facts: Vec<String> = sqlx::query_scalar(
        "select name || ' = ' || setting from pg_settings
          where name in ('max_prepared_transactions', 'hot_standby_feedback', 'autovacuum', 'server_version')
         union all select 'database ' || datname from pg_database
         union all select 'replication slots ' || count(*) from pg_replication_slots
         union all select 'prepared transactions ' || count(*) from pg_prepared_xacts",
    )
    .fetch_all(&mut here)
    .await
    .unwrap();
    for fact in facts {
        println!("APP {fact}");
    }

    let phase = Arc::new(Mutex::new("1 bring-up and idle"));
    let over = Arc::new(AtomicBool::new(false));
    let mut asks = connector.with_database("postgres").connect().await.unwrap();
    let watching = tokio::spawn({
        let (phase, over) = (Arc::clone(&phase), Arc::clone(&over));
        async move {
            let mut seen = Seen::new();
            let mut looks: BTreeMap<String, u64> = BTreeMap::new();
            while !over.load(Ordering::Relaxed) {
                let now = (*phase.lock().unwrap()).to_owned();
                let rows: Vec<(String, String, bool, bool, String, f64)> = sqlx::query_as(
                    "select datname::text, coalesce(backend_type, '-'), backend_xid is not null, backend_xmin is not null,
                            case when datname <> 'knobas' then left(regexp_replace(query, '[[:space:]]+', ' ', 'g'), 70) else '' end,
                            coalesce(extract(epoch from clock_timestamp() - xact_start) * 1000, 0)::float8
                       from pg_stat_activity where pid <> pg_backend_pid() and datname is not null",
                )
                .fetch_all(&mut asks)
                .await
                .unwrap();
                *looks.entry(now.clone()).or_default() += 1;
                for (database, kind, id, snapshot, query, ms) in rows {
                    let one = seen
                        .entry((now.clone(), database, kind, id, snapshot, query))
                        .or_insert((0, 0.0));
                    one.0 += 1;
                    one.1 = one.1.max(ms);
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            (looks, seen)
        }
    });

    let app = mock_app(&profile, &Registry::default());
    let _quits = QuitsOnDrop(&app);
    knobas_app::bring_up(app.handle(), &profile, None, Registry::default()).await;
    assert_eq!(app.state::<Lifecycle>().get(), DbState::Ready);
    tokio::time::sleep(Duration::from_secs(90)).await;

    *phase.lock().unwrap() = "2 writes, autovacuum and backups";
    for round in 0..6 {
        sqlx::query("insert into knobas.entity (id, kind) select 'churn:' || $1::int || ':' || g, 'run' from generate_series(1, 20000) g")
            .bind(round)
            .execute(&mut here)
            .await
            .unwrap();
        sqlx::query("delete from knobas.entity where id like 'churn:%' and right(id, 1) < '5'")
            .execute(&mut here)
            .await
            .unwrap();
        let bytes = knobas_db::backup::dump(&connector, &data.path().join(format!("backup-{round}")))
            .await
            .unwrap();
        assert!(bytes > 0);
        tokio::time::sleep(Duration::from_secs(12)).await;
    }

    // Whether the watch would see a writer there at all: one that no app makes.
    *phase.lock().unwrap() = "3 CONTROL, a table written in postgres";
    let mut there = connector.with_database("postgres").connect().await.unwrap();
    sqlx::raw_sql("create table public.throwaway as select g, repeat('x', 200) as pad from generate_series(1, 200000) g")
        .execute(&mut there)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(15)).await;
    over.store(true, Ordering::Relaxed);
    let (looks, seen) = watching.await.unwrap();
    for (phase, looks) in looks {
        println!("APP looks in {phase}: {looks}");
    }
    for ((phase, database, kind, id, snapshot, query), (times, longest)) in seen {
        println!("APP {phase} | {database} | {kind} | id {id} | snapshot {snapshot} | seen {times} times, longest {longest:.1} ms | {query}");
    }
}
RS
just wasm-fixture > /tmp/wasm.log 2>&1; echo "exit wasm-fixture $?"
cargo test -p knobas-app --test it -- --nocapture --exact bring_up::who_is_on_the_apps_server > /tmp/o.log 2>&1; code=$?
grep -E -A9 '^error' /tmp/o.log | head -80
grep -E '^APP|panicked|^test result' /tmp/o.log | cut -c1-330
echo "== exit $code"; exit $code
