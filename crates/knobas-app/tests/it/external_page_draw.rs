//! An address opens from the mirror (spec #2719, #2738, ADR-0042): what
//! `crud::page_held` answers before the source does, with the fixture
//! installed and its yard synced into a scratch database.

use std::sync::Arc;

use knobas_app::sources::Registry;
use knobas_app::sources::live::{LiveSources, ShownView};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, SourceView};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";

/// The fixture installed, source `yard` of it added keyless with the yard
/// on at noon, and a session holding reads in the database.
struct Yard {
    pool: PgPool,
    connector: knobas_db::embedded::Connector,
    registry: Arc<dyn AdapterRegistry>,
    live: LiveSources,
    _store: tempfile::TempDir,
}

impl Yard {
    async fn new(label: &str) -> Self {
        let (pool, connector) = scratch(label).await;
        let store = tempfile::tempdir().unwrap();
        let registry = Registry::default();
        install_fixture(&pool, &registry, store.path()).await;
        add_source(
            &pool,
            &registry,
            "yard",
            serde_json::json!({ "lanes": true, "now": NOON }),
        )
        .await;
        sqlx::query("update knobas.source_config set auth_kind = 'none' where id = 'yard'")
            .execute(&pool)
            .await
            .unwrap();
        let live = LiveSources::default();
        live.hold_in(pool.clone());
        Self {
            pool,
            connector,
            registry: Arc::new(registry),
            live,
            _store: store,
        }
    }

    /// A run of the yard from its stored cursor: the first is a full sync.
    async fn sync(&self) {
        self.sync_judged_at(noon()).await;
    }

    /// [`Yard::sync`] with the engine judging expiry at `engine` (#2751),
    /// the yard itself still at noon.
    async fn sync_judged_at(&self, engine: chrono::DateTime<chrono::Utc>) {
        let source = self
            .registry
            .build(knobas_source::instance::SourceInstance {
                id: "yard".to_owned(),
                kind: "wasm-fixture".to_owned(),
                display_name: "yard".to_owned(),
                base_url: "https://yard.example".to_owned(),
                auth: None,
                secret: None,
                account: None,
                config: serde_json::json!({ "lanes": true, "now": NOON }),
            })
            .expect("the yard builds");
        let mut conn = self.connector.connect().await.unwrap();
        knobas_sync::expiry::at(
            engine,
            knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, source.as_ref()),
        )
        .await
        .expect("the yard syncs");
    }

    fn secrets() -> Arc<dyn SecretStore> {
        Arc::new(MemoryStore::new())
    }

    /// What the page draws of `address` before the source answers.
    async fn first(&self, address: &PageAddress) -> Option<ShownView> {
        knobas_app::sources::crud::page_held(
            &self.pool,
            &Self::secrets(),
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the first answer runs")
    }

    /// The source's answer for `address`, which the page holds.
    async fn read(&self, address: &PageAddress) -> SourceView {
        let view = knobas_app::sources::crud::page_view(
            &self.pool,
            &Self::secrets(),
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the read runs")
        .expect("the fixture brings the page");
        // Its held copy is written behind the answer (#3056).
        self.live.settled().await;
        view
    }

    /// The keys of the transfers the mirror holds, in `states` (all where
    /// empty).
    async fn mirrored(&self, states: &[&str]) -> Vec<String> {
        let mut keys: Vec<String> = sqlx::query_scalar(
            "select payload->>'key' from sync.item
              where source_id = 'yard' and kind = 'transfer'
                and (cardinality($1::text[]) = 0 or payload->>'state' = any($1))",
        )
        .bind(states)
        .fetch_all(&self.pool)
        .await
        .unwrap();
        keys.sort();
        keys
    }
}

/// Noon, the yard's pinned instant, which the engine judges expiry at too
/// unless a test says otherwise (#2751).
fn noon() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(NOON)
        .unwrap()
        .with_timezone(&chrono::Utc)
}

fn at(path: &str, state: &[(&str, &[&str])]) -> PageAddress {
    let mut address = PageAddress::new(PAGE, path);
    for (key, values) in state {
        address.state.insert(
            (*key).to_owned(),
            values.iter().map(|v| (*v).to_owned()).collect(),
        );
    }
    address
}

/// The keys of the rows of the view's table, sorted.
fn row_keys(view: &SourceView) -> Vec<String> {
    let mut keys: Vec<String> = view
        .sections
        .iter()
        .flat_map(|section| &section.blocks)
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows.iter().map(|row| row.key.clone()).collect()),
            _ => None,
        })
        .expect("the yard has a table");
    keys.sort();
    keys
}

