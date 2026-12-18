//! **What an adapter page's draw is handed, and when a held answer gives
//! way to it** (spec #3047, #3054, #3055): through the app, over the
//! fixture's yard synced into a scratch database. With `"draw_handed"` the
//! fixture draws the ids of the records it was handed in a section of its
//! own, which the test reads as the adapter saw them.

use std::collections::BTreeMap;
use std::sync::Arc;

use knobas_app::sources::Registry;
use knobas_app::sources::live::{LiveSources, ShownView};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::SourceView;
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";

fn config() -> serde_json::Value {
    serde_json::json!({
        "lanes": true, "traces": true, "now": NOON, "kept_script": true, "draw_handed": true,
    })
}

fn noon() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(NOON)
        .unwrap()
        .with_timezone(&chrono::Utc)
}

/// The fixture installed, source `yard` of it with the yard, its kept
/// traces and its kept memory's script on at noon, synced once.
struct Yard {
    pool: PgPool,
    registry: Arc<dyn AdapterRegistry>,
    live: LiveSources,
    source: Box<dyn knobas_source::Source>,
    connector: knobas_db::embedded::Connector,
    _store: tempfile::TempDir,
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
        let live = LiveSources::default();
        live.hold_in(pool.clone());
        let yard = Self {
            pool,
            registry: Arc::new(registry),
            live,
            source,
            connector,
            _store: store,
        };
        yard.full_sync().await;
        yard
    }

    /// A full sync of the yard at noon: every transfer it keeps handed
    /// again, each one the mirror already holds as it is only stamped.
    async fn full_sync(&self) {
        knobas_sync::expiry::at(
            noon(),
            knobas_sync::run_once(&self.pool, self.source.as_ref(), None),
        )
        .await
        .expect("the yard syncs");
    }

    fn secrets() -> Arc<dyn SecretStore> {
        Arc::new(MemoryStore::new())
    }

    /// What the page draws of `address` before the source answers.
    async fn first(&self, address: &PageAddress) -> ShownView {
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
        .expect("something to draw")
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
        self.live.settled().await;
        view
    }

    /// The ids of the records `view` was drawn from, in the order handed,
    /// each with its kind as the mirror holds it.
    async fn handed(&self, view: &SourceView) -> Vec<(String, String)> {
        let text = view
            .sections
            .iter()
            .find(|section| section.id == "handed")
            .and_then(|section| section.blocks.first())
            .and_then(|block| match block {
                knobas_source::view::Block::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .expect("a view drawn from the mirror says what it was handed");
        let ids: Vec<String> = text.lines().map(str::to_owned).collect();
        let kinds: BTreeMap<String, String> =
            sqlx::query_as("select entity_id, kind from sync.item where entity_id = any($1)")
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .unwrap()
                .into_iter()
                .collect();
        ids.into_iter()
            .map(|id| {
                let kind = kinds.get(&id).cloned().unwrap_or_default();
                (id, kind)
            })
            .collect()
    }

    /// The ids of the live items of `kind` the mirror holds, sorted.
    async fn live_of(&self, kind: &str) -> Vec<String> {
        sqlx::query_scalar(
            "select i.entity_id from sync.item i join knobas.entity e on e.id = i.entity_id
              where i.source_id = 'yard' and i.kind = $1 and e.deleted_at is null
              order by i.entity_id",
        )
        .bind(kind)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// 1,200 transfers newer than everything the sync wrote, copied from one
    /// the sync kept under keys of their own (`<lane>-<number>`), written
    /// past the engine. Their ids.
    async fn crowd(&self) -> Vec<String> {
        sqlx::query_scalar(
            "with one as (select payload, split_part(payload->>'key', '-', 1) as lane
                            from sync.item where source_id = 'yard' and kind = 'transfer'
                           order by entity_id limit 1),
                  keys as (select one.lane || '-' || (1000000 + n) as key
                             from one, generate_series(1, 1200) n),
                  made as (insert into knobas.entity (id, kind)
                           select 'yard:' || key, 'transfer' from keys returning id)
             insert into sync.item (entity_id, source_id, kind, payload, item_updated_at)
             select made.id, 'yard', 'transfer',
                    one.payload || jsonb_build_object('key', substr(made.id, 6)),
                    '2026-12-01T13:00:00Z'::timestamptz
               from made, one
             returning entity_id",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

/// The ids of `handed` of `kind`, sorted.
fn of_kind(handed: &[(String, String)], kind: &str) -> Vec<String> {
    let mut ids: Vec<String> = handed
        .iter()
        .filter(|(_, k)| k == kind)
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

/// A list address is handed each kind's newest 1,000 records (#2823,
/// #3054): with 1,200 transfers newer than the rest, only those, 1,000 of
/// them, and every channel and lane the mirror holds beside them.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_address_is_handed_each_kind_s_newest_thousand_and_a_small_kind_whole() {
    let yard = Yard::synced("handed-list").await;
    let crowd = yard.crowd().await;
    let shown = yard.first(&PageAddress::new(PAGE, "")).await;
    assert!(shown.drawn, "the mirror's draw");

    let handed = yard.handed(&shown.view).await;
    let transfers = of_kind(&handed, "transfer");
    assert_eq!(transfers.len(), 1000);
    assert!(
        transfers.iter().all(|id| crowd.contains(id)),
        "only the newest transfers"
    );
    let channels = yard.live_of("channel").await;
    assert!(!channels.is_empty());
    assert_eq!(of_kind(&handed, "channel"), channels, "every channel");
    assert_eq!(of_kind(&handed, "lane"), yard.live_of("lane").await);
    assert_eq!(handed.len(), 1000 + channels.len() + 3, "nothing else");
}

/// A list address's held answer is set aside by the source's stamp alone
/// (#3054, #3055): a sync that only stamps what the mirror holds keeps it,
/// and a sync that writes an item sets it aside for the mirror's draw.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_address_s_held_answer_survives_a_sync_that_wrote_nothing() {
    let yard = Yard::synced("handed-list-held").await;
    let address = PageAddress::new(PAGE, "");
    yard.read(&address).await;
    assert!(!yard.first(&address).await.drawn, "held after the read");

    yard.full_sync().await;
    assert!(
        !yard.first(&address).await.drawn,
        "a sync that changed nothing keeps the held answer"
    );

    // One transfer's title reworded past the engine: the next sync writes
    // the yard's back.
    let reworded = sqlx::query(
        "update sync.item set title = 'Reworded'
          where entity_id = (select entity_id from sync.item
                              where source_id = 'yard' and kind = 'transfer'
                              order by entity_id limit 1)",
    )
    .execute(&yard.pool)
    .await
    .unwrap();
    assert_eq!(reworded.rows_affected(), 1);
    yard.full_sync().await;
    assert!(
        yard.first(&address).await.drawn,
        "a sync that wrote items sets it aside"
    );
}

impl Yard {
    /// The key of the first transfer the mirror holds that has ended, which
    /// the yard keeps a trace of under it (#2937).
    async fn ended(&self) -> String {
        sqlx::query_scalar(
            "select payload->>'key' from sync.item
              where source_id = 'yard' and kind = 'transfer'
                and jsonb_typeof(payload->'finished') = 'string'
              order by entity_id limit 1",
        )
        .fetch_one(&self.pool)
        .await
        .expect("a transfer has ended by noon")
    }

    /// Reword item `id`'s title past the engine, as a source's change would
    /// write it.
    async fn reword(&self, id: &str) {
        let reworded =
            sqlx::query("update sync.item set title = title || ' (reworded)' where entity_id = $1")
                .bind(id)
                .execute(&self.pool)
                .await
                .unwrap();
        assert_eq!(reworded.rows_affected(), 1, "{id}");
    }
}

/// A transfer's address.
fn transfer(key: &str) -> PageAddress {
    PageAddress::new(PAGE, format!("transfer/{key}"))
}

/// An address that names an item is handed that item, its parent and its
/// children (#3055), and each other kind the page draws as a list address
/// is: none of the item's own kind but itself, however many the mirror
/// holds.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_naming_an_item_is_handed_it_its_parent_and_children_and_no_siblings() {
    let yard = Yard::synced("handed-item").await;
    let key = yard.ended().await;
    yard.crowd().await;
    let shown = yard.first(&transfer(&key)).await;
    assert!(shown.drawn, "the mirror's draw");

    let handed = yard.handed(&shown.view).await;
    let ids: Vec<&str> = handed.iter().map(|(id, _)| id.as_str()).collect();
    let lane: String = sqlx::query_scalar(
        "select 'yard:' || (payload->'lane'->>'key') from sync.item where entity_id = $1",
    )
    .bind(format!("yard:{key}"))
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    let item = format!("yard:{key}");
    let trace = format!("yard:trace:{key}");
    assert_eq!(
        ids[..3],
        [item.as_str(), lane.as_str(), trace.as_str()],
        "the item, its lane, its kept trace first"
    );
    assert_eq!(
        of_kind(&handed, "transfer"),
        std::slice::from_ref(&item),
        "no sibling"
    );
    assert_eq!(of_kind(&handed, "trace"), std::slice::from_ref(&trace));
    assert_eq!(of_kind(&handed, "lane"), yard.live_of("lane").await);
    assert_eq!(of_kind(&handed, "channel"), yard.live_of("channel").await);
    let channels = yard.live_of("channel").await.len();
    assert_eq!(handed.len(), 2 + 3 + channels, "each once, nothing else");
}

/// An item address's held answer is set aside only by a change to what it
/// drew (#3055): a sync that only stamps keeps it, and so does one that
/// changes a sibling; a child that comes back sets it aside, and so does a
/// change to the item itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_item_address_s_held_answer_gives_way_only_to_a_change_of_the_item_or_under_it() {
    let yard = Yard::synced("handed-item-held").await;
    let key = yard.ended().await;
    let address = transfer(&key);
    // Its kept trace tombstoned before the read, so the next sync brings it
    // back under the transfer.
    sqlx::query("update knobas.entity set deleted_at = $2 where id = $1")
        .bind(format!("yard:trace:{key}"))
        .bind(noon())
        .execute(&yard.pool)
        .await
        .unwrap();
    yard.read(&address).await;
    assert!(!yard.first(&address).await.drawn, "held after the read");

    yard.full_sync().await;
    // The sync above lifted the tombstone: the child came back.
    assert!(
        yard.first(&address).await.drawn,
        "a child that came back sets the held answer aside"
    );

    yard.read(&address).await;
    yard.full_sync().await;
    assert!(
        !yard.first(&address).await.drawn,
        "a sync that only stamped keeps it"
    );

    let sibling: String = sqlx::query_scalar(
        "select entity_id from sync.item
          where source_id = 'yard' and kind = 'transfer' and entity_id <> $1
          order by entity_id limit 1",
    )
    .bind(format!("yard:{key}"))
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    yard.reword(&sibling).await;
    yard.full_sync().await;
    assert!(
        !yard.first(&address).await.drawn,
        "a sync that changed a sibling keeps it"
    );

    yard.reword(&format!("yard:trace:{key}")).await;
    assert!(
        yard.first(&address).await.drawn,
        "a changed child sets it aside"
    );

    yard.read(&address).await;
    yard.reword(&format!("yard:{key}")).await;
    assert!(
        yard.first(&address).await.drawn,
        "a change to the item sets it aside"
    );

    // The next sync writes the yard's item and trace back over the rewording.
    yard.read(&address).await;
    yard.full_sync().await;
    assert!(
        yard.first(&address).await.drawn,
        "a sync that changed the item and its child sets it aside"
    );

    // A second trace under the transfer, as a source's new child arrives.
    yard.read(&address).await;
    assert!(!yard.first(&address).await.drawn, "held after the read");
    let added = sqlx::query(
        "with made as (insert into knobas.entity (id, kind) values ($1 || '-again', 'trace')
                       returning id)
         insert into sync.item (entity_id, source_id, kind, payload)
         select made.id, 'yard', 'trace', i.payload
           from made, sync.item i
          where i.entity_id = $1",
    )
    .bind(format!("yard:trace:{key}"))
    .execute(&yard.pool)
    .await
    .unwrap();
    assert_eq!(added.rows_affected(), 1);
    assert!(
        yard.first(&address).await.drawn,
        "a child added sets it aside"
    );
}

