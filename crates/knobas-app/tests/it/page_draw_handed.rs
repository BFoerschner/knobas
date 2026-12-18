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
        Self::synced_with(label, config()).await
    }

    /// [`Yard::synced`], the source configured with `config`.
    async fn synced_with(label: &str, config: serde_json::Value) -> Self {
        let (pool, connector) = scratch(label).await;
        let store = tempfile::tempdir().unwrap();
        let registry = Registry::default();
        install_fixture(&pool, &registry, store.path()).await;
        let source = add_source(&pool, &registry, "yard", config).await;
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

// -- An item handed beside the shown item by a key (#3066) ----------------

impl Yard {
    /// The key of the first transfer the mirror holds that waits on a
    /// stopped channel, and that channel's id: the fixture's transfer hands
    /// it beside it by the key `channel-<waits_on>` (#3066).
    async fn waiting(&self) -> (String, String) {
        sqlx::query_as(
            "select payload->>'key', 'yard:channel-' || (payload->>'waits_on') from sync.item
              where source_id = 'yard' and kind = 'transfer'
                and jsonb_typeof(payload->'waits_on') = 'string'
              order by entity_id limit 1",
        )
        .fetch_one(&self.pool)
        .await
        .expect("a transfer waits on the channel stopped at noon")
    }

    /// 1,200 channels newer than everything the sync wrote, copied from one
    /// the sync kept under keys of their own, written past the engine, so
    /// no channel the sync wrote is among the kind's newest 1,000.
    async fn crowd_channels(&self) {
        sqlx::query(
            "with one as (select payload from sync.item
                           where source_id = 'yard' and kind = 'channel'
                           order by entity_id limit 1),
                  made as (insert into knobas.entity (id, kind)
                           select 'yard:channel-CROWD_' || n, 'channel'
                             from generate_series(1, 1200) n returning id)
             insert into sync.item (entity_id, source_id, kind, payload, item_updated_at)
             select made.id, 'yard', 'channel',
                    one.payload || jsonb_build_object('key', substr(made.id, 6)),
                    '2026-12-01T13:00:00Z'::timestamptz
               from made, one",
        )
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

/// An address whose kind declares an item beside it, by a key its payload
/// builds (#3066), is handed that item on a draw, first after the item and
/// its parent and however many newer items of its kind the mirror holds,
/// and on a read beside the payload. Nothing else of that kind is handed
/// the read.
#[tokio::test(flavor = "multi_thread")]
async fn an_item_s_declared_item_beside_it_is_handed_on_a_draw_and_on_a_read() {
    let yard = Yard::synced("handed-beside").await;
    let (key, channel) = yard.waiting().await;
    yard.crowd_channels().await;
    let address = transfer(&key);

    let shown = yard.first(&address).await;
    assert!(shown.drawn, "the mirror's draw");
    let handed = yard.handed(&shown.view).await;
    let ids: Vec<&str> = handed.iter().map(|(id, _)| id.as_str()).collect();
    let item = format!("yard:{key}");
    assert_eq!(ids[0], item);
    assert_eq!(ids[2], channel, "the channel after the item and its lane");
    assert_eq!(
        handed.iter().filter(|(id, _)| *id == channel).count(),
        1,
        "handed once"
    );

    let read = yard.read(&address).await;
    let text = read
        .sections
        .iter()
        .find(|section| section.id == "handed")
        .and_then(|section| section.blocks.first())
        .and_then(|block| match block {
            knobas_source::view::Block::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .expect("a read handed items says which");
    assert_eq!(text.lines().collect::<Vec<_>>(), [channel.as_str()]);
}

/// A change to the item handed beside the shown item sets the address's
/// held answer aside, as a change to a child does (#3066), and so does its
/// tombstone; a change to another item of its kind keeps it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_the_item_beside_sets_the_held_answer_aside() {
    let yard = Yard::synced("handed-beside-held").await;
    let (key, channel) = yard.waiting().await;
    let address = transfer(&key);
    yard.read(&address).await;
    assert!(!yard.first(&address).await.drawn, "held after the read");

    let other: String = sqlx::query_scalar(
        "select entity_id from sync.item
          where source_id = 'yard' and kind = 'channel' and entity_id <> $1
          order by entity_id limit 1",
    )
    .bind(&channel)
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    yard.reword(&other).await;
    assert!(
        !yard.first(&address).await.drawn,
        "a change to another channel keeps it"
    );

    yard.reword(&channel).await;
    assert!(
        yard.first(&address).await.drawn,
        "a change to the channel beside sets it aside"
    );

    // Its tombstone sets it aside too, and the draw no longer hands it.
    yard.read(&address).await;
    assert!(!yard.first(&address).await.drawn, "held after the read");
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(&channel)
        .execute(&yard.pool)
        .await
        .unwrap();
    let shown = yard.first(&address).await;
    assert!(shown.drawn, "the channel beside tombstoned sets it aside");
    let handed = yard.handed(&shown.view).await;
    assert!(
        handed.iter().all(|(id, _)| *id != channel),
        "a tombstoned channel is not handed"
    );
}

/// A kind that declares nothing beside it is handed exactly what #3055
/// hands (#3066): with the transfer declaring neither children nor items
/// beside it (`"opens_bare"`), a draw of its address is handed the item,
/// its parent and each other kind as the list is, and not the channel it
/// waits on, which no newest 1,000 reach; a read is asked with its payload
/// alone, handed nothing beside it.
#[tokio::test(flavor = "multi_thread")]
async fn a_kind_that_declares_nothing_beside_it_is_handed_the_item_and_its_parent() {
    let mut bare = config();
    bare["opens_bare"] = serde_json::json!(true);
    let yard = Yard::synced_with("handed-bare", bare).await;
    let (key, channel) = yard.waiting().await;
    yard.crowd_channels().await;
    let listed = yard
        .handed(&yard.first(&PageAddress::new(PAGE, "")).await.view)
        .await;
    let address = transfer(&key);

    let shown = yard.first(&address).await;
    assert!(shown.drawn, "the mirror's draw");
    let handed: Vec<String> = yard
        .handed(&shown.view)
        .await
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let item = format!("yard:{key}");
    let lane: String = sqlx::query_scalar(
        "select 'yard:' || (payload->'lane'->>'key') from sync.item where entity_id = $1",
    )
    .bind(&item)
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    let mut expected = vec![item, lane.clone()];
    expected.extend(
        listed
            .into_iter()
            .filter(|(id, kind)| kind != "transfer" && *id != lane)
            .map(|(id, _)| id),
    );
    assert_eq!(
        handed, expected,
        "the item, its lane, then the list's others"
    );
    assert!(!handed.contains(&channel), "no channel beside it");

    let read = yard.read(&address).await;
    let handed = read
        .sections
        .iter()
        .find(|section| section.id == "handed")
        .expect("a read handed the payload says so");
    assert!(handed.blocks.is_empty(), "handed its payload alone");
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

// -- A list's draw handed the mirror's counts (#3060) ----------------------

impl Yard {
    /// The counts `view` was drawn with, as the fixture lists them in its
    /// section `handed`: `None` where it was handed none.
    fn handed_counts(view: &SourceView) -> Option<Vec<knobas_source::page::RecordCount>> {
        let block = view
            .sections
            .iter()
            .find(|section| section.id == "handed")
            .expect("a view drawn from the mirror says what it was handed")
            .blocks
            .get(1)?;
        let knobas_source::view::Block::Text { text, .. } = block else {
            panic!("the counts are a text block: {block:?}");
        };
        Some(
            text.lines()
                .map(|line| serde_json::from_str(line).expect("a count"))
                .collect(),
        )
    }

    /// The rail drawn from the mirror.
    async fn rail(&self) -> knobas_source::page::PageRail {
        knobas_app::sources::crud::page_rail_drawn(
            &self.pool,
            &Self::secrets(),
            &self.registry,
            &self.live,
            "yard",
            PAGE,
        )
        .await
        .expect("the rail's draw runs")
        .expect("the fixture draws its rail")
    }

    /// The live transfers the mirror holds in `state`, in lane `lane` (its
    /// key) or every lane.
    async fn live_in(&self, state: &str, lane: Option<&str>) -> u64 {
        let n: i64 = sqlx::query_scalar(
            "select count(*) from sync.item i join knobas.entity e on e.id = i.entity_id
              where i.source_id = 'yard' and i.kind = 'transfer' and e.deleted_at is null
                and i.payload->>'state' = $1
                and ($2::text is null or i.payload->'lane'->>'key' = 'lane-' || $2)",
        )
        .bind(state)
        .bind(lane)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        u64::try_from(n).unwrap()
    }

    /// 1,200 transfers of the crowd ([`Yard::crowd`]), a third each
    /// running, waiting and failed, counted as a run would count them.
    /// The lane they are in, by its key.
    async fn crowd_counted(&self) -> String {
        let crowd = self.crowd().await;
        sqlx::query(
            "update sync.item set payload = payload || jsonb_build_object('state',
                    (array['running', 'waiting', 'failed'])[1 + (split_part(entity_id, '-', 2)::int % 3)])
              where entity_id = any($1)",
        )
        .bind(&crowd)
        .execute(&self.pool)
        .await
        .unwrap();
        knobas_sync::kind_count::recount(&self.pool, "yard")
            .await
            .expect("the counts are kept again");
        sqlx::query_scalar(
            "select substr(payload->'lane'->>'key', 6) from sync.item where entity_id = $1",
        )
        .bind(&crowd[0])
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// A connection of its own, outside the pool the draws share.
    async fn own_connection(&self) -> sqlx::PgConnection {
        use sqlx::Connection as _;
        sqlx::PgConnection::connect_with(&self.pool.connect_options())
            .await
            .unwrap()
    }

    /// Take every counts table from the readers, in a transaction on a
    /// connection of its own, held until the answer is dropped.
    async fn counts_taken(&self) -> sqlx::PgConnection {
        let mut taken = self.own_connection().await;
        for statement in [
            "begin",
            "lock table sync.kind_count_paths, sync.kind_count in access exclusive mode",
        ] {
            sqlx::query(statement).execute(&mut taken).await.unwrap();
        }
        taken
    }

    /// How many sessions wait for the counts tables, asked on `on`: of this
    /// test's database only, as a scratch database's tables can share their
    /// ids with another test's, which may take its own at the same moment.
    async fn waiting_for_counts(on: &mut sqlx::PgConnection) -> i64 {
        sqlx::query_scalar(
            "select count(distinct pid) from pg_locks
              where not granted
                and database = (select oid from pg_database where datname = current_database())
                and relation in ('sync.kind_count_paths'::regclass, 'sync.kind_count'::regclass)",
        )
        .fetch_one(on)
        .await
        .unwrap()
    }
}

/// The yard's state pills, `(state, count)` in the head's order.
fn pills(view: &SourceView) -> Vec<(String, u64)> {
    view.sections
        .iter()
        .flat_map(|section| &section.blocks)
        .find_map(|block| match block {
            knobas_source::view::Block::Filters { pills, .. } => Some(
                pills
                    .iter()
                    .map(|pill| (pill.value.clone(), pill.count.unwrap_or_default()))
                    .collect(),
            ),
            _ => None,
        })
        .expect("the yard's list has its filters")
}

/// The rail row's running, waiting and failed counts.
fn rail_counts(counts: &[knobas_source::page::RailCount]) -> Vec<u64> {
    counts.iter().map(|count| count.count).collect()
}

/// A list address of a source with more than 1,000 transfers is handed the
/// mirror's counts (#3060): the rail's, every live transfer, and the
/// fixture's pills drawn from them count every one the mirror holds, as
/// the rail's lanes do, in the whole yard and in the lane scoped.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_address_is_handed_the_mirror_s_counts_and_its_pills_count_every_item() {
    let yard = Yard::synced("handed-counts").await;
    let lane = yard.crowd_counted().await;
    let transfers = yard.live_of("transfer").await.len();
    assert!(transfers > 1200, "{transfers}");

    let shown = yard.first(&PageAddress::new(PAGE, "")).await;
    assert!(shown.drawn, "the mirror's draw");
    let counts = Yard::handed_counts(&shown.view).expect("a list is handed counts");
    let counted: u64 = counts
        .iter()
        .filter(|count| count.kind == "transfer")
        .map(|count| count.count)
        .sum();
    assert_eq!(counted, u64::try_from(transfers).unwrap(), "every transfer");
    assert_eq!(
        of_kind(&yard.handed(&shown.view).await, "transfer").len(),
        1000,
        "the records are still the newest 1,000"
    );

    let rail = yard.rail().await;
    let states = ["running", "waiting", "failed"];
    let mut live = Vec::new();
    for state in states {
        live.push(yard.live_in(state, None).await);
    }
    let drawn: Vec<u64> = pills(&shown.view)[..3].iter().map(|(_, n)| *n).collect();
    assert_eq!(
        drawn, live,
        "the pills count every transfer the mirror holds"
    );
    assert_eq!(
        drawn,
        rail_counts(&rail.rows[0].counts),
        "as the rail counts the yard"
    );

    let mut scoped = PageAddress::new(PAGE, "");
    scoped.state.insert("scope".to_owned(), vec![lane.clone()]);
    let shown = yard.first(&scoped).await;
    let row = rail.rows[0]
        .rows
        .iter()
        .find(|row| row.key == lane)
        .expect("the crowd's lane has its row");
    let mut live = Vec::new();
    for state in states {
        live.push(yard.live_in(state, Some(&lane)).await);
    }
    let drawn: Vec<u64> = pills(&shown.view)[..3].iter().map(|(_, n)| *n).collect();
    assert_eq!(drawn, live, "in lane {lane}");
    assert_eq!(
        drawn,
        rail_counts(&row.counts),
        "as the rail counts lane {lane}"
    );
}

/// The pills a list draws from the mirror's counts are those the source's
/// read draws (#3060), for each state a sync keeps whole: running, waiting,
/// failed and paused. (A full sync keeps only the newest few done.)
#[tokio::test(flavor = "multi_thread")]
async fn a_list_s_pills_drawn_from_the_counts_are_the_read_s() {
    let yard = Yard::synced("handed-counts-read").await;
    let list = PageAddress::new(PAGE, "");
    let shown = yard.first(&list).await;
    assert!(shown.drawn, "the mirror's draw");
    assert!(Yard::handed_counts(&shown.view).is_some(), "handed counts");
    let read = yard.read(&list).await;
    assert_eq!(pills(&shown.view)[..4], pills(&read)[..4]);
}

/// An address that names an item is handed no counts (#3060), and its draw
/// reads none: with the counts tables taken from every reader, it is still
/// drawn, while a list waits for them.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_naming_an_item_is_handed_no_counts_and_reads_none() {
    let yard = Yard::synced("handed-counts-item").await;
    let key = yard.ended().await;
    let mut taken = yard.counts_taken().await;
    let shown = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        yard.first(&transfer(&key)),
    )
    .await
    .expect("an item's draw waits for no count");
    assert!(shown.drawn, "the mirror's draw");
    assert_eq!(Yard::handed_counts(&shown.view), None, "handed no counts");
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            yard.first(&PageAddress::new(PAGE, ""))
        )
        .await
        .is_err(),
        "a list's draw reads the counts"
    );
    sqlx::query("rollback").execute(&mut taken).await.unwrap();
}

