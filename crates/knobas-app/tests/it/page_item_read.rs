//! **The items of an adapter's page can be read** (#3020, ADR-0073), through
//! the app over the fixture's yard: a failed transfer is unread until it is
//! opened or marked, the rail's failed counts and the nav's count the unread
//! ones, and a list can be narrowed to them.

use std::sync::Arc;

use knobas_app::commands::entity::{mark_items_read_inner, mark_items_unread_inner};
use knobas_app::sources::item_read::{self, ItemMarkScope, UnreadList};
use knobas_app::sources::live::LiveSources;
use knobas_app::sources::{Registry, SourcesState, crud, install, nav};
use knobas_app::{DbState, Lifecycle, Profile};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::{PAGE_DRAW_RECORDS, PageAddress, PageRail, UnreadCount, UnreadOf};
use knobas_source::view::{Block, SourceView};
use knobas_source::{Source, Tone};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;
use tauri::Manager as _;

use crate::bring_up::{bring_up, mock_app, shutdown};
use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";
const NOON: &str = "2026-12-01T12:00:00Z";

struct Yard {
    pool: PgPool,
    registry: Arc<dyn AdapterRegistry>,
    live: LiveSources,
    secrets: Arc<dyn SecretStore>,
    source: Box<dyn Source>,
    connector: knobas_db::embedded::Connector,
    _store: tempfile::TempDir,
}

impl Yard {
    /// The fixture installed, `yard` a source of it, synced whole at noon.
    async fn synced(label: &str) -> Self {
        let store = tempfile::tempdir().unwrap();
        let adapters = store.path().to_owned();
        Self::synced_in(label, store, &adapters).await
    }

    /// [`Self::synced`], the fixture installed in the folder `adapters` of
    /// `store`.
    async fn synced_in(label: &str, store: tempfile::TempDir, adapters: &std::path::Path) -> Self {
        let (pool, connector) = scratch(label).await;
        let registry = Registry::default();
        install_fixture(&pool, &registry, adapters).await;
        let config = serde_json::json!({ "lanes": true, "now": NOON });
        let source = add_source(&pool, &registry, "yard", config).await;
        sqlx::query("update knobas.source_config set auth_kind = 'none' where id = 'yard'")
            .execute(&pool)
            .await
            .unwrap();
        let live = LiveSources::default();
        live.hold_in(pool.clone());
        let yard = Self {
            pool,
            registry: Arc::new(registry),
            live,
            secrets: Arc::new(MemoryStore::new()),
            source,
            connector,
            _store: store,
        };
        yard.full_sync().await;
        yard
    }

    /// The yard as a knobas started on its database has it: `profile`'s own
    /// bring-up run to its end, then its pool and its registry.
    async fn started(self, profile: &Profile) -> (Self, tauri::App<tauri::test::MockRuntime>) {
        self.pool.close().await;
        let registry = Registry::default();
        let app = mock_app(profile, &registry);
        let state = bring_up(&app, profile, &self.connector, &registry);
        assert_eq!(state, DbState::Ready);
        let pool = app.state::<Lifecycle>().pool().expect("the app's pool");
        let live = LiveSources::default();
        live.hold_in(pool.clone());
        let registry = Arc::clone(&app.state::<SourcesState>().registry);
        let yard = Self {
            pool,
            registry,
            live,
            ..self
        };
        (yard, app)
    }

    async fn full_sync(&self) {
        let run = knobas_sync::run_once(&self.pool, self.source.as_ref(), None);
        knobas_sync::expiry::at(NOON.parse().unwrap(), run)
            .await
            .expect("the yard syncs");
    }

