//! One sync run, against a real PostgreSQL.
//!
//! `test_util` gives every test in this file the *same* database, and they
//! run concurrently, so each test below syncs a source id unique to itself.
//! Only the mock's own test uses `mock`, which is why it may assert absolute
//! row counts for that source.

use knobas_core::entity::EntityRef;
use knobas_source::{
    Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError, SyncItem, WriteOp,
};
use knobas_source_mock::MockSource;
use sqlx::PgPool;
use uuid::Uuid;

#[tokio::test]
async fn mock_sync_lands_in_postgres_and_is_searchable() {
    let pool = knobas_db::test_util::test_pool().await;
    let pool = &pool;
    knobas_db::migrate::run(pool).await.unwrap();

    let src = MockSource::new();
    let report = knobas_sync::run_once(pool, &src, None).await.unwrap();
    assert!(
        report.upserted > 10,
        "expected the full fixture, got {}",
        report.upserted
    );

    // idempotent: second full run upserts the same rows, no dupes
    let again = knobas_sync::run_once(pool, &src, None).await.unwrap();
    assert_eq!(report.upserted, again.upserted);
    // The mock emits a fixed fixture, so a second full sync sees everything
    // again: nothing is stale and nothing is swept. (The mock declares
    // `full_sync_exhaustive`, so this is the sweep deciding there is nothing
    // to do -- not the gate skipping it.)
    assert_eq!(report.swept, 0);
    assert_eq!(again.swept, 0);
    assert!(
        src.descriptor()
            .entity_kinds
            .iter()
            .all(|k| k.full_sync_exhaustive),
        "the assertion above is only meaningful for an exhaustive full sync"
    );
    let (cnt,): (i64,) = sqlx::query_as("select count(*) from sync.item where source_id = 'mock'")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(cnt as u64, report.upserted);

    // incremental from the cursor is a no-op
    let inc = knobas_sync::run_once(pool, &src, Some(report.cursor.clone()))
        .await
        .unwrap();
    assert_eq!(inc.upserted, 0);

    // and the synced corpus is visible to the launcher's view
    let (found,): (i64,) = sqlx::query_as(
        "select count(*) from sync.live_item
          where entity_id = 'mock:PAY-231'
            and fts @@ websearch_to_tsquery('english', 'sepa retry')",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(found, 1, "the mock's PAY-231 must be findable after a sync");

    // sync wrote an activity line
    let acts = knobas_core::activity::recent(pool, 50, None).await.unwrap();
    assert!(
        acts.iter()
            .any(|a| a.actor == "sync:mock" && a.verb == "synced")
    );
    // ...one per run that changed something, and none for the no-op: a
    // five-minute scheduler must not bury the log in "synced nothing".
    let (lines,): (i64,) =
        sqlx::query_as("select count(*) from knobas.activity where actor = 'sync:mock'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(
        lines, 2,
        "two runs changed something, the incremental did not"
    );
}

/// An adapter under the test's control: it emits exactly the items it is given
/// and, if asked, falls over after having emitted them.
struct FakeSource {
    id: String,
    items: Vec<SyncItem>,
    /// Report a failure *after* pushing everything, to prove that items
    /// already accepted by the sink are rolled back with the run.
    fail_at_end: bool,
}

impl FakeSource {
    fn new(id: &str, items: Vec<SyncItem>) -> Self {
        Self {
            id: id.to_owned(),
            items,
            fail_at_end: false,
        }
    }

    fn failing(id: &str, items: Vec<SyncItem>) -> Self {
        Self {
            fail_at_end: true,
            ..Self::new(id, items)
        }
    }
}

#[async_trait::async_trait]
impl Source for FakeSource {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(),
            adapter_kind: "fake".to_owned(),
            name: "Fake".to_owned(),
            // P12: `Search` means server-side search, which this fake has no
            // entry point for; it is read-only, so it declares nothing.
            capabilities: Vec::new(),
            adapter_version: "0.1.0".to_owned(),
            auth_methods: Vec::new(),
            accepts_account: false,
            min_sync_interval_secs: 60,
            roles: Vec::new(),
            source_actions: Vec::new(),
            clone_from: Vec::new(),
            url_forms: Vec::new(),
            mirror_listings: Vec::new(),
            web_sign_in: None,
            web_links: None,
            tree_shape: None,
            tree_sections: None,
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            write_ops: Vec::new(),
            entity_kinds: vec![KindInfo {
                id: "ticket".to_owned(),
                label: "Ticket".to_owned(),
                plural: "Tickets".to_owned(),
                monogram: "TK".to_owned(),
                // Everything it is given, every run: the engine's sweep may
                // tombstone what it stops emitting.
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            // Nothing declared: this stand-in has no payload shapes to
            // read, so every path-driven read misses on it (#277).
            payload_paths: Vec::new(),
        }
    }

    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        // A fake that connects to nothing: `Default` is exactly "connected,
        // nothing to report".
        Ok(knobas_source::ConnectionInfo::default())
    }

    async fn sync(
        &self,
        _cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        for item in &self.items {
            sink.item(item.clone()).await?;
        }
        if self.fail_at_end {
            return Err(SourceError::Unreachable("simulated: gave up".to_owned()));
        }
        Ok(format!("at-{}", self.items.len()))
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only".to_owned()))
    }

    /// No workflow: this fake declares no `transition` write op, which is the
    /// contract battery's rule for when the read is refused (#498).
    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

/// One item in `source`'s namespace.
fn item(source: &str, key: &str, title: &str, deleted: bool) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, key),
        kind: "ticket".to_owned(),
        title: title.to_owned(),
        body_text: format!("{title} body"),
        author: Some("mara".to_owned()),
        updated_at: None,
        payload: serde_json::json!({ "key": key }),
        web_url: None,
        deleted,
    }
}