/// The rail is drawn from the mirror too (#2739), asking the source
/// nothing: a source that never synced draws none, and its row stands
/// alone; synced, its rail is the rows and counts of its last sync, which
/// at the same instant are the source's own.
#[tokio::test]
async fn the_rail_is_drawn_from_the_last_sync_and_a_source_never_synced_draws_none() {
    let yard = Yard::new("page-draw-rail").await;
    let drawn = || async {
        knobas_app::sources::crud::page_rail_drawn(
            &yard.pool,
            &Yard::secrets(),
            &yard.registry,
            &yard.live,
            "yard",
            PAGE,
        )
        .await
        .expect("the draw runs")
    };
    assert_eq!(drawn().await, None, "never synced");

    yard.sync().await;
    let rail = drawn().await.expect("drawn from the mirror");
    let read = knobas_app::sources::crud::page_rail(
        &yard.pool,
        &Yard::secrets(),
        &yard.registry,
        &yard.live,
        "yard",
        PAGE,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rail, read);
    let failed = yard.mirrored(&["failed"]).await.len();
    assert!(failed > 0);
    assert_eq!(
        rail.counts
            .iter()
            .find(|count| count.title.contains("failed"))
            .map(|count| count.count),
        Some(u64::try_from(failed).unwrap()),
    );
}

/// Rows past what the mirror keeps are read from the source (#2747): the
/// items before the table's last row, drawn as its rows, a page at a time
/// until the start of the history; nothing read so is stored, so such an
/// item is in no answer of the mirror's until a refresh or a run brings it.
#[tokio::test]
async fn rows_past_the_mirror_are_read_from_the_source_and_stored_nowhere() {
    let yard = Yard::new("page-draw-older").await;
    yard.sync().await;
    let address = at("", &[("range", &["2h"])]);
    let table = yard.read(&address).await;
    let last = row_keys(&table)
        .into_iter()
        .min_by_key(|key| started(key))
        .unwrap();
    let items_before: i64 = sqlx::query_scalar("select count(*) from sync.item")
        .fetch_one(&yard.pool)
        .await
        .unwrap();

    let older = |before: String, count: u32| {
        let address = address.clone();
        let yard = &yard;
        async move {
            knobas_app::sources::crud::page_older(
                &yard.pool,
                &Yard::secrets(),
                &yard.registry,
                &yard.live,
                "yard",
                &address,
                "",
                &before,
                count,
            )
            .await
            .expect("the read runs")
            .expect("the yard has older rows")
        }
    };
    let page = older(last.clone(), 100).await;
    assert_eq!(page.rows.len(), 100);
    assert!(!page.end);
    assert!(
        page.rows
            .iter()
            .all(|row| started(&row.key) <= started(&last))
    );
    assert!(
        page.rows
            .iter()
            .all(|row| row.path == Some(format!("transfer/{}", row.key))),
        "a row read so opens its address"
    );
    let mut before = page.rows.last().unwrap().key.clone();
    let mut end = false;
    for _ in 0..10 {
        let next = older(before.clone(), 100).await;
        end = next.end;
        if end {
            break;
        }
        before = next.rows.last().unwrap().key.clone();
    }
    assert!(end, "the start of the history is said");

    let items_after: i64 = sqlx::query_scalar("select count(*) from sync.item")
        .fetch_one(&yard.pool)
        .await
        .unwrap();
    assert_eq!(
        items_after, items_before,
        "nothing read past the mirror is stored"
    );
    let stored: Option<String> =
        sqlx::query_scalar("select entity_id from sync.item where payload->>'key' = $1")
            .bind(&page.rows[0].key)
            .fetch_optional(&yard.pool)
            .await
            .unwrap();
    assert_eq!(stored, None);
}

/// A transfer row's start, from its key: the fixture numbers a lane's
/// transfers by when they start.
fn started(key: &str) -> i64 {
    let (lane, number) = key.rsplit_once('-').unwrap();
    let every = match lane {
        "reefer" => 20,
        "feeder" => 45,
        _ => 90,
    };
    number.parse::<i64>().unwrap() * every
}

/// An expired item is still found by searching the page, read from the
/// source (user story 73, #2751): a done transfer past its keep time leaves
/// the mirror, so the page's draw of a search for it lists nothing, and
/// the source's answer to the same search lists it.
#[tokio::test]
async fn an_expired_transfer_is_found_by_searching_the_page_read_from_the_source() {
    let yard = Yard::new("page-draw-expired").await;
    yard.sync().await;
    let key = yard
        .mirrored(&["done"])
        .await
        .into_iter()
        .next()
        .expect("the sync keeps a done transfer");

    // Two days on, the engine finds every done transfer past its day.
    yard.sync_judged_at(noon() + chrono::Duration::days(2))
        .await;
    let expired: bool = sqlx::query_scalar("select expired from knobas.entity where id = $1")
        .bind(format!("yard:{key}"))
        .fetch_one(&yard.pool)
        .await
        .unwrap();
    assert!(expired, "{key} left the mirror as expired");
    // And its rows are deleted behind the run (#3138): nothing of it is left
    // here, and all below is the source's answer.
    let mut conn = yard.connector.connect().await.unwrap();
    let deleted = knobas_sync::expired_rows::delete_batch(&mut conn, "", 1_000)
        .await
        .unwrap()
        .deleted;
    assert!(deleted > 0);
    let left: i64 = sqlx::query_scalar("select count(*) from knobas.entity where id = $1")
        .bind(format!("yard:{key}"))
        .fetch_one(&yard.pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "{key} is deleted");

    // The server's own search: from the fixture's 1.17.0 build the words typed narrow the rows held, and `ask` is the
    // read that searches the source (#2974).
    let search = at("", &[("ask", &[key.as_str()])]);
    let drawn = yard
        .first(&search)
        .await
        .expect("the search is drawn from the mirror");
    assert!(drawn.drawn);
    assert!(
        !row_keys(&drawn.view).contains(&key),
        "the mirror no longer holds it"
    );
    assert!(
        row_keys(&yard.read(&search).await).contains(&key),
        "the source's answer to the search finds it"
    );
}