/// An address that names an item the mirror does not hold, one not synced
/// yet or gone, is still an item's address (#3060): its draw reads no
/// counts, so it ends with the counts tables taken from every reader.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_naming_an_item_the_mirror_lacks_reads_no_counts() {
    let yard = Yard::synced("handed-counts-unheld").await;
    let mut taken = yard.counts_taken().await;
    let shown = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        knobas_app::sources::crud::page_held(
            &yard.pool,
            &Yard::secrets(),
            &yard.registry,
            &yard.live,
            "yard",
            &transfer("lane-1-9999999"),
        ),
    )
    .await
    .expect("an item's draw waits for no count")
    .expect("the first answer runs");
    assert!(shown.is_none(), "nothing of it to draw");
    sqlx::query("rollback").execute(&mut taken).await.unwrap();
}

/// The rail and a list drawn at the same moment read the counts once
/// (#3060): while the counts tables are taken, one session waits for them,
/// not two, and both draws land once they are free, each counted alike.
#[tokio::test(flavor = "multi_thread")]
async fn the_rail_and_a_list_drawn_at_once_read_the_counts_once() {
    let yard = Arc::new(Yard::synced("handed-counts-once").await);
    let mut taken = yard.counts_taken().await;
    let rail = tokio::spawn({
        let yard = Arc::clone(&yard);
        async move { yard.rail().await }
    });
    let list = tokio::spawn({
        let yard = Arc::clone(&yard);
        async move { yard.first(&PageAddress::new(PAGE, "")).await }
    });
    let mut watch = yard.own_connection().await;
    let started = std::time::Instant::now();
    while Yard::waiting_for_counts(&mut watch).await == 0 {
        assert!(started.elapsed().as_secs() < 20, "nothing reads the counts");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Both draws have had their time to ask.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        Yard::waiting_for_counts(&mut watch).await,
        1,
        "one read of the counts"
    );
    sqlx::query("rollback").execute(&mut taken).await.unwrap();
    let (rail, list) = (rail.await.unwrap(), list.await.unwrap());
    let drawn: Vec<u64> = pills(&list.view)[..3].iter().map(|(_, n)| *n).collect();
    assert_eq!(drawn, rail_counts(&rail.rows[0].counts));
}

