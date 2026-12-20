#!/usr/bin/env bash
# #3188: the 699 of 750. Does somebody between the pass's two batches of deletes give exactly that number?
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// The deletes of 1,100 of 1,500 items in the pass's own two batches, and somebody between them.
async fn between_the_batches(what: &str) {
    let f = filled(1_500).await;
    execute(&f, EXPIRES).await;
    execute(&f, "create extension if not exists pg_visibility").await;
    let mut conn = f.connector.connect().await.unwrap();
    let first = knobas_sync::expired_rows::delete_batch(&mut conn, "", knobas_sync::expired_rows::BATCH).await.unwrap();
    let mut here = f.connector.connect().await.unwrap();
    let mut elsewhere = None;
    match what {
        "a snapshot here" => {
            sqlx::raw_sql(READS).execute(&mut here).await.unwrap();
        }
        "a writer in another database" | "that writer, and a query here at the vacuum" => {
            elsewhere = Some(Elsewhere::writes(&f).await);
        }
        _ => {}
    }
    let last = first.last.clone().unwrap();
    let second = knobas_sync::expired_rows::delete_batch(&mut conn, &last, knobas_sync::expired_rows::BATCH).await.unwrap();
    if what == "that writer, and a query here at the vacuum" {
        sqlx::raw_sql(READS).execute(&mut here).await.unwrap();
    }
    // As the pass vacuums behind its deletes.
    execute(&f, "vacuum (analyze) sync.item_search, sync.item_initial, sync.item, sync.item_field, knobas.entity").await;
    let after = pages(&f).await;
    println!("BATCHES between them {what}: deleted {} and {}, marked {} of {}", first.deleted, second.deleted, after.marked, after.all);
    sqlx::raw_sql("commit").execute(&mut here).await.unwrap();
    if let Some(writer) = elsewhere {
        writer.ends().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn who_between_the_batches() {
    for _ in 0..3 {
        for what in ["nobody", "a snapshot here", "a writer in another database", "that writer, and a query here at the vacuum"] {
            between_the_batches(what).await;
        }
    }
}
RS
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::who_between_the_batches > /tmp/o.log 2>&1; code=$?
grep -E '^BATCHES|panicked|^test result' /tmp/o.log | sort | uniq -c | cut -c1-220; echo "== exit $code"; exit $code
