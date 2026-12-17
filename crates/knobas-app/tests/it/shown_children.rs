//! **An address is handed the items its kind names beside it** (#2937):
//! the fixture's yard with `"traces": true` keeps each ended transfer's
//! trace as an item under it, and the transfer's kind names `trace` in its
//! `opens_at`'s `with`. Through the app, the transfer's address is read and
//! drawn with that kept trace from the mirror, however many newer
//! transfers the mirror holds, and as before where the mirror holds none.

use std::sync::Arc;

use knobas_app::sources::Registry;
use knobas_app::sources::live::LiveSources;
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::SourceView;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";
/// What the kept trace's last entry is reworded to: the yard's clock never
/// says it, so a view that draws it read the mirror.
const KEPT: &str = "Kept by the mirror";

/// The fixture installed, source `yard` of it with the yard and its kept
/// traces on at noon, synced once, its declarations stored as the app's
/// bring-up stores them.
struct Yard {
    pool: PgPool,
    registry: Arc<dyn AdapterRegistry>,
    live: LiveSources,
    _connector: knobas_db::embedded::Connector,
    _store: tempfile::TempDir,
}

fn config() -> serde_json::Value {
    serde_json::json!({ "lanes": true, "traces": true, "now": NOON })
}

impl Yard {
    async fn synced(label: &str) -> Self {
        let (pool, connector) = scratch(label).await;
        let store = tempfile::tempdir().unwrap();
        let registry = Registry::default();
        install_fixture(&pool, &registry, store.path()).await;
        let source = add_source(&pool, &registry, "yard", config()).await;
        sqlx::query("update knobas.source_config set auth_kind = 'none' where id = 'yard'")
            .execute(&pool)
            .await
            .unwrap();
        knobas_search::Searcher::declaring(pool.clone(), registry.descriptors())
            .await
            .expect("the declarations are stored");
        let mut conn = connector.connect().await.unwrap();
        let noon = chrono::DateTime::parse_from_rfc3339(NOON)
            .unwrap()
            .with_timezone(&chrono::Utc);
        knobas_sync::expiry::at(
            noon,
            knobas_sync::run_from_stored_cursor(&mut conn, &pool, source.as_ref()),
        )
        .await
        .expect("the yard syncs");
        let live = LiveSources::default();
        live.hold_in(pool.clone());
        Self {
            pool,
            registry: Arc::new(registry),
            live,
            _connector: connector,
            _store: store,
        }
    }

    fn secrets() -> Arc<dyn SecretStore> {
        Arc::new(MemoryStore::new())
    }

    /// The source's answer for `address`.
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

    /// What the page draws of `address` from the mirror, before any read.
    async fn drawn(&self, address: &PageAddress) -> SourceView {
        let shown = knobas_app::sources::crud::page_held(
            &self.pool,
            &Self::secrets(),
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the first answer runs")
        .expect("drawn from the mirror");
        assert!(shown.drawn, "the mirror's draw, not a held read");
        shown.view
    }

    /// The key of a transfer the mirror holds that has ended, with its
    /// kept trace's last entry reworded to [`KEPT`].
    async fn ended(&self) -> String {
        let key: String = sqlx::query_scalar(
            "select payload->>'key' from sync.item
              where source_id = 'yard' and kind = 'transfer'
                and jsonb_typeof(payload->'finished') = 'string'
              order by entity_id limit 1",
        )
        .fetch_one(&self.pool)
        .await
        .expect("a transfer has ended by noon");
        let reworded = sqlx::query(
            "update sync.item
                set payload = jsonb_set(payload,
                      array['entries', (jsonb_array_length(payload->'entries') - 1)::text, 'text'],
                      to_jsonb($2::text))
              where entity_id = $1",
        )
        .bind(format!("yard:trace:{key}"))
        .bind(KEPT)
        .execute(&self.pool)
        .await
        .unwrap();
        assert_eq!(reworded.rows_affected(), 1, "{key} keeps its trace");
        key
    }
}

/// The transfer's address on its *Trace* tab.
fn trace_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["trace".into()]);
    address
}