/// `n` distinct items in `source`'s namespace.
fn many(source: &str, n: usize) -> Vec<SyncItem> {
    (0..n)
        .map(|i| item(source, &format!("BULK-{i}"), &format!("bulk {i}"), false))
        .collect()
}

/// A migrated pool, and a source id no other test uses.
async fn fixture() -> (PgPool, String) {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let id = format!("fake-{}", Uuid::new_v4());
    (pool, id)
}

/// Give `id` a configured source, so its cursor has somewhere to land.
async fn configure(pool: &PgPool, id: &str) {
    sqlx::query(
        r#"insert into knobas.source_config
               (id, kind, display_name, base_url, auth_kind, cursor)
           values ($1, 'fake', 'Fake', 'http://localhost', 'none', 'before')"#,
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn cursor_of(pool: &PgPool, id: &str) -> Option<String> {
    let (cursor,): (Option<String>,) =
        sqlx::query_as("select cursor from knobas.source_config where id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    cursor
}

async fn deleted_at(pool: &PgPool, entity: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let (at,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("select deleted_at from knobas.entity where id = $1")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    at
}

/// The adapter's `web_url` reaches the mirror, or *Open in browser* has
/// nothing to open (interfaces §2.5, P5).
#[tokio::test]
async fn the_mirror_stores_the_item_web_url() {
    let (pool, id) = fixture().await;
    let with_url = SyncItem {
        web_url: Some("https://tidewater.example/browse/TIDE-9".to_owned()),
        ..item(&id, "TIDE-9", "has a page", false)
    };
    knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![with_url]), None)
        .await
        .unwrap();

    let (stored,): (Option<String>,) =
        sqlx::query_as("select web_url from sync.item where entity_id = $1")
            .bind(format!("{id}:TIDE-9"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored.as_deref(),
        Some("https://tidewater.example/browse/TIDE-9")
    );

    // An adapter that stops reporting one clears it, exactly like the title:
    // the mirror is refreshed wholesale, never merged.
    knobas_sync::run_once(
        &pool,
        &FakeSource::new(&id, vec![item(&id, "TIDE-9", "has a page", false)]),
        None,
    )
    .await
    .unwrap();
    let (stored,): (Option<String>,) =
        sqlx::query_as("select web_url from sync.item where entity_id = $1")
            .bind(format!("{id}:TIDE-9"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, None);

    // ...and **the other direction**, which is the one issue #495 turns on: an
    // item already in the mirror with no URL gains one when the adapter starts
    // reporting it, without waiting for the item to change in the source. The
    // clause above only ever witnessed a URL being cleared, so a coalescing
    // upsert -- `coalesce(i.web_url, old.web_url)`, the shape
    // `item_updated_at` genuinely has one line above it -- would have passed
    // it while leaving every TeamCity build in the mirror unopenable until it
    // was re-synced from nothing.
    let regained = SyncItem {
        web_url: Some("https://ci.tidewater.example/buildConfiguration/Payout_Build/9".to_owned()),
        ..item(&id, "TIDE-9", "has a page", false)
    };
    knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![regained]), None)
        .await
        .unwrap();
    let (stored,): (Option<String>,) =
        sqlx::query_as("select web_url from sync.item where entity_id = $1")
            .bind(format!("{id}:TIDE-9"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        stored.as_deref(),
        Some("https://ci.tidewater.example/buildConfiguration/Payout_Build/9")
    );
}

/// A remote deletion tombstones the entity without dropping it -- links point
/// at it -- keeps the first deletion's timestamp across repeated runs, and is
/// undone when the source hands the item back.
#[tokio::test]
async fn a_deleted_item_tombstones_its_entity_and_can_come_back() {
    let (pool, id) = fixture().await;
    let gone = format!("{id}:TIDE-2");

    let live = vec![
        item(&id, "TIDE-1", "stays", false),
        item(&id, "TIDE-2", "vanishes", false),
    ];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, live.clone()), None)
        .await
        .unwrap();
    assert_eq!((report.upserted, report.deleted), (2, 0));
    assert_eq!(deleted_at(&pool, &gone).await, None);

    let with_deletion = vec![live[0].clone(), item(&id, "TIDE-2", "vanishes", true)];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, with_deletion.clone()), None)
        .await
        .unwrap();
    // The tombstoned item is still written -- `deleted` counts a subset of
    // `upserted` -- so the UI keeps its last-known title.
    assert_eq!((report.upserted, report.deleted), (2, 1));
    let first = deleted_at(&pool, &gone).await.expect("tombstoned");
    let (title,): (String,) = sqlx::query_as("select title from sync.item where entity_id = $1")
        .bind(&gone)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title, "vanishes");

    // syncing the deletion again does not restamp it
    knobas_sync::run_once(&pool, &FakeSource::new(&id, with_deletion), None)
        .await
        .unwrap();
    assert_eq!(deleted_at(&pool, &gone).await, Some(first));

    // and the item coming back clears the tombstone
    knobas_sync::run_once(&pool, &FakeSource::new(&id, live), None)
        .await
        .unwrap();
    assert_eq!(deleted_at(&pool, &gone).await, None);
}

