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
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, source.as_ref())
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
        knobas_app::sources::crud::page_view(
            &self.pool,
            &Self::secrets(),
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the read runs")
        .expect("the fixture brings the page")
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

/// An address never read opens from the mirror at once, said to be drawn
/// and as of the last sync: the yard's table lists the transfers the sync
/// kept, not the more the source holds. Before any sync there is nothing to
/// draw, and the page waits for the source.
#[tokio::test]
async fn an_address_never_read_is_drawn_from_the_mirror_as_of_the_last_sync() {
    let yard = Yard::new("page-draw-first").await;
    assert_eq!(yard.first(&at("", &[])).await, None, "never synced");

    let before = chrono::Utc::now();
    yard.sync().await;
    let first = yard
        .first(&at("", &[]))
        .await
        .expect("drawn from the mirror");
    assert!(first.drawn, "{first:?}");
    assert!(
        first.held_at.is_some_and(|at| at >= before),
        "as of the sync just run: {:?}",
        first.held_at
    );
    let mirrored = yard.mirrored(&[]).await;
    assert!(!mirrored.is_empty());
    assert_eq!(row_keys(&first.view), mirrored);
    assert!(
        row_keys(&yard.read(&at("", &[])).await).len() > mirrored.len(),
        "the source holds more than the sync keeps"
    );
}

/// A filter is drawn from the mirror first: the view state narrows the
/// mirror's records as it narrows a read.
#[tokio::test]
async fn a_filter_is_drawn_from_the_mirror() {
    let yard = Yard::new("page-draw-filter").await;
    yard.sync().await;
    let narrowed = yard
        .first(&at("", &[("state", &["failed", "waiting"])]))
        .await
        .expect("drawn");
    assert!(narrowed.drawn);
    let expected = yard.mirrored(&["failed", "waiting"]).await;
    assert!(
        !expected.is_empty(),
        "at noon the yard keeps a failed transfer"
    );
    assert_eq!(row_keys(&narrowed.view), expected);
}

/// A read of the address made since the source's items last changed is
/// drawn instead of the mirror, under its own line (not `drawn`, `held_at`
/// when it was read); a run that changes the items after it puts the
/// mirror's draw back in front.
#[tokio::test]
async fn a_read_since_the_items_last_changed_is_drawn_instead_until_they_change_again() {
    let yard = Yard::new("page-draw-held").await;
    let address = at("", &[]);
    let early = yard.read(&address).await;
    let early_at = yard.first(&address).await.expect("held").held_at;
    assert!(
        !yard.first(&address).await.unwrap().drawn,
        "no records: the held read"
    );

    yard.sync().await;
    let after_sync = yard.first(&address).await.expect("drawn");
    assert!(after_sync.drawn, "the run changed the items after the read");
    assert_ne!(after_sync.view, early);

    let before = chrono::Utc::now();
    let read = yard.read(&address).await;
    let held = yard.first(&address).await.expect("held");
    assert!(!held.drawn, "{held:?}");
    assert_eq!(held.view, read);
    assert!(held.held_at.is_some_and(|at| at >= before) && held.held_at > early_at);
}

/// A transfer's address is drawn from its record; one the mirror does not
/// hold draws nothing, and the page waits for the source.
#[tokio::test]
async fn a_transfer_the_mirror_lacks_waits_for_the_source() {
    let yard = Yard::new("page-draw-transfer").await;
    yard.sync().await;
    let key = yard.mirrored(&["failed"]).await.remove(0);
    let drawn = yard
        .first(&at(&format!("transfer/{key}"), &[]))
        .await
        .expect("drawn from its record");
    assert!(drawn.drawn);
    assert_eq!(yard.first(&at("transfer/reefer-1", &[])).await, None);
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
