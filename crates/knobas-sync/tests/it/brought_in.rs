//! An item a refresh brought into the mirror before any run handed it (#3183):
//! a page created in knobas, which the source's search does not list yet.
//!
//! No position names such an item, so a whole walk that misses it looks the
//! same as one that found it deleted. The engine spares it from the sweep for
//! a day, and a run asks the source for it again, so one that was deleted
//! before any run met it leaves too.

use std::sync::Mutex;

use async_trait::async_trait;
use knobas_source::{
    AuthMethod, Capability, ConnectionInfo, Cursor, KindInfo, RefreshAnswer, Sink, Source,
    SourceDescriptor, SourceError, SyncItem, WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::refresh::RefreshOutcome;
use knobas_sync::{SyncError, SyncReport};
use serde_json::json;
use sqlx::PgPool;

/// A wiki whose runs read a search index and whose refreshes read the pages
/// themselves, so the two can disagree.
struct Wiki {
    id: String,
    /// The pages the index lists, which is what a run hands.
    listed: Mutex<Vec<&'static str>>,
    /// The pages the wiki has, which is what a read by id answers.
    has: Mutex<Vec<&'static str>>,
    /// The pages a read by id fails on.
    failing: Mutex<Vec<&'static str>>,
    /// What a read by id answers for every page, whatever was asked.
    answers: Mutex<Option<SyncItem>>,
    /// The pages asked for by id, in order.
    asked: Mutex<Vec<String>>,
    /// Whether it can't go on from a position it is handed (#3145).
    refuses: Mutex<bool>,
    /// Drops the source's hold through this pool while it refuses one.
    drops_the_hold: Mutex<Option<PgPool>>,
    /// Whether it says it walked the pages whole.
    whole: Mutex<bool>,
}

impl Wiki {
    fn page(&self, key: &str) -> SyncItem {
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, key),
            kind: "page".to_owned(),
            title: format!("Page {key}"),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: json!({ "key": key, "state": "current" }),
            web_url: None,
            deleted: false,
        }
    }
}