impl Yard {
    /// Take a table from the readers with `lock`, in a transaction on a
    /// connection of its own, held until it is rolled back.
    async fn table_taken(&self, lock: &'static str) -> sqlx::PgConnection {
        let mut taken = self.own_connection().await;
        sqlx::query("begin").execute(&mut taken).await.unwrap();
        sqlx::query(lock).execute(&mut taken).await.unwrap();
        taken
    }

    /// How many sessions wait for table `table`, asked on `on`, in this
    /// test's database only (as [`Yard::waiting_for_counts`]).
    async fn waiting_on(on: &mut sqlx::PgConnection, table: &str) -> i64 {
        sqlx::query_scalar(
            "select count(distinct pid) from pg_locks
              where not granted
                and database = (select oid from pg_database where datname = current_database())
                and relation = $1::regclass",
        )
        .bind(table)
        .fetch_one(on)
        .await
        .unwrap()
    }
}

/// The rail and a list drawn at the same moment read the mirror's records
/// and when the source last synced once (#3064): a page's first paint asks
/// both, of the same kinds. While the runs table is taken, one session
/// waits for it, not two, and both draws land once it is free, each drawn
/// from the same records.
#[tokio::test(flavor = "multi_thread")]
async fn the_rail_and_a_list_drawn_at_once_read_the_records_once() {
    let yard = Arc::new(Yard::synced("handed-records-once").await);
    let mut taken = yard
        .table_taken("lock table knobas.sync_run in access exclusive mode")
        .await;
    let rail = tokio::spawn({
        let yard = Arc::clone(&yard);
        async move { yard.rail().await }
    });
    let list = tokio::spawn({
        let yard = Arc::clone(&yard);
        async move { yard.first(&PageAddress::new(PAGE, "")).await }
    });
    let mut watch = yard.own_connection().await;
    let started = std::time::Instant::now();
    while Yard::waiting_on(&mut watch, "knobas.sync_run").await == 0 {
        assert!(started.elapsed().as_secs() < 20, "nothing reads the runs");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Both draws have had their time to ask.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        Yard::waiting_on(&mut watch, "knobas.sync_run").await,
        1,
        "one read of when the source last synced"
    );
    sqlx::query("rollback").execute(&mut taken).await.unwrap();
    let (rail, list) = (rail.await.unwrap(), list.await.unwrap());
    assert!(list.drawn, "the mirror's draw");
    assert_eq!(
        of_kind(&yard.handed(&list.view).await, "lane"),
        yard.live_of("lane").await
    );
    let drawn: Vec<u64> = pills(&list.view)[..3].iter().map(|(_, n)| *n).collect();
    assert_eq!(drawn, rail_counts(&rail.rows[0].counts));
}