/// Each kind the page draws is handed its own newest records (#2823): a
/// busy source whose mirror holds more than 1,000 transfers newer than
/// any channel still draws its *Channels* tab from the mirror, as a busy
/// Orchestra server's processes would otherwise bury its scenarios. The
/// transfers are still capped at 1,000, but the rail is handed the
/// mirror's counts beside them (#2826): it counts every running, waiting
/// and failed transfer the mirror holds, in each lane and in the yard, the
/// 1,200 newer than the rest among them.
#[tokio::test]
async fn a_kind_with_few_items_is_drawn_however_many_newer_items_another_kind_has() {
    let yard = Yard::new("page-draw-per-kind").await;
    yard.sync().await;
    let channels_tab = at("", &[("tab", &["channels"])]);
    let drawn = || async {
        let shown = yard
            .first(&channels_tab)
            .await
            .expect("drawn from the mirror");
        assert!(shown.drawn, "the mirror's draw, not a held read");
        row_keys(&shown.view)
    };
    let before = drawn().await;
    assert_eq!(before.len(), 7, "the fixture's seven channels: {before:?}");

    // 1,200 failed transfers newer than everything the sync wrote, copied
    // from one the sync kept under keys of their own (`<lane>-<number>`).
    sqlx::query(
        "with one as (select payload, split_part(payload->>'key', '-', 1) as lane
                        from sync.item
                       where source_id = 'yard' and kind = 'transfer'
                         and payload->>'state' = 'failed' limit 1),
              keys as (select one.lane || '-' || (1000000 + n) as key
                         from one, generate_series(1, 1200) n),
              made as (insert into knobas.entity (id, kind)
                       select 'yard:' || key, 'transfer' from keys returning id)
         insert into sync.item (entity_id, source_id, kind, payload, item_updated_at)
         select made.id, 'yard', 'transfer',
                one.payload || jsonb_build_object('key', substr(made.id, 6)),
                now() + interval '1 hour'
           from made, one",
    )
    .execute(&yard.pool)
    .await
    .unwrap();
    // Written past the engine, which keeps the counts as it writes: the sync
    // counted the page's kinds ahead of its batches (#2830), so count them
    // again as a run that wrote these would have.
    knobas_sync::kind_count::recount(&yard.pool, "yard")
        .await
        .unwrap();
    assert_eq!(drawn().await, before);

    let rail = knobas_app::sources::crud::page_rail_drawn(
        &yard.pool,
        &Yard::secrets(),
        &yard.registry,
        &yard.live,
        "yard",
        PAGE,
    )
    .await
    .expect("the draw runs")
    .expect("drawn from the mirror");
    // What the mirror holds live, per lane (`None` for the yard) and state.
    let pool = &yard.pool;
    let held = |lane: Option<&'static str>, state: &'static str| async move {
        let n: i64 = sqlx::query_scalar(
            "select count(*) from sync.item i join knobas.entity e on e.id = i.entity_id
              where i.source_id = 'yard' and i.kind = 'transfer' and e.deleted_at is null
                and i.payload->>'state' = $1
                and ($2::text is null or i.payload->'lane'->>'key' = 'lane-' || $2)",
        )
        .bind(state)
        .bind(lane)
        .fetch_one(pool)
        .await
        .unwrap();
        u64::try_from(n).unwrap()
    };
    let counted = |counts: &[knobas_source::page::RailCount]| {
        counts.iter().map(|count| count.count).collect::<Vec<u64>>()
    };
    let mut yard_wide = Vec::new();
    for state in ["running", "waiting", "failed"] {
        yard_wide.push(held(None, state).await);
    }
    assert!(yard_wide[2] > 1200, "the busy yard: {yard_wide:?}");
    assert_eq!(counted(&rail.counts), yard_wide, "the yard's counts");
    let lanes = &rail.rows[0].rows;
    assert_eq!(lanes.len(), 3);
    for lane in lanes {
        let key: &'static str = match lane.key.as_str() {
            "reefer" => "reefer",
            "feeder" => "feeder",
            "rail" => "rail",
            other => panic!("no lane {other}"),
        };
        let mut want = Vec::new();
        for state in ["running", "waiting", "failed"] {
            want.push(held(Some(key), state).await);
        }
        assert_eq!(counted(&lane.counts), want, "{key}'s counts");
    }
}