#[async_trait]
impl Source for Wiki {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(json!({
            "id": self.id, "adapter_kind": "wiki", "name": "Wiki", "capabilities": [],
            "adapter_version": "0.1.0", "auth_methods": ["Pat"], "write_ops": [],
            "entity_kinds": [], "config_schema": { "type": "object", "properties": {} }
        }))
        .unwrap();
        d.capabilities = vec![Capability::Refresh];
        d.entity_kinds = vec![KindInfo {
            id: "page".into(),
            label: "Page".into(),
            plural: "Pages".into(),
            monogram: "PG".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        }];
        d
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        if cursor.is_some() && *self.refuses.lock().unwrap() {
            let pool = self.drops_the_hold.lock().unwrap().clone();
            if let Some(pool) = pool {
                keep(&pool, &self.id, None).await;
            }
            sink.position_refused("the index was rebuilt").await;
            return Err(SourceError::protocol("410"));
        }
        let listed = self.listed.lock().unwrap().clone();
        for key in &listed {
            sink.item(self.page(key)).await?;
        }
        if *self.whole.lock().unwrap() {
            sink.walked_whole("page").await;
        }
        if listed.is_empty() {
            return Ok(cursor.unwrap_or_default());
        }
        Ok("synced".to_owned())
    }

    async fn refresh(&self, entity: &str) -> Result<RefreshAnswer, SourceError> {
        let key = entity.rsplit_once(':').map_or(entity, |(_, key)| key);
        self.asked.lock().unwrap().push(key.to_owned());
        if self.failing.lock().unwrap().contains(&key) {
            return Err(SourceError::Unreachable("the wiki timed out".to_owned()));
        }
        if let Some(item) = self.answers.lock().unwrap().clone() {
            return Ok(RefreshAnswer::Item(item));
        }
        if self.has.lock().unwrap().contains(&key) {
            return Ok(RefreshAnswer::Item(self.page(key)));
        }
        Ok(RefreshAnswer::Gone)
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

/// Keep a hold on `goes` pages of the source `id`, accepted or not, or none.
async fn keep(pool: &PgPool, id: &str, hold: Option<(u64, bool)>) {
    let hold = hold.map(|(goes, accepted)| {
        json!({
            "kind": "page", "plural": "pages", "tombstones": goes, "live": 20,
            "accepted": accepted,
        })
    });
    sqlx::query("update knobas.source_config set tombstone_hold = $2 where id = $1")
        .bind(id)
        .bind(hold)
        .execute(pool)
        .await
        .unwrap();
}

/// Add the wiki source `id`.
async fn configure(pool: &PgPool, id: &str) {
    config::insert(
        pool,
        &InsertConfig {
            id: id.to_owned(),
            adapter_kind: "wiki".into(),
            display_name: "Wiki".into(),
            base_url: String::new(),
            auth_kind: AuthKind::Method(AuthMethod::Pat),
            config: json!({}),
            sync_interval_secs: 300,
            enabled: true,
            sync_by_hand: false,
        },
    )
    .await
    .unwrap();
}

struct Fixture {
    pool: PgPool,
    wiki: Wiki,
}

impl Fixture {
    /// A wiki whose index lists `1` and which has `1` and `2`, synced once in
    /// full: the mirror holds `1` alone.
    async fn synced() -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("wiki-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        configure(&pool, &id).await;
        let f = Self {
            pool,
            wiki: Wiki {
                id,
                listed: Mutex::new(vec!["1"]),
                has: Mutex::new(vec!["1", "2"]),
                failing: Mutex::new(Vec::new()),
                answers: Mutex::new(None),
                asked: Mutex::new(Vec::new()),
                refuses: Mutex::new(false),
                drops_the_hold: Mutex::new(None),
                whole: Mutex::new(false),
            },
        };
        f.walks_whole().await;
        f
    }

    fn lists(&self, keys: &[&'static str]) {
        *self.wiki.listed.lock().unwrap() = keys.to_vec();
    }

    fn has(&self, keys: &[&'static str]) {
        *self.wiki.has.lock().unwrap() = keys.to_vec();
    }

    fn id(&self, key: &str) -> String {
        format!("{}:{key}", self.wiki.id)
    }

    /// A run that may sweep.
    async fn walks_whole(&self) -> SyncReport {
        knobas_sync::run_once(&self.pool, &self.wiki, None)
            .await
            .unwrap()
    }

    /// A run from a position, which sweeps nothing.
    async fn runs_on(&self) -> SyncReport {
        knobas_sync::run_once(&self.pool, &self.wiki, Some("synced".to_owned()))
            .await
            .unwrap()
    }

    /// A removal of `goes` pages waits for the reader, or has their accept.
    async fn holds(&self, goes: u64, accepted: bool) {
        keep(&self.pool, &self.wiki.id, Some((goes, accepted))).await;
    }

    async fn is_held(&self) -> bool {
        sqlx::query_scalar(
            "select tombstone_hold is not null from knobas.source_config where id = $1",
        )
        .bind(&self.wiki.id)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// A run whose position the wiki refuses, so that it reads from the top
    /// where a removal is held back (#3145).
    async fn runs_from_the_top(&self) -> SyncReport {
        *self.wiki.refuses.lock().unwrap() = true;
        let report = self.runs_on().await;
        *self.wiki.refuses.lock().unwrap() = false;
        let says = report.left_out.as_deref().unwrap_or_default();
        assert!(says.starts_with("read from the top"), "{says:?}");
        report
    }

    async fn connection(&self) -> sqlx::PgConnection {
        knobas_db::test_util::test_connector()
            .await
            .connect()
            .await
            .unwrap()
    }

    /// What follows a page created in knobas: its read by id.
    async fn refreshes(&self, key: &str) -> RefreshOutcome {
        let mut conn = self.connection().await;
        let outcome = knobas_sync::refresh::refresh_item(&mut conn, &self.wiki, &self.id(key))
            .await
            .unwrap();
        self.asked();
        outcome
    }

    /// Set every time kept of what a refresh brought in back by `hours`.
    async fn hours_pass(&self, hours: i32) {
        sqlx::query(
            "update sync.item_brought_in set at = at - make_interval(hours => $2)
              where source_id = $1",
        )
        .bind(&self.wiki.id)
        .bind(hours)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// How many pages are kept in mind.
    async fn kept_in_mind(&self) -> i64 {
        sqlx::query_scalar("select count(*) from sync.item_brought_in where source_id = $1")
            .bind(&self.wiki.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// The pages asked for by id since the last look.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.wiki.asked.lock().unwrap())
    }

    /// The keys of the live pages.
    async fn live(&self) -> Vec<String> {
        sqlx::query_scalar(
            "select payload ->> 'key' from sync.live_item where source_id = $1 order by 1",
        )
        .bind(&self.wiki.id)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// How many pages the kept counts say are live (#2828).
    async fn counted(&self) -> u64 {
        let by = vec![vec!["state".to_owned()]];
        knobas_sync::kind_count::read(&self.pool, &[self.wiki.id.as_str()], "page", &by)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.items)
            .sum()
    }
}

/// The page that vanished: created in knobas, not listed yet, and the next run
/// walks whole.
#[tokio::test]
async fn a_whole_walk_spares_an_item_a_refresh_brought_in_and_no_run_has_handed() {
    let f = Fixture::synced().await;
    assert_eq!(f.refreshes("2").await, RefreshOutcome::Refreshed);

    let walk = f.walks_whole().await;
    assert_eq!(walk.swept, 0);
    assert_eq!(f.live().await, ["1", "2"]);
    assert_eq!(
        f.asked(),
        ["2"],
        "and the wiki is asked whether it is there"
    );
    f.walks_whole().await;
    assert_eq!(f.live().await, ["1", "2"], "nor does the walk after it");
}

/// Spared for a day and no longer: a page the index never lists is then the
/// walk's to judge.
#[tokio::test]
async fn an_item_brought_in_more_than_a_day_ago_is_swept() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.hours_pass(23).await;
    f.walks_whole().await;
    assert_eq!(f.live().await, ["1", "2"], "within the day");
    f.hours_pass(2).await;
    assert_eq!(f.walks_whole().await.swept, 1);
    assert_eq!(f.live().await, ["1"]);
}

/// Once a run has handed the page, the position knows it, and what a walk
/// misses is gone again.
#[tokio::test]
async fn a_run_that_hands_the_item_ends_the_sparing() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.lists(&["1", "2"]);
    f.runs_on().await;
    assert!(
        f.asked().is_empty(),
        "what the run handed is not read again"
    );

    f.lists(&["1"]);
    assert_eq!(f.walks_whole().await.swept, 1);
    assert_eq!(f.live().await, ["1"]);
    assert!(f.asked().is_empty());
}

/// A refresh of a page a run had handed brings nothing in.
#[tokio::test]
async fn a_refresh_of_an_item_the_mirror_held_live_spares_nothing() {
    let f = Fixture::synced().await;
    f.lists(&["1", "2"]);
    f.walks_whole().await;
    f.refreshes("2").await;

    f.lists(&["1"]);
    assert_eq!(f.walks_whole().await.swept, 1);
    assert_eq!(f.live().await, ["1"]);
}

/// A page the mirror held as a tombstone is back by the same read, and no run
/// has met it since.
#[tokio::test]
async fn a_refresh_that_brings_a_tombstone_back_is_spared_too() {
    let f = Fixture::synced().await;
    f.lists(&["1", "2"]);
    f.walks_whole().await;
    f.lists(&["1"]);
    f.walks_whole().await;
    assert_eq!(f.live().await, ["1"]);

    f.refreshes("2").await;
    assert_eq!(f.walks_whole().await.swept, 0);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// The page that stayed: deleted in the wiki before any run met it. An
/// ordinary run finds it, and counts it with what it removed.
#[tokio::test]
async fn an_item_a_refresh_brought_in_and_the_source_no_longer_has_leaves_with_the_next_run() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    assert_eq!(f.counted().await, 2);

    f.has(&["1"]);
    let run = f.runs_on().await;
    assert_eq!((run.swept, run.deleted), (1, 0));
    assert_eq!(f.live().await, ["1"]);
    assert_eq!(f.counted().await, 1, "the kept count moved with it");
    let title: String = sqlx::query_scalar("select title from sync.item where entity_id = $1")
        .bind(f.id("2"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(title, "Page 2", "its row is stamped, not rewritten");

    f.asked();
    assert_eq!(f.runs_on().await.swept, 0);
    assert!(f.asked().is_empty(), "a page that is gone is not asked for");
}

/// Also where the source was not synced for longer than the day: the page is
/// asked for once more, and then no longer kept in mind.
#[tokio::test]
async fn an_item_brought_in_long_ago_is_asked_for_once_more() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.hours_pass(72).await;
    f.runs_on().await;
    assert_eq!(f.asked(), ["2"]);
    f.runs_on().await;
    assert!(f.asked().is_empty());
    assert_eq!(
        f.live().await,
        ["1", "2"],
        "a run from a position sweeps nothing"
    );
}

/// The read is no part of what the run was asked to do: its failure says
/// nothing of the page and fails nothing.
#[tokio::test]
async fn a_failed_read_of_a_brought_in_item_fails_no_run() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    *f.wiki.failing.lock().unwrap() = vec!["2"];
    assert_eq!(f.walks_whole().await.upserted, 1);
    assert_eq!(f.live().await, ["1", "2"]);

    f.has(&["1"]);
    f.wiki.failing.lock().unwrap().clear();
    f.asked();
    f.runs_on().await;
    assert_eq!(f.asked(), ["2"], "the next run asks again");
    assert_eq!(f.live().await, ["1"]);
}

/// A bound on what a run reads beside its walk: the newest eight of those it
/// never asked for.
#[tokio::test]
async fn at_most_eight_brought_in_items_are_read_again_in_a_run() {
    let f = Fixture::synced().await;
    let made = ["2", "3", "4", "5", "6", "7", "8", "9", "10", "11"];
    f.has(&["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11"]);
    for key in made {
        f.refreshes(key).await;
    }
    assert_eq!(f.walks_whole().await.swept, 0, "all ten are spared");
    assert_eq!(f.asked(), ["11", "10", "9", "8", "7", "6", "5", "4"]);
}

/// A walk that handed no page sweeps no page (ADR-0003's emptiness guard),
/// and a page read by id beside it is not one it handed.
#[tokio::test]
async fn a_brought_in_item_read_again_does_not_count_as_handed() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.lists(&[]);
    assert_eq!(f.walks_whole().await.swept, 0);
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// A backfill removes nothing, so it does not ask. What it hands is handed.
#[tokio::test]
async fn a_backfill_asks_for_no_brought_in_item() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    let mut conn = f.connection().await;
    let report = knobas_sync::run_backfill(&mut conn, &f.pool, &f.wiki)
        .await
        .unwrap();
    assert_eq!(report.swept, 0);
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await, ["1", "2"]);
    f.runs_on().await;
    assert_eq!(f.live().await, ["1"], "the next ordinary run finds it gone");
}

/// Nor does it forget one nobody asked about, however long ago it came in.
#[tokio::test]
async fn a_backfill_leaves_an_old_brought_in_item_to_the_next_run() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    // Past the week after which one failed read is enough to forget it.
    f.hours_pass(8 * 24).await;
    let mut conn = f.connection().await;
    knobas_sync::run_backfill(&mut conn, &f.pool, &f.wiki)
        .await
        .unwrap();
    assert_eq!(f.live().await, ["1", "2"]);
    f.runs_on().await;
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1"]);
}

/// An adapter may say *gone* with an item marked deleted. The row keeps what
/// the mirror last held, as with any other *gone*.
#[tokio::test]
async fn an_item_answered_as_deleted_is_gone() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    let mut deleted = f.wiki.page("2");
    deleted.deleted = true;
    deleted.title = "Removed".to_owned();
    *f.wiki.answers.lock().unwrap() = Some(deleted);
    let run = f.runs_on().await;
    assert_eq!((run.swept, run.deleted), (1, 0));
    assert_eq!(f.live().await, ["1"]);
    let title: String = sqlx::query_scalar("select title from sync.item where entity_id = $1")
        .bind(f.id("2"))
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(title, "Page 2");
}