    /// The live failed transfers, in lane `lane` (its key) or every lane:
    /// the oracle, read by the fixture's own word.
    async fn failed(&self, lane: Option<&str>) -> Vec<String> {
        sqlx::query_scalar(
            "select entity_id from sync.live_item
              where source_id = 'yard' and kind = 'transfer' and payload->>'state' = 'failed'
                and ($1::text is null or payload->'lane'->>'key' = 'lane-' || $1)
              order by entity_id",
        )
        .bind(lane)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// The rail's two answers, the one drawn from the mirror and the
    /// source's, which say the same of what is unread.
    async fn rail(&self) -> PageRail {
        let drawn = crud::page_rail_drawn(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            PAGE,
        );
        let read = crud::page_rail(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            PAGE,
        );
        let drawn = drawn.await.unwrap().expect("drawn");
        let read = read.await.unwrap().expect("answered");
        assert_eq!(sorted(&drawn), sorted(&read));
        let again = item_read::page_unread(&self.pool, self.registry.as_ref(), "yard", PAGE);
        assert_eq!(sorted_counts(again.await.unwrap()), sorted(&read));
        read
    }

    /// How many are unread in lane `lane`, or the whole yard, as the rail
    /// says it.
    async fn unread(&self, lane: Option<&str>) -> u64 {
        let parent = lane.map(|lane| format!("yard:lane-{lane}"));
        self.rail()
            .await
            .unread
            .iter()
            .filter(|count| parent.is_none() || count.parent == parent)
            .map(|count| count.count)
            .sum()
    }

    /// The nav's red count of the page.
    async fn on_nav(&self) -> u64 {
        let pages = nav::page_counts(&self.pool, self.registry.as_ref())
            .await
            .unwrap();
        let red = pages[0].counts.iter().find(|count| count.tone == Tone::Err);
        u64::from(red.expect("the kind counts its failed on the nav").count)
    }

    async fn mark(&self, scope: ItemMarkScope) -> item_read::ItemMarks {
        let (marks, _) = mark_items_read_inner(&self.pool, self.registry.as_ref(), &scope)
            .await
            .unwrap();
        marks
    }

    /// The rows of the list `address` narrowed to the unread failed
    /// transfers, as drawn from the mirror and as the source answers it.
    async fn new_rows(&self, address: &PageAddress, under: Option<&str>) -> [Vec<String>; 2] {
        let list = UnreadList {
            of: failed_transfers(),
            under: under.map(|lane| vec![format!("yard:lane-{lane}")]),
        };
        let drawn = crud::page_held_unread(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            address,
            &list,
        )
        .await
        .unwrap()
        .expect("drawn from the mirror");
        assert!(drawn.drawn);
        let read = crud::page_view_unread(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            address,
            &list,
        )
        .await
        .unwrap()
        .expect("answered");
        [rows(&drawn.view), rows(&read)]
    }
}

fn failed_transfers() -> UnreadOf {
    UnreadOf {
        kind: "transfer".to_owned(),
        tone: Tone::Err,
    }
}

fn sorted(rail: &PageRail) -> Vec<(Option<String>, u64)> {
    sorted_counts(rail.unread.clone())
}

fn sorted_counts(counts: Vec<UnreadCount>) -> Vec<(Option<String>, u64)> {
    let mut counts: Vec<(Option<String>, u64)> = counts
        .into_iter()
        .inspect(|count| assert_eq!((count.kind.as_str(), count.tone), ("transfer", Tone::Err)))
        .map(|count| (count.parent, count.count))
        .collect();
    counts.sort();
    counts
}

/// The items the first table of `view` lists, sorted.
fn rows(view: &SourceView) -> Vec<String> {
    let mut rows: Vec<String> = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .expect("a table")
        .iter()
        .filter_map(|row| row.entity.clone())
        .collect();
    rows.sort();
    rows
}

fn count(items: &[String]) -> u64 {
    u64::try_from(items.len()).unwrap()
}

/// At first every failed transfer is unread. A source's mark clears the red
/// of every row and the nav's share and writes one activity line; *Undo*
/// brings back both, and writes one. A lane's mark leaves the others, and
/// the nav entry's marks every source of the page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_mark_clears_the_rail_and_the_nav_and_undo_brings_both_back() {
    let yard = Yard::synced("item-read-marks").await;
    let (all, reefer) = (yard.failed(None).await, yard.failed(Some("reefer")).await);
    assert!(
        !reefer.is_empty() && reefer.len() < all.len(),
        "two lanes failed"
    );
    assert_eq!(yard.unread(None).await, count(&all));
    assert_eq!(yard.unread(Some("reefer")).await, count(&reefer));
    assert_eq!(yard.on_nav().await, count(&all));