impl Yard {
    /// The source's answer for `address`, without waiting for its hold.
    async fn read_only(&self, address: &PageAddress) -> SourceView {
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
}

/// **A read answers before its held copy is stored** (#3056): with every
/// write to the held answers held back by another transaction, a page's
/// reads still answer; once it lets go, the newer of two reads of one
/// address is the one held, and a later draw finds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_answers_before_its_held_copy_is_stored_and_the_newer_is_held() {
    let yard = Yard::synced("held-behind").await;
    let address = PageAddress::new(PAGE, "");
    // On a pool of its own: the page's reads keep the yard's.
    let other = yard.connector.pool(1).await.expect("a second pool");
    let mut blocker = other.begin().await.unwrap();
    sqlx::query("lock table sync.held_read in exclusive mode")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let reads = async {
        let first = yard.read_only(&address).await;
        // The yard's clock on ten minutes: the second read draws another
        // yard.
        let moved = knobas_app::sources::crud::reachable_transitions(
            &yard.pool,
            &Yard::secrets(),
            &yard.registry,
            &yard.live,
            "yard:kept:set yard-ahead 600",
        )
        .await
        .expect("the script runs");
        assert_eq!(moved, ["ok"]);
        let second = yard.read_only(&address).await;
        (first, second)
    };
    let (first, second) = tokio::time::timeout(std::time::Duration::from_secs(20), reads)
        .await
        .expect("both reads answered while their held copies could not be written");
    assert_ne!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap(),
        "the two reads drew two yards"
    );

    blocker.rollback().await.unwrap();
    yard.live.settled().await;
    let held = yard.first(&address).await;
    assert!(!held.drawn, "the read is held");
    assert_eq!(
        serde_json::to_value(&held.view).unwrap(),
        serde_json::to_value(&second).unwrap(),
        "the newer read is the one held"
    );
}