/// Those of `slips` the launcher finds, each by its own transfer's key: a
/// group of the launcher's answer shows ten hits at most.
async fn slips_found(yard: &Yard, slips: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for slip in slips {
        let answer = knobas_app::commands::search::search_inner(
            &yard.pool,
            yard.registry.as_ref(),
            knobas_search::SearchQuery {
                titles: false,
                raw: slip.rsplit(':').next().unwrap().to_owned(),
                limit: 50,
                filters: knobas_search::SearchFilters {
                    sources: vec!["yard".to_owned()],
                    ..knobas_search::SearchFilters::default()
                },
            },
        )
        .await
        .unwrap();
        if answer
            .groups
            .iter()
            .flat_map(|group| &group.hits)
            .any(|hit| &hit.row.entity_id == slip)
        {
            found.push(slip.clone());
        }
    }
    found
}

/// How many items the page's nav entry counts as waiting.
async fn waiting_on_the_nav(yard: &Yard) -> u32 {
    let pages = knobas_app::sources::nav::page_counts(&yard.pool, yard.registry.as_ref())
        .await
        .unwrap();
    pages[0]
        .counts
        .iter()
        .find(|c| c.tone == knobas_source::Tone::Warn)
        .map_or(0, |c| c.count)
}

/// **An item leaves the mirror with its parent** (#2855), through the app:
/// the reader stops keeping done transfers, and the next run expires them
/// and the slip of each, which declares that it leaves with its transfer.
/// The slips are marked expired and gone from the page's draw, the launcher
/// and the nav's count, and the run is not held, though every slip but a
/// few left. A slip the reader linked stays. So do the slips of failed
/// transfers, which are still kept, and every kept trace: it stands under
/// the same transfers, and its kind declares nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_slip_leaves_with_its_transfer_and_a_kept_trace_stays() {
    let mut config = config();
    config["slips"] = serde_json::json!(true);
    let yard = Yard::synced_with("leaves-with-parent", config).await;
    let address = PageAddress::new(PAGE, "");
    let transfer_of = |slip: &String| slip.replacen("slip:", "", 1);
    let done: Vec<String> = sqlx::query_scalar(
        "select entity_id from sync.live_item
          where source_id = 'yard' and kind = 'transfer' and payload->>'state' = 'done'",
    )
    .fetch_all(&yard.pool)
    .await
    .unwrap();
    let (slips, traces) = (yard.live_of("slip").await, yard.live_of("trace").await);
    let (of_done, of_others): (Vec<String>, Vec<String>) = slips
        .iter()
        .cloned()
        .partition(|slip| done.contains(&transfer_of(slip)));
    assert!(of_done.len() >= 3 && !of_others.is_empty(), "{slips:?}");
    assert_eq!(slips_found(&yard, &slips).await, slips);
    let before = yard.first(&address).await;
    assert_eq!(of_kind(&yard.handed(&before.view).await, "slip"), slips);
    let waiting = waiting_on_the_nav(&yard).await;

    let linked = &of_done[0];
    knobas_app::commands::entity::create_link_inner(&yard.pool, linked, &of_others[0], None, None)
        .await
        .expect("the reader links a slip");
    knobas_app::sources::keeps::set_source_keep(
        &yard.pool,
        yard.registry.as_ref(),
        "yard",
        "transfer",
        "done",
        Some(knobas_source::expiry::Keep::DoNotKeep),
    )
    .await
    .unwrap();
    let mut conn = yard.connector.connect().await.unwrap();
    knobas_sync::expiry::at(
        noon(),
        knobas_sync::run_from_stored_cursor(&mut conn, &yard.pool, yard.source.as_ref()),
    )
    .await
    .expect("the run is not held");

    let expired: Vec<String> = sqlx::query_scalar(
        "select i.entity_id from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = 'yard' and i.kind = 'slip'
            and e.deleted_at is not null and e.expired
          order by i.entity_id",
    )
    .fetch_all(&yard.pool)
    .await
    .unwrap();
    assert_eq!(expired, of_done[1..], "all but the linked one");
    let mut stay = of_others.clone();
    stay.push(linked.clone());
    stay.sort();
    assert_eq!(yard.live_of("slip").await, stay);
    assert_eq!(slips_found(&yard, &slips).await, stay);
    let after = yard.first(&address).await;
    assert_eq!(of_kind(&yard.handed(&after.view).await, "slip"), stay);
    assert_eq!(
        waiting - waiting_on_the_nav(&yard).await,
        u32::try_from(expired.len()).unwrap()
    );
    assert_eq!(
        yard.live_of("trace").await,
        traces,
        "a kind that declares nothing"
    );
}