    let source = ItemMarkScope::Source {
        source_id: "yard".to_owned(),
    };
    let (marks, line) = mark_items_read_inner(&yard.pool, yard.registry.as_ref(), &source)
        .await
        .unwrap();
    let line = line.expect("a press writes one line");
    assert_eq!(
        (line.verb.as_str(), &line.detail["items"]),
        ("marked read", &all.len().into())
    );
    assert_eq!((yard.unread(None).await, yard.on_nav().await), (0, 0));
    let (again, line) = mark_items_read_inner(&yard.pool, yard.registry.as_ref(), &source)
        .await
        .unwrap();
    assert!(
        again.items.is_empty() && line.is_none(),
        "nothing was left to read"
    );

    let (undone, line) = mark_items_unread_inner(&yard.pool, &marks.items, Some(marks.at))
        .await
        .unwrap();
    assert_eq!(undone.len(), all.len());
    assert_eq!(line.expect("one line").verb, "marked unread");
    assert_eq!(
        (yard.unread(None).await, yard.on_nav().await),
        (count(&all), count(&all))
    );

    let mut lane = yard
        .mark(ItemMarkScope::Under {
            source_id: "yard".to_owned(),
            entities: vec!["yard:lane-reefer".to_owned()],
            of: vec![failed_transfers()],
        })
        .await
        .items;
    lane.sort();
    assert_eq!(lane, reefer);
    assert_eq!(yard.unread(Some("reefer")).await, 0);
    let left = count(&all) - count(&reefer);
    assert_eq!((yard.unread(None).await, yard.on_nav().await), (left, left));

    yard.mark(ItemMarkScope::Page {
        page: PAGE.to_owned(),
    })
    .await;
    assert_eq!((yard.unread(None).await, yard.on_nav().await), (0, 0));

    let sent: i64 = sqlx::query_scalar("select count(*) from knobas.write_queue")
        .fetch_one(&yard.pool)
        .await
        .unwrap();
    assert_eq!(sent, 0, "no mark was queued for the source");

    // A full sync that changes nothing of them, as after a restart.
    yard.full_sync().await;
    assert_eq!((yard.unread(None).await, yard.on_nav().await), (0, 0));
}

/// Opening a transfer's address reads it, and only where it was unread: its
/// lane, the yard and the nav count one less. The yard's own address and a
/// transfer that did not fail read nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_an_item_reads_it() {
    let yard = Yard::synced("item-read-opened").await;
    let all = yard.failed(None).await;
    let one = yard.failed(Some("reefer")).await.remove(0);
    let key = one.strip_prefix("yard:").unwrap();
    let opened = async |path: &str| {
        let address = PageAddress::new(PAGE, path);
        item_read::opened(&yard.pool, yard.registry.as_ref(), "yard", &address)
            .await
            .unwrap()
    };
    let lane = yard.unread(Some("reefer")).await;
    assert_eq!(opened("").await, None);
    assert_eq!(opened(&format!("transfer/{key}")).await, Some(one.clone()));
    assert_eq!(
        opened(&format!("transfer/{key}")).await,
        None,
        "read already"
    );
    assert_eq!(yard.unread(Some("reefer")).await, lane - 1);
    assert_eq!(yard.unread(None).await, count(&all) - 1);
    assert_eq!(yard.on_nav().await, count(&all) - 1);

    let registry = yard.registry.as_ref();
    let mut asked = all.clone();
    asked.push("yard:lane-reefer".to_owned());
    let stand = item_read::stand(&yard.pool, registry, "yard", &asked)
        .await
        .unwrap();
    assert_eq!(stand.unread.len(), all.len() - 1);
    assert!(!stand.unread.contains(&one));
    assert_eq!(stand.read, [one], "a lane cannot be read and is in neither");
    let activity: i64 = sqlx::query_scalar(
        "select count(*) from knobas.activity where verb in ('marked read', 'opened')",
    )
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    assert_eq!(activity, 0, "opening writes no line");
}

/// The reader's red for *waiting* makes the waiting transfers unread with the
/// failed ones, and taking it back leaves the marks of the failed ones alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_reader_s_tone_says_what_is_unread() {
    use knobas_core::state_colours::{ToneChoice, clear, set};
    let yard = Yard::synced("item-read-tones").await;
    let failed = yard.unread(None).await;
    yard.mark(ItemMarkScope::Source {
        source_id: "yard".to_owned(),
    })
    .await;
    set(&yard.pool, "transfer", "waiting", ToneChoice::Err)
        .await
        .unwrap();
    let waiting: i64 = sqlx::query_scalar(
        "select count(*) from sync.live_item
          where kind = 'transfer' and payload->>'state' = 'waiting'",
    )
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    assert!(waiting > 0);
    assert_eq!(yard.unread(None).await, u64::try_from(waiting).unwrap());
    clear(&yard.pool, "transfer", Some("waiting"))
        .await
        .unwrap();
    assert_eq!(yard.unread(None).await, 0);
    assert!(failed > 0);
}

