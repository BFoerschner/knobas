#!/usr/bin/env bash
# #3118: what makes one reading of the coverage looks some 64 blocks larger, staged, with a control.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
cat >> crates/knobas-search/tests/it/coverage_looks.rs <<'STAGE_EOF'

// ---- scratch: where the 64 blocks come from -------------------------------
use std::collections::BTreeMap;

async fn by_table(pool: &PgPool, one: &PgPool) -> BTreeMap<String, i64> {
    for connection in [pool, one] {
        sqlx::query("select pg_stat_force_next_flush()")
            .execute(connection)
            .await
            .unwrap();
    }
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "select relname || ' heap', (heap_blks_hit + heap_blks_read)::bigint from pg_statio_user_tables
          union all
         select indexrelname::text, (idx_blks_hit + idx_blks_read)::bigint from pg_statio_user_indexes
          union all
         select '(the catalog)', sum(heap_blks_hit + heap_blks_read + coalesce(idx_blks_hit + idx_blks_read, 0))::bigint
           from pg_statio_sys_tables",
    )
    .fetch_all(one)
    .await
    .unwrap();
    rows.into_iter().collect()
}

fn more(after: &BTreeMap<String, i64>, before: &BTreeMap<String, i64>) -> BTreeMap<String, i64> {
    after
        .iter()
        .map(|(k, n)| (k.clone(), n - before.get(k).copied().unwrap_or(0)))
        .filter(|(_, n)| *n != 0)
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Control,
    /// Another database creates and drops enough between the warm-up and the
    /// counted read that this connection's caches are thrown away.
    CachesThrownAway,
    /// A transaction from before the withdrawal stands in another database, until
    /// after the counted read, or to the end.
    OldXactElsewhere,
    OldXactElsewhereKept,
    /// The same with a snapshot in this database.
    OldSnapshotHere,
    OldSnapshotHereKept,
}

async fn stage(stage: Stage, round: usize) {
    let pool = pool(&format!("cov-stage-{}-{round}", stage as usize)).await;
    let other = knobas_db::test_util::scratch_database("cov-other")
        .await
        .pool(1)
        .await
        .unwrap();
    seed(&pool, "named", 20_000, 10_000).await;
    let aside = one_connection(&pool, "auto").await;
    let mut old = match stage {
        Stage::OldXactElsewhere | Stage::OldXactElsewhereKept => {
            let mut tx = other.begin().await.unwrap();
            sqlx::query("select pg_current_xact_id()")
                .execute(&mut *tx)
                .await
                .unwrap();
            Some(tx)
        }
        Stage::OldSnapshotHere | Stage::OldSnapshotHereKept => {
            let mut tx = aside.begin().await.unwrap();
            sqlx::query("set transaction isolation level repeatable read")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("select count(*) from knobas.source_config")
                .execute(&mut *tx)
                .await
                .unwrap();
            Some(tx)
        }
        Stage::Control | Stage::CachesThrownAway => None,
    };
    let named = withdraw_the_newest_processes(&pool, "named", true).await;
    let vouchers = Vouchers::default();
    let (ids, kinds, hidden) = (owned(&["named"]), owned(&["process"]), owned(&["commit"]));
    let auto = one_connection(&pool, "auto").await;
    reads(&pool, &auto, &["named"], &["process"], true, &vouchers).await;
    vouchers.keep("named", named);
    let none = Vouchers::default();
    let one = one_connection(&pool, "force_custom_plan").await;
    let look = async |with: &Vouchers| {
        testing::left_for_the_grouped_read(&one, &ids, &kinds, &hidden, true, with)
            .await
            .unwrap();
    };
    look(&vouchers).await;
    if stage == Stage::CachesThrownAway {
        for sql in [
            "do $$ begin for n in 1..400 loop execute 'create table t' || n || \
             ' (a int, b text, c text, d text, e text, f text, g text, h text)'; end loop; end $$",
            "do $$ begin for n in 1..400 loop execute 'drop table t' || n; end loop; end $$",
        ] {
            sqlx::query(sql).execute(&other).await.unwrap();
        }
    }
    let before = by_table(&pool, &one).await;
    look(&vouchers).await;
    let with = more(&by_table(&pool, &one).await, &before);
    if matches!(stage, Stage::OldXactElsewhere | Stage::OldSnapshotHere)
        && let Some(tx) = old.take()
    {
        tx.commit().await.unwrap();
    }
    look(&none).await;
    let before = by_table(&pool, &one).await;
    look(&none).await;
    let without = more(&by_table(&pool, &one).await, &before);
    let sum = |m: &BTreeMap<String, i64>| -> i64 {
        m.iter()
            .filter(|(k, _)| *k != "(the catalog)")
            .map(|(_, n)| n)
            .sum()
    };
    println!(
        "STAGE {stage:?} {round}: {} with, {} without, {} added; of it: {:?}",
        sum(&with),
        sum(&without),
        sum(&with) - sum(&without),
        more(&with, &without)
    );
    drop(old);
}

#[tokio::test]
async fn stages() {
    for round in 0..3 {
        for s in [
            Stage::Control,
            Stage::CachesThrownAway,
            Stage::OldXactElsewhere,
            Stage::OldXactElsewhereKept,
            Stage::OldSnapshotHere,
            Stage::OldSnapshotHereKept,
        ] {
            stage(s, round).await;
        }
    }
}
STAGE_EOF
cargo test --no-run -p knobas-search --test it > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/b.log | head -200; exit 1; }
cargo test -p knobas-search --test it -- --nocapture --exact coverage_looks::stages > /tmp/t.log 2>&1; code=$?
grep -a '^STAGE' /tmp/t.log; grep -a -A10 panicked /tmp/t.log | head -40; grep -a '^test result' /tmp/t.log; echo "exit $code"
exit $code