/// An answer about another item says nothing of the one asked for.
#[tokio::test]
async fn an_answer_about_another_item_removes_nothing() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    let mut other = f.wiki.page("1");
    other.deleted = true;
    *f.wiki.answers.lock().unwrap() = Some(other);
    assert_eq!(f.runs_on().await.swept, 0);
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// A run the tombstone hold rolls back asks nothing: the hold counts what the
/// walk lost, before any of these is read.
#[tokio::test]
async fn a_held_run_asks_for_no_brought_in_item() {
    let f = Fixture::synced().await;
    f.lists(&[
        "1", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
    ]);
    f.walks_whole().await;
    f.refreshes("2").await;
    f.lists(&["1"]);
    f.has(&["1"]);
    let held = knobas_sync::run_once(&f.pool, &f.wiki, None).await;
    assert!(
        matches!(held, Err(knobas_sync::SyncError::Held(_))),
        "{held:?}"
    );
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await.len(), 13);
}

/// *Remove source and its items* takes the items first, and then waits for the
/// source's row, which a run at its end holds. The run must not wait for an
/// item's row in turn.
#[tokio::test]
async fn a_run_does_not_wait_for_a_delete_that_took_a_brought_in_item() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.hours_pass(25).await;
    let mut delete = f.pool.begin().await.unwrap();
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(f.id("2"))
        .execute(&mut *delete)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), f.runs_on())
        .await
        .expect("the run waited for the delete");
    delete.commit().await.unwrap();
    assert_eq!(f.live().await, ["1"]);
}