/// The cursor is stored for a configured source, and only for one: a run
/// against a source with no configuration row must not invent one.
#[tokio::test]
async fn the_cursor_lands_in_an_existing_source_config_only() {
    let (pool, id) = fixture().await;
    configure(&pool, &id).await;
    assert_eq!(cursor_of(&pool, &id).await.as_deref(), Some("before"));

    let src = FakeSource::new(&id, vec![item(&id, "TIDE-9", "cursor", false)]);
    let report = knobas_sync::run_once(&pool, &src, None).await.unwrap();
    assert_eq!(report.cursor, "at-1");
    assert_eq!(cursor_of(&pool, &id).await, Some(report.cursor));

    let (_, unconfigured) = fixture().await;
    let src = FakeSource::new(
        &unconfigured,
        vec![item(&unconfigured, "TIDE-9", "x", false)],
    );
    knobas_sync::run_once(&pool, &src, None).await.unwrap();
    let (rows,): (i64,) = sqlx::query_as("select count(*) from knobas.source_config where id = $1")
        .bind(&unconfigured)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "a sync must not configure a source for itself");
}

/// A run is all-or-nothing: an adapter that fails *after a batch has already
/// been written* leaves no rows, no cursor and no activity line behind.
///
/// The item count crosses `BATCH` deliberately. Below it nothing is ever sent
/// to the database before the failure, so the test would pass on an engine with
/// no transaction at all.
#[tokio::test]
async fn an_adapter_failure_rolls_the_whole_run_back() {
    let (pool, id) = fixture().await;
    configure(&pool, &id).await;

    let items = many(&id, knobas_sync::BATCH + 1);
    assert!(
        items.len() > knobas_sync::BATCH,
        "must force a mid-run flush"
    );
    let src = FakeSource::failing(&id, items);
    let err = knobas_sync::run_once(&pool, &src, None).await.unwrap_err();
    assert!(
        matches!(
            err,
            knobas_sync::SyncError::Source(SourceError::Unreachable(_))
        ),
        "{err:?}"
    );

    assert_eq!(
        rows_for(&pool, &id).await,
        0,
        "the flushed batch rolled back"
    );
    assert_eq!(entities_for(&pool, &id).await, 0);
    assert_eq!(cursor_of(&pool, &id).await.as_deref(), Some("before"));
    let (acts,): (i64,) = sqlx::query_as("select count(*) from knobas.activity where actor = $1")
        .bind(format!("sync:{id}"))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(acts, 0);
}

/// Entity ids are global, so a source may only write its own namespace --
/// otherwise one adapter could overwrite another's rows.
///
/// Probed by entity id, not by `source_id`: the stray row would have been
/// written with *this* source's id in the `source_id` column, so counting by
/// `somebody-else` would be zero whether the guard works or not.
#[tokio::test]
async fn an_item_outside_the_sources_namespace_is_refused() {
    let (pool, id) = fixture().await;

    let stray = item("somebody-else", "TIDE-4", "not yours", false);
    let src = FakeSource::new(&id, vec![stray]);
    let err = knobas_sync::run_once(&pool, &src, None).await.unwrap_err();
    assert!(
        matches!(err, knobas_sync::SyncError::Source(SourceError::Sink(_))),
        "{err:?}"
    );
    assert!(!entity_exists(&pool, "somebody-else:TIDE-4").await);
    assert!(!mirror_exists(&pool, "somebody-else:TIDE-4").await);
    assert_eq!(rows_for(&pool, &id).await, 0);
}

/// An id `EntityRef::parse` would reject, and a kind the descriptor never
/// declared, are both refused: `EntityRef::new` validates nothing, and the SPI
/// battery only proves an adapter *was* well-behaved when it was last tested.
#[tokio::test]
async fn an_unaddressable_id_or_undeclared_kind_is_refused() {
    let (pool, id) = fixture().await;

    let blank_key = SyncItem {
        entity: EntityRef::new(&id, "   "),
        ..item(&id, "ignored", "blank key", false)
    };
    let err = knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![blank_key]), None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, knobas_sync::SyncError::Source(SourceError::Sink(_))),
        "{err:?}"
    );

    let undeclared = SyncItem {
        kind: "monitor".to_owned(),
        ..item(&id, "TIDE-5", "wrong kind", false)
    };
    let err = knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![undeclared]), None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, knobas_sync::SyncError::Source(SourceError::Sink(_))),
        "{err:?}"
    );
    assert_eq!(rows_for(&pool, &id).await, 0);
}