/// With *New* on, a list holds its unread items alone, and one that stands
/// behind 1,200 newer failed ones the reader has read is among them, drawn
/// from the mirror and still there once the source answered without it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_narrowed_to_the_unread_holds_one_the_source_does_not_send() {
    let yard = Yard::synced("item-read-new").await;
    // 1,200 newer failed transfers, written past the engine and read.
    let crowd: Vec<String> = sqlx::query_scalar(
        "with one as (select payload from sync.item
                       where source_id = 'yard' and payload->>'state' = 'failed'
                         and payload->'lane'->>'key' = 'lane-reefer'
                       order by entity_id limit 1),
              made as (insert into knobas.entity (id, kind)
                       select 'yard:reefer-' || (1000000 + n), 'transfer'
                         from generate_series(1, 1200) n returning id)
         insert into sync.item (entity_id, source_id, kind, payload, item_updated_at)
         select made.id, 'yard', 'transfer',
                one.payload || jsonb_build_object('key', substr(made.id, 6)),
                '2026-12-01T13:00:00Z'::timestamptz
           from made, one
         returning entity_id",
    )
    .fetch_all(&yard.pool)
    .await
    .unwrap();
    assert!(crowd.len() > PAGE_DRAW_RECORDS);
    let recount = knobas_sync::kind_count::recount(&yard.pool, "yard");
    recount.await.unwrap();
    let items = ItemMarkScope::Items {
        source_id: "yard".to_owned(),
        items: crowd.clone(),
    };
    assert_eq!(yard.mark(items).await.items.len(), crowd.len());

    let mut unread = yard.failed(Some("reefer")).await;
    unread.retain(|id| !crowd.contains(id));
    let mut address = PageAddress::new(PAGE, "");
    address.state = [
        ("scope".to_owned(), vec!["reefer".to_owned()]),
        ("state".to_owned(), vec!["failed".to_owned()]),
    ]
    .into();
    let [drawn, read] = yard.new_rows(&address, Some("reefer")).await;
    assert_eq!(drawn, unread);
    assert_eq!(read, unread);

    // One the source does not list as failed stands in the answer too, as the
    // mirror has it. Not one of the crowd: their numbers say they started
    // decades ago, and the page draws the last 30 minutes.
    let mirrored: String = sqlx::query_scalar(
        "update sync.item set payload = payload || '{\"state\": \"failed\"}'
          where entity_id = (select entity_id from sync.live_item
                              where source_id = 'yard' and kind = 'transfer'
                                and payload->>'state' <> 'failed'
                                and payload->'lane'->>'key' = 'lane-reefer'
                              order by entity_id desc limit 1)
         returning entity_id",
    )
    .fetch_one(&yard.pool)
    .await
    .unwrap();
    let recount = knobas_sync::kind_count::recount(&yard.pool, "yard");
    recount.await.unwrap();
    unread.push(mirrored);
    unread.sort();
    let [drawn, read] = yard.new_rows(&address, None).await;
    assert_eq!(drawn, unread);
    assert_eq!(read, unread);
}