/// A read that failed learned nothing, so it is no reason to forget the page,
/// however old. It may be gone.
#[tokio::test]
async fn a_brought_in_item_whose_read_failed_is_asked_again_after_the_day() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    *f.wiki.failing.lock().unwrap() = vec!["2"];
    f.hours_pass(25).await;
    f.runs_on().await;
    assert_eq!(f.live().await, ["1", "2"]);
    f.wiki.failing.lock().unwrap().clear();
    f.runs_on().await;
    assert_eq!(f.asked(), ["2", "2"]);
    assert_eq!(f.live().await, ["1"]);
}

/// Nor is a page forgotten that no run got to, behind eight others.
#[tokio::test]
async fn the_ninth_and_tenth_brought_in_items_are_asked_by_the_next_run() {
    let f = Fixture::synced().await;
    let made = ["2", "3", "4", "5", "6", "7", "8", "9", "10", "11"];
    f.has(&made);
    for key in made {
        f.refreshes(key).await;
    }
    f.has(&["1"]);
    f.hours_pass(25).await;
    assert_eq!(f.runs_on().await.swept, 8);
    assert_eq!(f.runs_on().await.swept, 2);
    assert_eq!(f.live().await, ["1"]);
}

/// A page whose read never answers would cost a read on every run for good.
#[tokio::test]
async fn an_item_never_answered_is_forgotten_after_seven_days() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    *f.wiki.failing.lock().unwrap() = vec!["2"];
    f.hours_pass(6 * 24).await;
    f.runs_on().await;
    f.runs_on().await;
    assert_eq!(f.asked(), ["2", "2"], "within the week");
    f.hours_pass(25).await;
    f.runs_on().await;
    assert_eq!(f.asked(), ["2"], "the last time");
    f.runs_on().await;
    assert!(f.asked().is_empty());
}