/// A source id that cannot be a namespace is refused before any work happens:
/// `jira:eu` would make `jira:eu:PAY-1` parse as namespace `jira`, and `note`
/// would write into the local notes' namespace -- either one defeats the
/// per-item namespace guard, which can only compare against the id it is given.
#[tokio::test]
async fn a_source_id_that_cannot_be_a_namespace_is_refused() {
    let (pool, id) = fixture().await;

    for bad in ["", "   ", "jira:eu", "note", "CTX"] {
        let src = FakeSource::new(bad, vec![item(bad, "TIDE-6", "nope", false)]);
        let err = knobas_sync::run_once(&pool, &src, None).await.unwrap_err();
        assert!(
            matches!(err, knobas_sync::SyncError::BadSourceId { .. }),
            "{bad:?}: {err:?}"
        );
    }
    // the well-formed neighbour still syncs
    knobas_sync::run_once(&pool, &FakeSource::new(&id, many(&id, 1)), None)
        .await
        .unwrap();
    assert_eq!(rows_for(&pool, &id).await, 1);
}

/// An item the source gives no `updated_at` for keeps the timestamp already
/// stored. Restamping it to `now()` every run would make an untouched item look
/// freshly edited on every poll -- and "recently updated" is what the UI sorts
/// by.
#[tokio::test]
async fn a_re_sync_without_an_updated_at_does_not_restamp_the_entity() {
    let (pool, id) = fixture().await;
    let entity = format!("{id}:TIDE-8");

    let undated = FakeSource::new(&id, vec![item(&id, "TIDE-8", "no timestamp", false)]);
    knobas_sync::run_once(&pool, &undated, None).await.unwrap();
    let first = updated_at(&pool, &entity).await;

    knobas_sync::run_once(&pool, &undated, None).await.unwrap();
    assert_eq!(
        updated_at(&pool, &entity).await,
        first,
        "a re-sync with no source timestamp must not bump updated_at"
    );

    // but a source that *does* say when it changed still wins
    let stated = chrono::DateTime::parse_from_rfc3339("2026-08-24T09:15:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let dated = SyncItem {
        updated_at: Some(stated),
        ..item(&id, "TIDE-8", "timestamped", false)
    };
    knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![dated]), None)
        .await
        .unwrap();
    assert_eq!(updated_at(&pool, &entity).await, stated);
    assert_eq!(item_updated_at(&pool, &entity).await, Some(stated));

    // and the mirror keeps it too: the two columns hold the same fact, so a
    // later undated sync must not leave them disagreeing.
    knobas_sync::run_once(&pool, &undated, None).await.unwrap();
    assert_eq!(updated_at(&pool, &entity).await, stated);
    assert_eq!(
        item_updated_at(&pool, &entity).await,
        Some(stated),
        "sync.item.item_updated_at must survive an undated re-sync too"
    );
}

/// Two pushes of one entity inside a *single* batch collapse into one upsert.
///
/// Postgres refuses an `on conflict do update` that would touch the same row
/// twice in one statement ("cannot affect row a second time"), so without the
/// dedupe this run fails outright rather than miscounting.
#[tokio::test]
async fn the_same_entity_twice_in_one_batch_is_one_upsert() {
    let (pool, id) = fixture().await;

    let items = vec![
        item(&id, "TIDE-10", "first", false),
        item(&id, "TIDE-10", "second", false),
    ];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();

    assert_eq!(report.upserted, 1);
    assert_eq!(rows_for(&pool, &id).await, 1);
    let (title,): (String,) = sqlx::query_as("select title from sync.item where entity_id = $1")
        .bind(format!("{id}:TIDE-10"))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title, "second", "the last push in a batch wins");
}

/// An entity that flips state across a batch boundary is still one row, and
/// the run's `deleted` count follows its *latest* write in both directions.
#[tokio::test]
async fn a_state_flip_across_a_batch_boundary_adjusts_the_deleted_count() {
    let (pool, id) = fixture().await;
    let flipper = format!("{id}:BULK-0");

    // live in the first batch, tombstoned in the second
    let mut items = many(&id, knobas_sync::BATCH);
    items.push(item(&id, "BULK-0", "bulk 0", true));
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(
        (report.upserted, report.deleted),
        (knobas_sync::BATCH as u64, 1)
    );
    assert!(deleted_at(&pool, &flipper).await.is_some());

    // tombstoned in the first batch, alive again in the second
    let mut items = many(&id, knobas_sync::BATCH);
    items[0] = item(&id, "BULK-0", "bulk 0", true);
    items.push(item(&id, "BULK-0", "bulk 0", false));
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(
        (report.upserted, report.deleted),
        (knobas_sync::BATCH as u64, 0)
    );
    assert_eq!(deleted_at(&pool, &flipper).await, None);
}

async fn rows_for(pool: &PgPool, source_id: &str) -> i64 {
    let (rows,): (i64,) = sqlx::query_as("select count(*) from sync.item where source_id = $1")
        .bind(source_id)
        .fetch_one(pool)
        .await
        .unwrap();
    rows
}