/// The numbers beside the rail and on the nav read the kept counts of the
/// items and the marks alone, over 100,000 transfers: they answer while another
/// transaction holds every table that has a row an item.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_counts_read_no_item_of_a_large_kind() {
    use sqlx::{Connection as _, Executor as _};
    let yard = Yard::synced("item-read-large").await;
    let before = yard.unread(None).await;
    for grown in [
        "insert into knobas.entity (id, kind)
         select 'yard:rail-' || (2000000 + n), 'transfer' from generate_series(1, 100000) n",
        "insert into sync.item (entity_id, source_id, kind, payload)
         select 'yard:rail-' || (2000000 + n), 'yard', 'transfer',
                jsonb_build_object('key', 'rail-' || (2000000 + n),
                                   'state', (array['failed', 'done'])[1 + n % 2],
                                   'finished', '2026-12-01T10:00:00Z',
                                   'lane', jsonb_build_object('key', 'lane-rail', 'name', 'Rail lane'))
           from generate_series(1, 100000) n",
    ] {
        sqlx::query(grown).execute(&yard.pool).await.unwrap();
    }
    knobas_sync::kind_count::recount(&yard.pool, "yard")
        .await
        .unwrap();
    let marked: Vec<String> = (1..=30_000)
        .map(|n| format!("yard:rail-{}", 2_000_000 + n))
        .collect();
    let items = ItemMarkScope::Items {
        source_id: "yard".to_owned(),
        items: marked,
    };
    assert_eq!(yard.mark(items).await.items.len(), 15_000);

    let mut holder = sqlx::PgConnection::connect_with(&yard.pool.connect_options())
        .await
        .unwrap();
    holder
        .execute(
            "begin; lock table sync.item, sync.item_readable, knobas.entity, knobas.item_read
                      in access exclusive mode",
        )
        .await
        .unwrap();
    let registry = yard.registry.as_ref();
    let counts = async {
        let beside = item_read::page_unread(&yard.pool, registry, "yard", PAGE)
            .await
            .unwrap();
        let beside: u64 = beside.iter().map(|count| count.count).sum();
        (beside, yard.on_nav().await)
    };
    let (beside, on_nav) = tokio::time::timeout(std::time::Duration::from_secs(20), counts)
        .await
        .expect("a count waited for a table that has a row an item");
    assert_eq!((beside, on_nav), (before + 35_000, before + 35_000));
    holder.execute("rollback").await.unwrap();
}

/// The marks outlive a restart of knobas: set in one, which then quits, they
/// stand in the next one on the same database, in the rail, on the nav and in
/// the list of the new ones, as it opens and once the fills behind it are
/// through. Both start by the app's own bring-up and quit by its exit handler,
/// without a window.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn marks_outlive_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let profile = Profile::new(false, data.path());
    let adapters = install::store_dir(&profile.dir);
    let yard = Yard::synced_in("item-read-restart", data, &adapters).await;
    // No run of the scheduler's: it would expire the yard's items, whose clock
    // stands at noon.
    sqlx::query("update knobas.source_config set sync_by_hand = true where id = 'yard'")
        .execute(&yard.pool)
        .await
        .unwrap();

    let (yard, app) = yard.started(&profile).await;
    let mut left = yard.failed(None).await;
    let read = vec![left.remove(0), left.pop().unwrap()];
    assert!(!left.is_empty());
    let scope = ItemMarkScope::Items {
        source_id: "yard".to_owned(),
        items: read.clone(),
    };
    assert_eq!(yard.mark(scope).await.items.len(), read.len());
    let mut address = PageAddress::new(PAGE, "");
    address.state = [("state".to_owned(), vec!["failed".to_owned()])].into();
    let stands = async |yard: &Yard| {
        assert_eq!(yard.unread(None).await, count(&left));
        assert_eq!(yard.on_nav().await, count(&left));
        assert_eq!(
            yard.new_rows(&address, None).await,
            [left.clone(), left.clone()]
        );
    };
    stands(&yard).await;
    let rail = sorted(&yard.rail().await);
    shutdown(&app);
    assert!(yard.pool.is_closed(), "the quit closed the app's pool");

    // The last fill behind the next start marks its list whole: it is through
    // once the mark is back.
    let mut conn = yard.connector.connect().await.unwrap();
    sqlx::query("delete from sync.word_whole")
        .execute(&mut conn)
        .await
        .unwrap();
    let (yard, app) = yard.started(&profile).await;
    stands(&yard).await;
    assert_eq!(sorted(&yard.rail().await), rail);
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        while !knobas_core::word_list::whole(&yard.pool).await.unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the fills behind the start end");
    stands(&yard).await;

    // And the next press takes what was left, no more.
    let source = ItemMarkScope::Source {
        source_id: "yard".to_owned(),
    };
    let mut marked = yard.mark(source).await.items;
    marked.sort();
    assert_eq!(marked, left);
    assert_eq!((yard.unread(None).await, yard.on_nav().await), (0, 0));
    shutdown(&app);
}
