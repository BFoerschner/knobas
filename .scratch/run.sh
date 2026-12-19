#!/usr/bin/env bash
# #3115, on the pushed code: where the one block of an insert comes from, and what the looks read as they are planned now
# and with the planner's sorts, bitmaps and table scans off, in eight states of the tables.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never
cat > /tmp/prove.rs <<'RS'

const PROVE_INSERT: &str = "with g as (select g from generate_series($1::int, $1::int + $2::int - 1) g),
      e as (insert into knobas.entity (id, kind, title) select 'nobody:' || g, 'process', '' from g)
 insert into sync.item (entity_id, source_id, kind, title, body_text, author, item_updated_at, synced_at, payload)
 select 'nobody:' || g, 'nobody', 'process', 'Item ' || g, '', null, timestamptz '2026-12-01', timestamptz '2026-12-01', '{}'::jsonb from g";

async fn prove_blocks(one: &PgPool) -> i64 {
    touched(one).await;
    sqlx::query_scalar("select (idx_blks_hit + idx_blks_read)::bigint from pg_statio_all_indexes where schemaname = 'sync' and indexrelname = 'item_named_idx'")
        .fetch_one(one).await.unwrap()
}

#[tokio::test]
#[ignore = "exploration"]
async fn prove_the_one_block() {
    let pool = pool("prove-block").await;
    seed(&pool, "nobody", 2_000, 0).await;
    seed(&pool, "named", 2_000, 2_000).await;
    sqlx::query("vacuum (analyze) sync.item").execute(&pool).await.unwrap();
    let mut first = 10_000;
    for items in [1, 100, 1_000] {
        let one = one_connection(&pool, "auto").await;
        for call in ["first", "second"] {
            let before = prove_blocks(&one).await;
            sqlx::query(PROVE_INSERT).bind(first).bind(items).execute(&one).await.unwrap();
            println!("BLOCK {items} unnamed items inserted, {call} time on its connection: {}", prove_blocks(&one).await - before);
            first += items;
        }
    }
    let one = one_connection(&pool, "auto").await;
    let before = prove_blocks(&one).await;
    sqlx::query("explain select from sync.item").execute(&one).await.unwrap();
    let planned = prove_blocks(&one).await;
    sqlx::query("explain select from sync.item").execute(&one).await.unwrap();
    let again = prove_blocks(&one).await;
    sqlx::query(PROVE_INSERT).bind(first).bind(1_000).execute(&one).await.unwrap();
    println!("BLOCK a plan over the table, nothing run: {}, planned again: {}, then 1000 unnamed items inserted: {}",
        planned - before, again - planned, prove_blocks(&one).await - again);
    let one = one_connection(&pool, "auto").await;
    let mut last = touched(&one).await;
    for call in 1..=4 {
        let now = touched(&one).await;
        println!("BLOCK the counter itself, between its calls {call} and {}: {} buffers", call + 1, now - last);
        last = now;
    }
}

#[tokio::test]
#[ignore = "exploration"]
async fn prove_the_plan() {
    let pool = pool("prove-plan").await;
    for (source, items, named) in [("nobody", 60_000, 0), ("old", 60_000, 10), ("named", 60_000, 60_000), ("small", 500, 0)] {
        seed(&pool, source, items, named).await;
    }
    let states = [
        ("just written", "select 1"),
        ("stamped, never vacuumed", "update sync.item set synced_at = synced_at + interval '1 minute'"),
        ("only analyzed", "analyze sync.item, knobas.entity, knobas.source_config"),
        ("vacuumed and analyzed", "vacuum (analyze) sync.item, knobas.entity, knobas.source_config"),
        ("stamped after it", "update sync.item set synced_at = synced_at + interval '1 minute'"),
        ("the named source purged", "delete from sync.item where source_id = 'named'"),
        ("and vacuumed", "vacuum sync.item"),
        ("and analyzed", "analyze sync.item"),
    ];
    for (state, sql) in states {
        sqlx::query(sql).execute(&pool).await.unwrap();
        for mode in ["force_custom_plan", "force_generic_plan"] {
            for held in [false, true] {
                let mut options = vec![("max_parallel_workers", "0"), ("plan_cache_mode", mode)];
                if held {
                    options.extend([("enable_sort", "off"), ("enable_incremental_sort", "off"), ("enable_bitmapscan", "off"), ("enable_seqscan", "off")]);
                }
                let one = sqlx::postgres::PgPoolOptions::new().max_connections(1)
                    .connect_with((*pool.connect_options()).clone().options(options)).await.unwrap();
                touched(&one).await;
                touched(&one).await;
                for sources in [&["nobody"][..], &["old"], &["small"], &["nobody", "old", "small"]] {
                    for by_author in [true, false] {
                        let (buffers, left) = reads(&one, sources, &[], by_author).await;
                        println!("PLAN {} | {state} | {mode} | {sources:?} by author {by_author}: {buffers} buffers{}",
                            if held { "held " } else { "as is" }, if left.is_empty() { String::new() } else { format!(", read whole {left:?}") });
                    }
                }
            }
        }
    }
}
RS
red=0; ran=0
part() { echo "== $1"; shift; "$@"; code=$?; ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1; }
cat /tmp/prove.rs >> crates/knobas-search/tests/it/coverage_looks.rs
echo "== build"; cargo test -p knobas-search --test it --no-run || { echo "NOT BUILT, nothing below would mean anything"; exit 1; }
part "the one block" cargo test -p knobas-search --test it -- --ignored --nocapture prove_the_one_block
part "the plan" cargo test -p knobas-search --test it -- --ignored --nocapture prove_the_plan
[ $ran = 2 ] || { echo "$ran of 2 parts ran"; red=1; }
echo "== $ran of 2 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