/// Entities in `source_id`'s namespace, counted without going through
/// `sync.item` -- the two tables are what a rollback has to clear together.
async fn entities_for(pool: &PgPool, source_id: &str) -> i64 {
    let (rows,): (i64,) = sqlx::query_as("select count(*) from knobas.entity where id like $1")
        .bind(format!("{source_id}:%"))
        .fetch_one(pool)
        .await
        .unwrap();
    rows
}

async fn entity_exists(pool: &PgPool, entity: &str) -> bool {
    let (found,): (bool,) =
        sqlx::query_as("select exists(select 1 from knobas.entity where id=$1)")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    found
}

async fn mirror_exists(pool: &PgPool, entity: &str) -> bool {
    let (found,): (bool,) =
        sqlx::query_as("select exists(select 1 from sync.item where entity_id=$1)")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    found
}

async fn item_updated_at(pool: &PgPool, entity: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let (at,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("select item_updated_at from sync.item where entity_id = $1")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    at
}

/// Entity ids matching `term` in the launcher's corpus.
///
/// Asked of `sync.live_item` rather than through `knobas-search`: what the
/// engine owes the launcher is a *view* with the tombstoned rows gone, and a
/// test that went through the search crate would be asserting that crate's
/// ranking as much as this one's writes.
async fn live_matches(pool: &PgPool, term: &str) -> Vec<String> {
    sqlx::query_scalar(
        "select entity_id from sync.live_item
          where fts @@ websearch_to_tsquery('english', $1)
          order by entity_id",
    )
    .bind(term)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn updated_at(pool: &PgPool, entity: &str) -> chrono::DateTime<chrono::Utc> {
    let (at,): (chrono::DateTime<chrono::Utc>,) =
        sqlx::query_as("select updated_at from knobas.entity where id = $1")
            .bind(entity)
            .fetch_one(pool)
            .await
            .unwrap();
    at
}

/// The activity line is written *after* the commit, so its failure cannot
/// un-write the sync -- and must not be reported as if it had.
///
/// Failing the run there tells the caller nothing landed while the entities,
/// the mirror rows and the cursor are all durable. A scheduler would retry a
/// run that already happened; the UI would show an error over data that is
/// sitting in the database. The line is a log entry: losing one is worth a
/// warning, not a lie about the outcome.
///
/// The failure is arranged with a trigger keyed on *this* run's actor, so
/// nothing else writing the shared log is disturbed.
#[tokio::test]
async fn a_failing_activity_line_does_not_fail_a_committed_sync() {
    let (pool, id) = fixture().await;
    configure(&pool, &id).await;
    let actor = format!("sync:{id}");
    let guard = format!("reject_{}", Uuid::new_v4().simple());

    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"create function knobas.{guard}() returns trigger language plpgsql as $$
           begin
             if new.actor = '{actor}' then
               raise exception 'the activity log is down';
             end if;
             return new;
           end $$"#
    )))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "create trigger {guard} before insert on knobas.activity
         for each row execute function knobas.{guard}()"
    )))
    .execute(&pool)
    .await
    .unwrap();

    let src = FakeSource::new(&id, vec![item(&id, "TIDE-12", "committed", false)]);
    let outcome = knobas_sync::run_once(&pool, &src, None).await;

    // Dropped before asserting: a failure here must not leave the shared log
    // with a trigger on it for the rest of the file.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "drop trigger {guard} on knobas.activity"
    )))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "drop function knobas.{guard}()"
    )))
    .execute(&pool)
    .await
    .unwrap();

    let report = outcome.expect("a committed sync must survive a failed activity line");
    assert_eq!(report.upserted, 1);
    assert_eq!(rows_for(&pool, &id).await, 1, "the run's data is committed");
    assert_eq!(cursor_of(&pool, &id).await.as_deref(), Some("at-1"));
    let (lines,): (i64,) = sqlx::query_as("select count(*) from knobas.activity where actor = $1")
        .bind(&actor)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(lines, 0, "the line is the part that did not land");
}

/// A tombstone hides the entity from search while its mirror row stays put:
/// the launcher must stop offering something that no longer exists upstream,
/// but the row is what still holds its last-known title for anything already
/// pointing at it.
#[tokio::test]
async fn a_tombstoned_item_leaves_search_but_keeps_its_mirror_row() {
    let (pool, id) = fixture().await;
    let entity = format!("{id}:TIDE-7");
    // A token no other test's corpus contains, so the query matches this item
    // alone even though every test shares one database.
    let token = format!("zq{}", Uuid::new_v4().simple());

    let live = FakeSource::new(&id, vec![item(&id, "TIDE-7", &token, false)]);
    knobas_sync::run_once(&pool, &live, None).await.unwrap();
    let matches = live_matches(&pool, &token).await;
    assert_eq!(matches, vec![entity.clone()]);

    let gone = FakeSource::new(&id, vec![item(&id, "TIDE-7", &token, true)]);
    knobas_sync::run_once(&pool, &gone, None).await.unwrap();
    let matches = live_matches(&pool, &token).await;
    assert!(
        matches.is_empty(),
        "a tombstoned entity must not answer search: {matches:?}"
    );

    let (title,): (String,) = sqlx::query_as("select title from sync.item where entity_id = $1")
        .bind(&entity)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(title, token, "the mirror row survives the tombstone");
}