/// The texts of the view's *Timeline*, oldest first; `None` for none.
fn timeline(view: &SourceView) -> Option<Vec<String>> {
    let view = serde_json::to_value(view).unwrap();
    let blocks = view["sections"][0]["blocks"].as_array()?.clone();
    let timeline = blocks.iter().find(|block| block["type"] == "timeline")?;
    Some(
        timeline["entries"]
            .as_array()?
            .iter()
            .map(|entry| entry["text"].as_str().unwrap().to_owned())
            .collect(),
    )
}

/// The title of the view's head.
fn title(view: &SourceView) -> String {
    let view = serde_json::to_value(view).unwrap();
    view["sections"][0]["blocks"][0]["title"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// An ended transfer's address is drawn and read with the trace the mirror
/// kept of it, the trace's kind not among the page's `draws`.
#[tokio::test(flavor = "multi_thread")]
async fn an_ended_transfer_s_address_is_drawn_and_read_with_its_kept_trace() {
    let yard = Yard::synced("shown-children-kept").await;
    let key = yard.ended().await;
    let address = trace_tab(&key);

    let drawn = yard.drawn(&address).await;
    let entries = timeline(&drawn).expect("the draw's Timeline, from the kept trace");
    assert_eq!(
        entries.last().map(String::as_str),
        Some(KEPT),
        "{entries:?}"
    );

    let read = yard.read(&address).await;
    let entries = timeline(&read).expect("the read's Timeline");
    assert_eq!(
        entries.last().map(String::as_str),
        Some(KEPT),
        "{entries:?}"
    );
}

/// The transfer is older than the newest 1,000 of its kind, which the draw
/// is handed: it is handed the transfer and its kept trace first all the
/// same, so the draw lands on the read's picture.
#[tokio::test(flavor = "multi_thread")]
async fn a_draw_is_handed_its_item_and_trace_past_the_newest_thousand() {
    let yard = Yard::synced("shown-children-old").await;
    let key = yard.ended().await;
    // 1,200 transfers newer than everything the sync wrote, copied from one
    // the sync kept under keys of their own.
    sqlx::query(
        "with one as (select payload, split_part(payload->>'key', '-', 1) as lane
                        from sync.item where source_id = 'yard' and kind = 'transfer' limit 1),
              keys as (select one.lane || '-' || (1000000 + n) as key
                         from one, generate_series(1, 1200) n),
              made as (insert into knobas.entity (id, kind)
                       select 'yard:' || key, 'transfer' from keys returning id)
         insert into sync.item (entity_id, source_id, kind, payload, item_updated_at)
         select made.id, 'yard', 'transfer',
                one.payload || jsonb_build_object('key', substr(made.id, 6)),
                '2026-12-01T13:00:00Z'::timestamptz
           from made, one",
    )
    .execute(&yard.pool)
    .await
    .unwrap();

    let drawn = yard.drawn(&trace_tab(&key)).await;
    assert_ne!(title(&drawn), "No such transfer");
    let entries = timeline(&drawn).expect("its kept Timeline");
    assert_eq!(
        entries.last().map(String::as_str),
        Some(KEPT),
        "{entries:?}"
    );
}

/// Where the mirror holds no trace of the transfer (its kept trace
/// tombstoned), its address draws no trace from the mirror and reads the
/// yard's, as before.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_with_no_kept_trace_draws_and_reads_as_before() {
    let yard = Yard::synced("shown-children-none").await;
    let key = yard.ended().await;
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(format!("yard:trace:{key}"))
        .execute(&yard.pool)
        .await
        .unwrap();
    let address = trace_tab(&key);

    let drawn = yard.drawn(&address).await;
    assert_ne!(title(&drawn), "No such transfer");
    assert_eq!(timeline(&drawn), None, "the record alone draws no trace");

    let read = yard.read(&address).await;
    let entries = timeline(&read).expect("the yard's Timeline");
    assert!(!entries.iter().any(|entry| entry == KEPT), "{entries:?}");
}