/// One nobody asked for is not forgotten by its age, so the pages past the eighth
/// leave too, however long the source was not synced (#3208).
#[tokio::test]
async fn a_week_old_item_no_run_got_to_is_asked_by_the_next_run() {
    let f = Fixture::synced().await;
    let made = ["2", "3", "4", "5", "6", "7", "8", "9", "10", "11"];
    f.has(&made);
    for key in made {
        f.refreshes(key).await;
    }
    f.has(&["1"]);
    f.hours_pass(8 * 24).await;
    assert_eq!(f.runs_on().await.swept, 8);
    assert_eq!(f.runs_on().await.swept, 2);
    assert_eq!(f.live().await, ["1"]);
}

/// Nor the one a failed read kept the run from. That read forgets its own page.
#[tokio::test]
async fn an_item_behind_a_failed_read_is_not_forgotten_by_its_age() {
    let f = Fixture::synced().await;
    f.has(&["1", "2", "3", "4"]);
    for key in ["2", "3", "4"] {
        f.refreshes(key).await;
    }
    f.has(&["1", "3", "4"]);
    *f.wiki.failing.lock().unwrap() = vec!["3"];
    f.hours_pass(8 * 24).await;
    f.runs_on().await;
    assert_eq!(f.asked(), ["4", "3"]);
    assert_eq!(f.runs_on().await.swept, 1);
    assert_eq!(f.asked(), ["2"], "the other two are forgotten");
    assert_eq!(f.live().await, ["1", "3", "4"]);
}