// -- #3231: what PostgreSQL can't hold of an item -----------------------------

/// `n` characters PostgreSQL can't compress much. 6,000 fit in no index of it.
fn noise(n: usize) -> String {
    let mut text = String::new();
    while text.len() < n {
        text.push_str(&Uuid::new_v4().simple().to_string());
    }
    text.truncate(n);
    text
}

/// `item`, of an author too long for the index on them.
fn too_large(item: SyncItem) -> SyncItem {
    SyncItem {
        author: Some(noise(6000)),
        ..item
    }
}

/// What `source`'s activity lines say was not stored.
async fn logged(pool: &PgPool, source: &str) -> Vec<serde_json::Value> {
    sqlx::query_scalar("select detail -> 'not_stored' from knobas.activity where actor = $1")
        .bind(format!("sync:{source}"))
        .fetch_all(pool)
        .await
        .unwrap()
}

/// The titles of `source`'s live items, by key, as both tables hold them.
async fn titles(pool: &PgPool, source: &str) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "select i.payload ->> 'key', i.title, e.title
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.source_id = $1 and e.deleted_at is null
          order by 1",
    )
    .bind(source)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn titled(pairs: &[(&str, &str)]) -> Vec<(String, String, String)> {
    pairs
        .iter()
        .map(|(key, title)| ((*key).to_owned(), (*title).to_owned(), (*title).to_owned()))
        .collect()
}

/// **One item the database can't index is left out, named, and stops nothing
/// else**: not its batch, not the next one, not the position. The activity line
/// keeps what the source's row says only until the next run.
#[tokio::test]
async fn an_item_too_large_to_index_is_not_stored_and_its_batch_is_written() {
    let (pool, id) = fixture().await;
    configure(&pool, &id).await;
    let mut items = many(&id, knobas_sync::BATCH + 2);
    items[250] = too_large(items[250].clone());
    let n = items.len();

    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(report.upserted, n as u64 - 1);
    assert_eq!(
        report.left_out,
        Some(format!(
            "1 item too large to index was not stored: {id}:BULK-250"
        ))
    );
    let stored = titles(&pool, &id).await;
    assert_eq!(stored.len(), n - 1);
    assert!(stored.iter().all(|(key, ..)| key != "BULK-250"));
    assert_eq!(cursor_of(&pool, &id).await, Some(format!("at-{n}")));

    assert_eq!(
        logged(&pool, &id).await,
        [serde_json::json!({ "count": 1, "ids": [format!("{id}:BULK-250")] })]
    );
}

/// Also where that item was all the source had to say, and its position is the
/// same: the activity line is the only word of it that stays.
#[tokio::test]
async fn a_run_whose_only_item_was_not_stored_is_in_the_activity() {
    let (pool, id) = fixture().await;
    let source = FakeSource::new(&id, vec![too_large(item(&id, "A", "a", false))]);
    knobas_sync::run_once(&pool, &source, Some("at-1".to_owned()))
        .await
        .unwrap();
    assert_eq!(
        logged(&pool, &id).await,
        [serde_json::json!({ "count": 1, "ids": [format!("{id}:A")] })]
    );
}

/// An item left out and then, in a later batch, handed as gone is nothing that is
/// missing.
#[tokio::test]
async fn an_item_not_stored_that_is_gone_by_the_end_is_not_named() {
    let (pool, id) = fixture().await;
    let mut items = vec![too_large(item(&id, "A", "a", false))];
    items.extend(many(&id, knobas_sync::BATCH));
    items.push(too_large(item(&id, "A", "a", true)));
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(report.left_out, None);
}

/// Each remaining index-size limit leaves only its own item out (title, author,
/// web address, id), while a body with >1 MiB of words is now stored whole with
/// a capped search vector (#3243).
#[tokio::test]
async fn each_thing_too_large_to_index_leaves_only_its_item_out() {
    let (pool, id) = fixture().await;
    let words: String = (0..130_000).map(|_| format!("w{} ", noise(9))).collect();
    let plain = |key: &str| item(&id, key, key, false);
    let items = vec![
        plain("a"),
        SyncItem {
            body_text: words,
            ..plain("b-words")
        },
        SyncItem {
            title: noise(6000),
            ..plain("c-title")
        },
        too_large(plain("d-author")),
        SyncItem {
            web_url: Some(format!("https://example.com/{}", noise(6000))),
            ..plain("e-address")
        },
        plain(&format!("f-{}", noise(6000))),
        plain("g"),
    ];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(report.upserted, 3);
    assert_eq!(
        titles(&pool, &id).await,
        titled(&[("a", "a"), ("b-words", "b-words"), ("g", "g")])
    );
    let says = report.left_out.unwrap();
    assert!(
        says.starts_with("4 items too large to index were not stored: ")
            && says.ends_with(" and 1 more"),
        "{says}"
    );
}

