#!/usr/bin/env bash
# #3231: what a savepoint per batch costs a first sync of 100,000 items (200 batches), and those who read the same
# items while a run rewrites them all. Old and new in turn on one runner that does nothing else.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
BASE=6f0c053ceecab42a000d92e19cbd38b99d27a274
cat > crates/knobas-sync/tests/cost.rs <<'COST'
use knobas_core::entity::EntityRef;
use knobas_source::{Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError, SyncItem, WriteOp};
struct Big { id: String, odd: bool, round: std::sync::atomic::AtomicU32 }
#[async_trait::async_trait]
impl Source for Big {
    async fn view(&self, _: &str, _: Option<&str>) -> Result<Option<knobas_source::view::SourceView>, SourceError> { Ok(None) }
    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": self.id, "adapter_kind": "big", "name": "Big", "capabilities": [], "adapter_version": "0.1.0", "auth_methods": [],
            "write_ops": [], "entity_kinds": [], "config_schema": { "type": "object", "properties": {} } })).unwrap();
        d.entity_kinds = vec![KindInfo { id: "ticket".into(), label: "T".into(), plural: "Ts".into(), monogram: "TK".into(),
            full_sync_exhaustive: true, refreshes: true, title_stays_in_mirror: false, searchable: true }];
        d
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> { Ok(Default::default()) }
    async fn sync(&self, _: Option<Cursor>, sink: &mut (dyn Sink + Send)) -> Result<Cursor, SourceError> {
        let round = self.round.load(std::sync::atomic::Ordering::SeqCst);
        for n in 0..100_000_u32 {
            let author = if self.odd && n == 50_250 { (0..200).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect() } else { format!("author {}", n % 97) };
            sink.item(SyncItem { entity: EntityRef::new(&self.id, &format!("B-{n}")), kind: "ticket".into(), title: format!("Berth plan {n} of round {round}"),
                body_text: format!("The north quay takes vessel {n} on tide {} beside crane {}.", n % 331, n % 17), author: Some(author), updated_at: None,
                payload: serde_json::json!({ "key": n, "status": "open" }), web_url: Some(format!("https://example.com/{n}")), deleted: false }).await?;
        }
        Ok("1".into())
    }
    async fn write(&self, _: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> { Err(SourceError::protocol("read-only")) }
    async fn reachable_transitions(&self, _: &str) -> Result<Vec<String>, SourceError> { Ok(Vec::new()) }
}
#[tokio::test]
async fn cost() {
    let pool = knobas_db::test_util::scratch_database("cost").await.pool(4).await.unwrap();
    let odd = std::env::var_os("ODD").is_some();
    let source = Big { id: "big".into(), odd, round: 0.into() };
    let t = std::time::Instant::now();
    let first = knobas_sync::run_once(&pool, &source, None).await.map(|r| r.upserted);
    let first_s = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let again = knobas_sync::run_once(&pool, &source, None).await.map(|r| r.upserted);
    let again_s = t.elapsed().as_secs_f64();
    // Every item rewritten, while another connection reads them: a count over all, and a look at fifty by id.
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (over, reader) = (done.clone(), pool.clone());
    let reads = tokio::spawn(async move {
        let (mut counts, mut looks) = (Vec::new(), Vec::new());
        let ids: Vec<String> = (0..50).map(|n| format!("big:B-{}", n * 1_999)).collect();
        while !over.load(std::sync::atomic::Ordering::SeqCst) {
            let t = std::time::Instant::now();
            let n: i64 = sqlx::query_scalar("select count(*) from sync.item i join knobas.entity e on e.id = i.entity_id where i.source_id = 'big' and e.deleted_at is null and i.title like '%round 0'").fetch_one(&reader).await.unwrap();
            if n != 100_000 - i64::from(odd) { break; }
            counts.push(t.elapsed().as_secs_f64() * 1000.0);
            for _ in 0..20 {
                let t = std::time::Instant::now();
                let _: Vec<String> = sqlx::query_scalar("select title from sync.item where entity_id = any($1)").bind(&ids).fetch_all(&reader).await.unwrap();
                looks.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        (counts, looks)
    });
    source.round.store(1, std::sync::atomic::Ordering::SeqCst);
    let t = std::time::Instant::now();
    let commits = async { let r = knobas_sync::run_once(&pool, &source, None).await.map(|r| r.upserted); done.store(true, std::sync::atomic::Ordering::SeqCst); r };
    let changed = commits.await;
    let changed_s = t.elapsed().as_secs_f64();
    let (counts, looks) = reads.await.unwrap();
    let of = |mut v: Vec<f64>| { v.sort_by(f64::total_cmp); format!("n {} median {:.2} ms p95 {:.2} ms max {:.2} ms", v.len(), v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1]) };
    println!("COST first {first_s:.2} s {first:?}; again, unchanged {again_s:.2} s {again:?}; all rewritten beside a reader {changed_s:.2} s {changed:?}; its counts {}; its looks {}", of(counts), of(looks));
}
COST
echo "== machine: $(nproc) cores, $(lscpu | sed -n 's/^Model name: *//p')"
git fetch -q --depth 1 origin $BASE || exit 1
bin() { # <name>: build the test as the sources are now and keep its binary
  cargo test --no-run -p knobas-sync --test cost > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -100; exit 1; }
  cp "$(sed -n 's/^ *Executable tests\/cost.rs (\(.*\))$/\1/p' /tmp/build.log)" "/tmp/$1"
}
bin new
git checkout -q $BASE -- crates/knobas-sync/src; rm -f crates/knobas-sync/src/not_stored.rs; bin old
cmp -s /tmp/old /tmp/new && { echo "THE TWO BINARIES ARE ONE"; exit 1; }
cd crates/knobas-sync || exit 1
/tmp/new --nocapture > /dev/null 2>&1 # PostgreSQL unpacked, before the first reading
red=0
for i in 1 2 3 4 5; do for w in old new; do
  "/tmp/$w" --nocapture > /tmp/c.log 2>&1 || { red=1; tail -20 /tmp/c.log; }; echo "$w $i: $(grep -a '^COST' /tmp/c.log)"
done; done
for i in 1 2 3; do ODD=1 /tmp/new --nocapture > /tmp/c.log 2>&1 || red=1; echo "new, one item too large $i: $(grep -a '^COST' /tmp/c.log)"; done
exit $red