/// A page found gone is asked for no more, so no read ends its waiting.
#[tokio::test]
async fn the_row_of_an_item_found_gone_is_dropped_after_the_week() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    assert_eq!(f.runs_on().await.swept, 1);
    assert_eq!(f.kept_in_mind().await, 1, "it may come back within its day");
    f.hours_pass(8 * 24).await;
    f.runs_on().await;
    assert_eq!(f.kept_in_mind().await, 0);
}

/// Found gone, and back before its first day was over: the index may lag
/// behind it as long as behind a new page.
#[tokio::test]
async fn an_item_brought_in_again_is_spared_for_a_day_again() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.runs_on().await;
    assert_eq!(f.live().await, ["1"]);
    f.hours_pass(23).await;
    f.has(&["1", "2"]);
    f.refreshes("2").await;
    f.hours_pass(2).await;
    assert_eq!(f.walks_whole().await.swept, 0);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// A source that hangs costs a run one read's time.
#[tokio::test]
async fn the_reads_stop_at_the_first_one_that_fails() {
    let f = Fixture::synced().await;
    f.has(&["1", "2", "3", "4"]);
    for key in ["2", "3", "4"] {
        f.refreshes(key).await;
    }
    *f.wiki.failing.lock().unwrap() = vec!["3"];
    f.runs_on().await;
    assert_eq!(f.asked(), ["4", "3"]);
}

/// The next run starts with the page the failure kept it from, then goes by how
/// long ago each was asked for.
#[tokio::test]
async fn the_item_whose_read_failed_is_asked_last_by_the_next_run() {
    let f = Fixture::synced().await;
    f.has(&["1", "2", "3", "4"]);
    for key in ["2", "3", "4"] {
        f.refreshes(key).await;
    }
    *f.wiki.failing.lock().unwrap() = vec!["3"];
    f.runs_on().await;
    f.asked();
    f.runs_on().await;
    assert_eq!(f.asked(), ["2", "4", "3"]);
}

/// What *Remove source and its items* holds while it waits for the source's
/// row: the item and its entity (`config::delete`'s purge).
async fn a_delete_takes(f: &Fixture, key: &str) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut delete = f.pool.begin().await.unwrap();
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(f.id(key))
        .execute(&mut *delete)
        .await
        .unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(f.id(key))
        .execute(&mut *delete)
        .await
        .unwrap();
    delete
}

/// Nor for its entity, where the source says the item is gone. A run that
/// judged a role holds the source's row by then, and the delete waits for it.
#[tokio::test]
async fn a_run_does_not_wait_for_a_delete_to_tombstone_a_brought_in_item() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    let delete = a_delete_takes(&f, "2").await;
    let run = tokio::time::timeout(std::time::Duration::from_secs(10), f.runs_on())
        .await
        .expect("the run waited for the delete");
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(run.swept, 0, "the delete removes it");
    delete.commit().await.unwrap();
    assert_eq!(f.live().await, ["1"]);
}

/// The delete fails after all. The run could not act on the answer, so it is
/// no reason to forget the item.
#[tokio::test]
async fn a_brought_in_item_a_delete_held_is_asked_for_again() {
    a_delete_held_one_that_is(25).await;
}

/// However old it is: its read did not fail.
#[tokio::test]
async fn a_week_old_item_a_delete_held_is_asked_for_again() {
    a_delete_held_one_that_is(8 * 24).await;
}

async fn a_delete_held_one_that_is(hours: i32) {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.hours_pass(hours).await;
    let mut held = f.pool.begin().await.unwrap();
    sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
        .bind(f.id("2"))
        .execute(&mut *held)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), f.runs_on())
        .await
        .expect("the run waited for the delete");
    held.rollback().await.unwrap();
    assert_eq!(f.live().await, ["1", "2"]);
    assert_eq!(f.runs_on().await.swept, 1);
    assert_eq!(f.live().await, ["1"]);
}

// -- #3205: the walk from the top asks for none -------------------------------

/// **A walk from the top removes nothing that no accept covers** (#3145), and what
/// a run asks for by id is judged by nobody. So it doesn't ask, and the next run
/// does.
#[tokio::test]
async fn a_walk_from_the_top_asks_for_no_brought_in_item_and_the_next_run_does() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.holds(15, false).await;
    let report = f.runs_from_the_top().await;
    assert!(f.asked().is_empty());
    assert_eq!(report.swept, 0);
    assert_eq!(f.live().await, ["1", "2"]);
    assert!(!f.is_held().await);
    let says = report.left_out.unwrap();
    assert!(
        says.ends_with("than were held back: 0 of 15 pages"),
        "{says}"
    );

    assert_eq!(f.runs_on().await.swept, 1);
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1"]);
}