/// **An oversized `body_text` (>1.2 MB) is stored whole and searchable by title
/// and beginning text** (#3243): PostgreSQL's `to_tsvector` is fed a bounded
/// prefix while `sync.item.body_text` holds the complete text, leaving zero
/// unstored items.
#[tokio::test]
async fn an_oversized_body_text_is_stored_whole_and_searchable_by_title_and_beginning() {
    let (pool, id) = fixture().await;
    let mut body = String::from("opening_beacon_word ");
    for _ in 0..120_000 {
        body.push('w');
        body.push_str(&noise(9));
        body.push(' ');
    }
    body.push_str("trailing_tail_sentinel");
    assert!(body.len() > 1_200_000, "body len = {}", body.len());

    let page = SyncItem {
        title: "Runbook for oversized log paste".to_owned(),
        body_text: body.clone(),
        ..item(&id, "BIG-1", "Runbook for oversized log paste", false)
    };
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![page]), None)
        .await
        .unwrap();
    assert_eq!((report.upserted, report.left_out), (1, None));
    let activity_not_stored: Vec<Option<serde_json::Value>> =
        sqlx::query_scalar("select detail -> 'not_stored' from knobas.activity where actor = $1")
            .bind(format!("sync:{id}"))
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        activity_not_stored.iter().all(Option::is_none),
        "expected zero unstored items in activity: {activity_not_stored:?}"
    );

    let entity_id = format!("{id}:BIG-1");
    let (stored_body, matches_title, matches_start, matches_tail): (String, bool, bool, bool) =
        sqlx::query_as(
            "select body_text,
                    fts @@ websearch_to_tsquery('english', 'Runbook oversized'),
                    fts @@ websearch_to_tsquery('english', 'opening_beacon_word'),
                    fts @@ websearch_to_tsquery('english', 'trailing_tail_sentinel')
               from sync.item
              where entity_id = $1",
        )
        .bind(&entity_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored_body, body);
    assert!(matches_title, "searchable by title");
    assert!(matches_start, "searchable by beginning text");
    assert!(!matches_tail, "tail past the index cap is not in fts");

    let matches_search_copy: bool = sqlx::query_scalar(
        "select fts @@ websearch_to_tsquery('english', 'opening_beacon_word')
           from sync.item_search
          where entity_id = $1",
    )
    .bind(&entity_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(matches_search_copy, "search copy is also searchable");
}

/// Two in one batch are both found, in one half or in two.
#[tokio::test]
async fn two_such_items_in_one_batch_are_both_found() {
    let (pool, id) = fixture().await;
    for (first, second) in [(1, 5), (0, 1), (6, 7)] {
        let mut items = many(&id, 8);
        for at in [first, second] {
            items[at] = too_large(items[at].clone());
        }
        let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
            .await
            .unwrap();
        assert_eq!(report.upserted, 6);
        assert_eq!(
            report.left_out,
            Some(format!(
                "2 items too large to index were not stored: {id}:BULK-{first}, \
                 {id}:BULK-{second}"
            ))
        );
    }
}

/// **A NUL is taken out and the item is stored**, wherever it stood. Nobody is
/// told: nothing of the text is missing.
#[tokio::test]
async fn a_nul_is_removed_and_the_item_is_stored() {
    let (pool, id) = fixture().await;
    let odd = SyncItem {
        title: "Ber\0th".to_owned(),
        body_text: "north\0 quay".to_owned(),
        author: Some("ma\0ra".to_owned()),
        web_url: Some("https://example.com/\x001".to_owned()),
        payload: serde_json::json!({
            "key": "N", "a\0b": ["x\0y", { "deep\0er": "\0" }], "written": "\\u0000", "n": 1.5,
        }),
        ..item(&id, "N", "", false)
    };
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, vec![odd]), None)
        .await
        .unwrap();
    assert_eq!((report.upserted, report.left_out), (1, None));
    let stored: (String, String, String, String, serde_json::Value) = sqlx::query_as(
        "select title, body_text, author, web_url, payload from sync.item where entity_id = $1",
    )
    .bind(format!("{id}:N"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        (
            "Berth".to_owned(),
            "north quay".to_owned(),
            "mara".to_owned(),
            "https://example.com/1".to_owned(),
            serde_json::json!({
                "key": "N", "ab": ["xy", { "deeper": "" }], "written": "\\u0000", "n": 1.5,
            }),
        )
    );
}

/// A date before the first one PostgreSQL knows is no date, and leaves the one it
/// stored. It isn't moved to the nearest it knows.
#[tokio::test]
async fn a_date_postgres_cannot_hold_is_no_date() {
    use chrono::TimeZone as _;
    let (pool, id) = fixture().await;
    let at = |year| chrono::Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single();
    let dated = |key: &str, year| SyncItem {
        updated_at: at(year),
        ..item(&id, key, "dated", false)
    };
    let run = async |items| {
        knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
            .await
            .unwrap()
    };
    run(vec![dated("old", 2026), dated("far", -4711)]).await;
    let report = run(vec![
        dated("old", -5000),
        dated("new", -4712),
        dated("far", -4711),
    ])
    .await;
    assert_eq!(report.left_out, None);
    let stored: Vec<(String, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "select payload ->> 'key', item_updated_at from sync.item where source_id = $1 order by 1",
    )
    .bind(&id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored,
        [
            ("far".to_owned(), at(-4711)),
            ("new".to_owned(), None),
            ("old".to_owned(), at(2026)),
        ]
    );
}

