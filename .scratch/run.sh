#!/usr/bin/env bash
# #3172: the red of 50608996991, a file of 201 pages after a setup in two rounds. Why does the second stamp put a row on a new page: somebody older in
# another database, or a page the background writer holds just then? On a server of its own, nothing else on the runner.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// Throwaway: the rows stamped twice, as a setup done over does. How many pages does the file grow by?
/// `older`: somebody elsewhere who is older than the first stamp stays open over the second.
/// `writer`: how busy the background writer is: "off", "as it is", or "busy", with checkpoints one after the other.
async fn grows(older: bool, writer: &str, stamps: usize) {
    let f = filled("marks-grow", 400).await;
    let there = Elsewhere::database().await;
    let mut admin = f.connector.with_database("postgres").connect().await.unwrap();
    let settings: [&'static str; 3] = match writer {
        "off" => ["alter system set bgwriter_lru_maxpages = 0", "alter system set bgwriter_delay = '200ms'", "alter system set checkpoint_timeout = '1h'"],
        "busy" => ["alter system set bgwriter_lru_maxpages = 1000", "alter system set bgwriter_delay = '10ms'", "alter system set checkpoint_timeout = '1h'"],
        _ => ["alter system reset bgwriter_lru_maxpages", "alter system reset bgwriter_delay", "alter system reset checkpoint_timeout"],
    };
    for sql in settings {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    sqlx::query("select pg_reload_conf()").execute(&mut admin).await.unwrap();
    let over = CancellationToken::new();
    let busy = (writer == "busy").then(|| {
        let over = over.clone();
        tokio::spawn(async move {
            while !over.is_cancelled() {
                sqlx::query("checkpoint").execute(&mut admin).await.unwrap();
            }
        })
    });
    let mut grown = std::collections::BTreeMap::new();
    for _ in 0..60 {
        execute(&f, "vacuum full sync.item").await;
        execute(&f, "vacuum (analyze, index_cleanup on) sync.item").await;
        let before = all(&f).await;
        let somebody = if older { Some(Elsewhere::writes(&there).await) } else { None };
        for _ in 0..stamps {
            stamped(&f, 0, 100).await;
        }
        *grown.entry(all(&f).await - before).or_insert(0) += 1;
        if let Some(somebody) = somebody {
            somebody.ends().await;
        }
    }
    over.cancel();
    if let Some(busy) = busy {
        busy.await.unwrap();
    }
    println!("GROWS older elsewhere {older}, background writer {writer}, {stamps} stamps: pages more, and how many of 60 rounds: {grown:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn how_a_file_grows() {
    grows(false, "off", 1).await;
    grows(false, "busy", 1).await;
    grows(false, "off", 2).await;
    grows(false, "as it is", 2).await;
    grows(false, "busy", 2).await;
    grows(true, "off", 2).await;
}
RS
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
for n in 1 2 3; do cargo test -p knobas-sync --test it -- --nocapture --exact marked_pages::how_a_file_grows > /tmp/o.log 2>&1; echo "== time $n: exit $?"; grep -E '^GROWS|panicked|^test result' /tmp/o.log | cut -c1-220; done