/// An accept is for what the reader was shown, and the row counts all that went.
#[tokio::test]
async fn an_accepted_walk_from_the_top_removes_what_was_accepted_and_no_brought_in_item() {
    let f = Fixture::synced().await;
    f.lists(&["1", "2", "3", "4"]);
    f.walks_whole().await;
    f.has(&["1", "2", "3", "4", "9"]);
    f.refreshes("9").await;
    f.lists(&["1", "2"]);
    f.has(&["1", "2"]);
    f.holds(3, true).await;
    let report = f.runs_from_the_top().await;
    assert!(f.asked().is_empty());
    assert_eq!(report.swept, 2);
    assert_eq!(f.live().await, ["1", "2", "9"]);
    let says = report.left_out.unwrap();
    assert!(
        says.ends_with("than were held back: 2 of 3 pages"),
        "{says}"
    );

    f.runs_on().await;
    assert_eq!(f.live().await, ["1", "2"]);
}

/// It asked nobody, so it forgets none by its age: forgotten, a page the wiki
/// lost would stay for good.
#[tokio::test]
async fn a_walk_from_the_top_forgets_no_brought_in_item_by_its_age() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.hours_pass(8 * 24).await;
    // A walk that hands no page sweeps none.
    f.lists(&[]);
    f.holds(15, false).await;
    f.runs_from_the_top().await;
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await, ["1", "2"]);
    f.runs_on().await;
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1"]);
}

/// A run that goes on from its position asks under a hold as without one.
#[tokio::test]
async fn a_run_from_its_position_under_a_hold_asks_as_before() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.holds(15, false).await;
    assert_eq!(f.runs_on().await.swept, 1);
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(f.live().await, ["1"]);
    assert!(!f.is_held().await);
}

/// It is the walk that doesn't ask, whatever became of the hold it was started
/// under.
#[tokio::test]
async fn a_walk_from_the_top_asks_for_none_with_the_hold_gone() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    f.holds(15, false).await;
    *f.wiki.drops_the_hold.lock().unwrap() = Some(f.pool.clone());
    let says = f.runs_from_the_top().await.left_out.unwrap();
    // The counts are of a hold that still stands.
    assert!(!says.contains("were held back"), "{says}");
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await, ["1", "2"]);
}

/// What it hands is handed: the next whole walk that misses it sweeps it, in
/// its first day too.
#[tokio::test]
async fn a_walk_from_the_top_that_hands_a_brought_in_item_forgets_it() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.lists(&["1", "2"]);
    f.holds(15, false).await;
    f.runs_from_the_top().await;
    f.lists(&["1"]);
    f.walks_whole().await;
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await, ["1"]);
}

// -- #3232: nor does the first sync of a source added again ------------------

/// **The first sync of a source added again over its items asks for none**: it is
/// held for any item, and this question comes after the hold. The next run, which
/// has a position, asks.
#[tokio::test]
async fn a_source_added_again_asks_for_no_brought_in_item_and_the_next_run_does() {
    let f = Fixture::synced().await;
    f.refreshes("2").await;
    f.has(&["1"]);
    assert!(config::delete(&f.pool, &f.wiki.id, false).await.unwrap());
    configure(&f.pool, &f.wiki.id).await;

    let mut conn = f.connection().await;
    let report = knobas_sync::run_from_stored_cursor(&mut conn, &f.pool, &f.wiki)
        .await
        .unwrap();
    assert!(f.asked().is_empty());
    assert_eq!(report.swept, 0);
    assert_eq!(f.live().await, ["1", "2"]);

    let report = knobas_sync::run_from_stored_cursor(&mut conn, &f.pool, &f.wiki)
        .await
        .unwrap();
    assert_eq!(f.asked(), ["2"]);
    assert_eq!(report.swept, 1);
    assert_eq!(f.live().await, ["1"]);
}

// -- #3249: a refresh of an item the source added again has not handed -------