/// An id is never changed: without its NUL it is another item's, whose copy it
/// would overwrite.
#[tokio::test]
async fn an_id_with_a_nul_is_not_stored_and_fails_no_run() {
    let (pool, id) = fixture().await;
    let odd = SyncItem {
        entity: EntityRef::new(&id, "TIDE\0-1"),
        ..item(&id, "TIDE-1", "the odd one", false)
    };
    let items = vec![item(&id, "TIDE-1", "the plain one", false), odd];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!(report.upserted, 1);
    assert_eq!(
        report.left_out.as_deref(),
        Some("1 item whose id holds a NUL was not stored")
    );
    assert_eq!(
        logged(&pool, &id).await,
        [serde_json::json!({ "count": 1, "ids": [format!("{id}:TIDE\\0-1")] })],
        "by its own id, and not by the plain one's"
    );
    assert_eq!(
        titles(&pool, &id).await,
        titled(&[("TIDE-1", "the plain one")])
    );
}

/// **The copy the mirror holds stays as it was, in both tables, and no sweep takes
/// it**: the source still has the item. Its kind arrived, so what the walk did not
/// meet leaves, also where nothing else of the kind was handed.
#[tokio::test]
async fn an_item_not_stored_keeps_the_copy_the_mirror_holds() {
    let (pool, id) = fixture().await;
    let both = vec![
        item(&id, "A", "as it was", false),
        item(&id, "B", "gone soon", false),
    ];
    knobas_sync::run_once(&pool, &FakeSource::new(&id, both), None)
        .await
        .unwrap();
    let grown = vec![too_large(item(&id, "A", "renamed", false))];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, grown), None)
        .await
        .unwrap();
    assert_eq!((report.upserted, report.swept), (0, 1));
    assert_eq!(titles(&pool, &id).await, titled(&[("A", "as it was")]));

    // Handed again in a form that fits, it is stored.
    let fits = vec![item(&id, "A", "renamed", false)];
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, fits), None)
        .await
        .unwrap();
    assert_eq!(report.left_out, None);
    assert_eq!(titles(&pool, &id).await, titled(&[("A", "renamed")]));
}

/// The tombstone hold doesn't count them either: eleven of twenty would be held.
#[tokio::test]
async fn items_not_stored_are_not_counted_by_the_hold() {
    let (pool, id) = fixture().await;
    knobas_sync::run_once(&pool, &FakeSource::new(&id, many(&id, 20)), None)
        .await
        .unwrap();
    let mut items = many(&id, 20);
    for item in items.iter_mut().take(11) {
        *item = too_large(item.clone());
    }
    let report = knobas_sync::run_once(&pool, &FakeSource::new(&id, items), None)
        .await
        .unwrap();
    assert_eq!((report.upserted, report.swept), (9, 0));
    assert_eq!(titles(&pool, &id).await.len(), 20);
}

/// An item handed as deleted needs nothing of what it holds: its copy goes, and
/// nothing is left to say.
#[tokio::test]
async fn a_refused_tombstone_tombstones_the_copy() {
    let (pool, id) = fixture().await;
    let live = vec![
        item(&id, "A", "stays", false),
        item(&id, "B", "goes", false),
    ];
    knobas_sync::run_once(&pool, &FakeSource::new(&id, live), None)
        .await
        .unwrap();
    let gone = vec![
        too_large(item(&id, "B", "goes", true)),
        too_large(item(&id, "C", "never held", true)),
    ];
    let source = FakeSource::new(&id, gone);
    let report = knobas_sync::run_once(&pool, &source, Some("at-2".to_owned()))
        .await
        .unwrap();
    assert_eq!((report.deleted, report.left_out), (1, None));
    assert_eq!(titles(&pool, &id).await, titled(&[("A", "stays")]));
    assert!(deleted_at(&pool, &format!("{id}:B")).await.is_some());
}

/// More than a hundred is not about an item, so the run fails and writes nothing.
/// A hundred still go through.
#[tokio::test]
async fn more_than_the_ceiling_fails_the_run_and_writes_nothing() {
    let (pool, id) = fixture().await;
    configure(&pool, &id).await;
    let of = |n| {
        let mut items = many(&id, 102);
        items.iter_mut().take(n).for_each(|item| {
            *item = too_large(item.clone());
        });
        FakeSource::new(&id, items)
    };
    let err = knobas_sync::run_once(&pool, &of(101), None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, knobas_sync::SyncError::Source(SourceError::Sink(_))),
        "{err:?}"
    );
    assert!(titles(&pool, &id).await.is_empty());
    assert_eq!(cursor_of(&pool, &id).await.as_deref(), Some("before"));

    let report = knobas_sync::run_once(&pool, &of(100), None).await.unwrap();
    assert_eq!(report.upserted, 2);
}