/// **A kind that is not searchable stays a full kind** (#3050): the
/// fixture declares its kept traces not searchable, so a kept trace synced
/// through the app leaves no row in the words or the first-letter index and
/// the launcher never offers it, by its title or by its first letters, and
/// it still opens at its own address and is handed to its transfer's.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_trace_is_never_found_and_still_opens_and_is_drawn() {
    let yard = Yard::synced("not-searchable").await;
    let key = yard.ended().await;
    let trace = format!("yard:trace:{key}");
    let (title, copies, initials): (String, i64, i64) = sqlx::query_as(
        "select i.title,
                (select count(*) from sync.item_search s where s.entity_id = i.entity_id),
                (select count(*) from sync.item_initial x where x.entity_id = i.entity_id)
           from sync.item i where i.entity_id = $1",
    )
    .bind(&trace)
    .fetch_one(&yard.pool)
    .await
    .expect("the kept trace is mirrored");
    assert_eq!((copies, initials), (0, 0));
    // The picker holds no name of it.
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&yard.pool).await.unwrap();
    assert!(
        !picker
            .pick(&title, &knobas_search::picker::Limits::default())
            .ids()
            .contains(&trace),
        "the picker offers it"
    );

    let searcher =
        knobas_search::Searcher::declaring(yard.pool.clone(), yard.registry.descriptors())
            .await
            .unwrap();
    for (raw, titles) in [
        (title.as_str(), false),
        (title.as_str(), true),
        ("tr", true),
    ] {
        let answer = searcher
            .search(knobas_search::SearchQuery {
                titles,
                raw: raw.to_owned(),
                limit: 40,
                filters: knobas_search::SearchFilters {
                    sources: vec!["yard".to_owned()],
                    ..knobas_search::SearchFilters::default()
                },
            })
            .await
            .unwrap();
        assert!(
            answer.groups.iter().all(|group| group.kind != "trace"),
            "{raw:?}, titles: {titles}: {answer:?}"
        );
    }

    let opened =
        knobas_app::commands::entity::get_entity_inner(&yard.pool, yard.registry.as_ref(), &trace)
            .await
            .expect("the kept trace opens at its address");
    assert_eq!(opened.row.entity_id, trace);
    assert_eq!(opened.row.title, title);
    let shown = yard.first(&transfer(&key)).await;
    assert!(shown.drawn, "the mirror's draw");
    assert_eq!(
        of_kind(&yard.handed(&shown.view).await, "trace"),
        std::slice::from_ref(&trace)
    );
}