impl Fixture {
    /// Pages 1 to 3, the source removed with them kept and added again, and its
    /// first run meets `first`.
    async fn added_again(first: &[&'static str]) -> Self {
        let f = Self::not_run_again().await;
        f.lists(first);
        f.runs().await.unwrap();
        f
    }

    /// The same, before its first run.
    async fn not_run_again() -> Self {
        let f = Self::synced().await;
        f.lists(&["1", "2", "3"]);
        f.has(&["1", "2", "3"]);
        f.walks_whole().await;
        assert!(config::delete(&f.pool, &f.wiki.id, false).await.unwrap());
        configure(&f.pool, &f.wiki.id).await;
        f
    }

    /// A run as the scheduler's, from the stored position.
    async fn runs(&self) -> Result<SyncReport, SyncError> {
        let mut conn = self.connection().await;
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, &self.wiki).await
    }

    /// The same, where the wiki says that it listed every page: `keys`.
    async fn runs_whole(&self, keys: &[&'static str]) -> Result<SyncReport, SyncError> {
        self.lists(keys);
        *self.wiki.whole.lock().unwrap() = true;
        let ran = self.runs().await;
        *self.wiki.whole.lock().unwrap() = false;
        ran
    }
}

/// **An item the source has just confirmed doesn't leave at the next whole walk**:
/// the refresh brings nothing new, and still notes the page, which the position
/// doesn't name. The run spares it and asks for it by its id, and the reader isn't
/// asked.
#[tokio::test]
async fn a_refresh_of_an_item_the_source_never_handed_spares_it_from_the_next_whole_walk() {
    let f = Fixture::added_again(&[]).await;
    assert_eq!(f.refreshes("3").await, RefreshOutcome::Unchanged);
    let report = f.runs_whole(&["1", "2"]).await.unwrap();
    assert_eq!(report.swept, 0);
    assert_eq!(f.asked(), ["3"]);
    assert_eq!(f.live().await, ["1", "2", "3"]);
}

/// One the source has lost since leaves with that question, and nobody is held for
/// it.
#[tokio::test]
async fn a_refreshed_item_the_source_lost_leaves_with_the_next_run() {
    let f = Fixture::added_again(&[]).await;
    f.refreshes("3").await;
    f.has(&["1", "2"]);
    let report = f.runs_whole(&["1", "2"]).await.unwrap();
    assert_eq!(f.asked(), ["3"]);
    assert_eq!(report.swept, 1);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// After its day it is an ordinary item, under the threshold.
#[tokio::test]
async fn a_refreshed_item_never_handed_is_swept_after_its_day() {
    let f = Fixture::added_again(&[]).await;
    f.refreshes("3").await;
    f.hours_pass(25).await;
    assert_eq!(f.runs_whole(&["1", "2"]).await.unwrap().swept, 1);
    assert_eq!(f.live().await, ["1", "2"]);
}

/// A second refresh starts no new day: the first one handed the item.
#[tokio::test]
async fn a_second_refresh_starts_no_new_day() {
    let f = Fixture::added_again(&[]).await;
    f.refreshes("3").await;
    f.hours_pass(23).await;
    f.refreshes("3").await;
    f.hours_pass(2).await;
    assert_eq!(f.runs_whole(&["1", "2"]).await.unwrap().swept, 1);
}

/// It protects itself alone: another old page the walk lacks is still asked about, and
/// the refreshed one is not in that number.
#[tokio::test]
async fn the_items_nobody_refreshed_still_ask() {
    let f = Fixture::added_again(&[]).await;
    f.refreshes("3").await;
    let Err(SyncError::Held(hold)) = f.runs_whole(&["1"]).await else {
        panic!("page 2 went unasked");
    };
    assert!(hold.never_handed, "{hold:?}");
    assert_eq!((hold.tombstones, hold.live), (1, 3));
    assert!(f.asked().is_empty());
    assert_eq!(f.live().await, ["1", "2", "3"]);
}

/// Also before the source's first run: that one is held for any item (#3232), and
/// spares this one.
#[tokio::test]
async fn a_refresh_before_the_first_run_spares_the_item_too() {
    let f = Fixture::not_run_again().await;
    f.refreshes("3").await;
    f.lists(&["1", "2"]);
    assert_eq!(f.runs().await.unwrap().swept, 0);
    assert_eq!(f.live().await, ["1", "2", "3"]);
}
