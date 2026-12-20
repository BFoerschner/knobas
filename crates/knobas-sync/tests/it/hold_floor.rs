//! What the tombstone hold (#2702) costs a run that cannot be held, and that
//! it judges the others as before (#3112).
//!
//! A run is held for at least ten tombstones of a kind, so one with fewer in
//! all asks the mirror nothing. One at or past ten reads what was live before
//! it from the mirror as committed, on a connection that is not its own.
//! `tombstone_hold.rs` has the hold itself.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use knobas_db::embedded::Connector;
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, UnderAnswer, WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::refresh::{Lock, RefreshOutcome};
use knobas_sync::{SyncError, SyncReport};
use sqlx::PgPool;

/// What the next run, or the next walk under a parent, hands.
#[derive(Clone, Default)]
struct Handed {
    /// Each item's kind and key, and whether it is handed as deleted.
    items: Vec<(&'static str, String, bool)>,
    /// The kinds it says it walked whole.
    whole: Vec<&'static str>,
    /// Looks at the source from outside once everything is handed.
    peek: Option<Peek>,
}

/// What others see of the source while a run of it is at its end.
#[derive(Clone)]
struct Peek {
    connector: Connector,
    saw: Arc<Mutex<Option<Saw>>>,
}

#[derive(Debug, PartialEq)]
struct Saw {
    /// A refresh that does not wait for the source's lock.
    refresh: RefreshOutcome,
    /// Whether a direct write waits for that lock.
    direct_write_waits: bool,
    /// The live books, as committed.
    live: i64,
}

/// A library of three exhaustive kinds, handing what [`Handed`] says.
#[derive(Clone)]
struct Library {
    id: String,
    next: Arc<Mutex<Handed>>,
}

impl Library {
    fn item(&self, kind: &str, key: &str, deleted: bool) -> SyncItem {
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, key),
            kind: kind.to_owned(),
            title: format!("{key} title"),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted,
        }
    }
}

#[async_trait]
impl Source for Library {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": self.id, "adapter_kind": "library", "name": "Library", "capabilities": [],
            "adapter_version": "0.1.0", "auth_methods": ["Pat"], "write_ops": [],
            "entity_kinds": [], "config_schema": { "type": "object", "properties": {} }
        }))
        .unwrap();
        d.entity_kinds = ["book", "film", "map"]
            .map(|kind| KindInfo {
                id: kind.into(),
                label: kind.into(),
                plural: format!("{kind}s"),
                monogram: "LB".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            })
            .into();
        d
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        _cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        let next = self.next.lock().unwrap().clone();
        for (kind, key, deleted) in &next.items {
            sink.item(self.item(kind, key, *deleted)).await?;
        }
        for kind in &next.whole {
            sink.walked_whole(kind).await;
        }
        if let Some(peek) = &next.peek {
            let saw = self.look(&peek.connector).await;
            *peek.saw.lock().unwrap() = Some(saw);
        }
        Ok("handed".to_owned())
    }

    async fn refresh_under(
        &self,
        _entity: &str,
        _cursor: Option<&str>,
    ) -> Result<UnderAnswer, SourceError> {
        let next = self.next.lock().unwrap().clone();
        Ok(UnderAnswer::Walked {
            items: next
                .items
                .iter()
                .map(|(kind, key, deleted)| self.item(kind, key, *deleted))
                .collect(),
            cursor: None,
        })
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

impl Library {
    /// From another connection: what a refresh, a direct write and a count
    /// make of the source now.
    async fn look(&self, connector: &Connector) -> Saw {
        let mut conn = connector.connect().await.unwrap();
        let book = format!("{}:old-1", self.id);
        let refresh = knobas_sync::refresh::refresh_item_under(&mut conn, self, &book, Lock::Try)
            .await
            .unwrap();
        let live = live(&mut conn, &self.id, "book").await;
        let write = knobas_sync::refresh::write_direct(
            &mut conn,
            self,
            self.item("book", "written", false),
        );
        let mut outside = connector.connect().await.unwrap();
        let waiting = async {
            while !sqlx::query_scalar::<_, bool>(
                "select exists (select 1 from pg_locks l join pg_database d on d.oid = l.database
                                 where l.locktype = 'advisory' and not l.granted
                                   and d.datname = current_database())",
            )
            .fetch_one(&mut outside)
            .await
            .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let direct_write_waits = tokio::select! {
            _ = write => false,
            () = waiting => true,
        };
        Saw {
            refresh,
            direct_write_waits,
            live,
        }
    }
}

async fn live(conn: &mut sqlx::PgConnection, source: &str, kind: &str) -> i64 {
    sqlx::query_scalar("select count(*) from sync.live_item where source_id = $1 and kind = $2")
        .bind(source)
        .bind(kind)
        .fetch_one(conn)
        .await
        .unwrap()
}

/// `n` items of `kind`, `<prefix>-1` on, live or deleted.
fn some(
    kind: &'static str,
    prefix: &str,
    n: usize,
    deleted: bool,
) -> Vec<(&'static str, String, bool)> {
    (1..=n)
        .map(|i| (kind, format!("{prefix}-{i}"), deleted))
        .collect()
}

struct Fixture {
    connector: Connector,
    pool: PgPool,
    library: Library,
}

impl Fixture {
    /// The kinds of the hold that stands, and how many of each would go.
    async fn standing(&self) -> Vec<(String, u64)> {
        let health = config::health_of(&self.pool, "library").await.unwrap();
        let hold = health.and_then(|health| health.hold);
        hold.map_or_else(Vec::new, |hold| {
            hold.kinds()
                .map(|held| (held.kind, held.tombstones))
                .collect()
        })
    }

    /// Accept the hold that stands, as a reader who sees it does.
    async fn accept(&self) {
        let health = config::health_of(&self.pool, "library").await.unwrap();
        let shown = health.and_then(|health| health.hold).expect("a hold");
        config::accept_tombstones(&self.pool, "library", &shown)
            .await
            .unwrap()
            .expect("the hold that stands");
    }

    /// A library in a database of its own, whose first sync handed `items`.
    async fn holding(label: &str, items: Vec<(&'static str, String, bool)>) -> Self {
        let fixture = Self::empty(label).await;
        fixture.hands(items);
        fixture.run().await.expect("the first sync commits");
        fixture
    }

    /// A library in a database of its own that has not synced yet.
    async fn empty(label: &str) -> Self {
        let connector = knobas_db::test_util::scratch_database(label).await;
        let pool = connector.pool(2).await.unwrap();
        let library = Library {
            id: "library".to_owned(),
            next: Arc::default(),
        };
        let fixture = Self {
            connector,
            pool,
            library,
        };
        fixture.configure().await;
        fixture
    }

    async fn configure(&self) {
        config::insert(
            &self.pool,
            &InsertConfig {
                id: self.library.id.clone(),
                adapter_kind: "library".into(),
                display_name: "Library".into(),
                base_url: String::new(),
                auth_kind: AuthKind::Method(AuthMethod::Pat),
                config: serde_json::json!({}),
                sync_interval_secs: 300,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .unwrap();
    }

    fn hands(&self, items: Vec<(&'static str, String, bool)>) {
        self.hands_all(Handed {
            items,
            ..Handed::default()
        });
    }

    fn hands_all(&self, handed: Handed) {
        *self.library.next.lock().unwrap() = handed;
    }

    /// A run as the scheduler's: on a connection of its own, `pool` beside it.
    async fn run_beside(&self, pool: &PgPool) -> Result<SyncReport, SyncError> {
        let mut conn = self.connector.connect().await.unwrap();
        let ran = knobas_sync::run_from_stored_cursor(&mut conn, pool, &self.library).await;
        sqlx::Connection::close(conn).await.unwrap();
        ran
    }

    async fn run(&self) -> Result<SyncReport, SyncError> {
        self.run_beside(&self.pool).await
    }

    async fn walk(&self) -> Result<RefreshOutcome, SyncError> {
        let mut conn = self.connector.connect().await.unwrap();
        let walked =
            knobas_sync::refresh::refresh_item(&mut conn, &self.library, "library:shelf").await;
        // What the walk read is told at once, as a run's commit tells its own.
        sqlx::query("select pg_stat_force_next_flush()")
            .execute(&mut conn)
            .await
            .unwrap();
        walked
    }

    async fn live(&self, kind: &str) -> i64 {
        live(&mut self.pool.acquire().await.unwrap(), "library", kind).await
    }
}

/// The kind a held run or walk names, its tombstones, and what was live.
fn held<T: std::fmt::Debug>(result: Result<T, SyncError>) -> (String, u64, u64) {
    match result {
        Err(SyncError::Held(hold)) => (hold.kind, hold.tombstones, hold.live),
        other => panic!("it was not held: {other:?}"),
    }
}

/// **Measured against what was live before the run, not after it** (#3112).
/// Eleven of twenty books go and many new ones come: counted after the run's
/// own writes, eleven would be well under half. Also where the new ones fill
/// a whole batch, written long before the hold is judged.
#[tokio::test]
async fn a_run_is_judged_by_what_was_live_before_its_own_writes() {
    for new in [30, knobas_sync::BATCH + 30] {
        let library = Fixture::holding("hold_floor_before", some("book", "old", 20, false)).await;
        let mut items = some("book", "new", new, false);
        items.extend(some("book", "old", 11, true));
        library.hands(items);
        assert_eq!(held(library.run().await), ("book".to_owned(), 11, 20));
        assert_eq!(library.live("book").await, 20, "rolled back");
    }
}

/// The same through a refresh's walk under a parent (ADR-0047).
#[tokio::test]
async fn a_walk_is_judged_by_what_was_live_before_its_own_writes() {
    let library = Fixture::holding("hold_floor_walk", some("book", "old", 20, false)).await;
    let mut items = some("book", "new", 30, false);
    items.extend(some("book", "old", 11, true));
    library.hands(items);
    assert_eq!(held(library.walk().await), ("book".to_owned(), 11, 20));
    assert_eq!(library.live("book").await, 20, "rolled back");
}

/// Both edges, for a run and for a walk: nine tombstones commit whatever they
/// leave, ten are held past half and commit at half, and past ten the same.
#[tokio::test]
async fn nine_commit_and_ten_are_judged_by_a_run_and_by_a_walk() {
    for walk in [false, true] {
        for (live, gone, holds) in [
            (10, 9, false),
            (10, 10, true),
            (19, 10, true),
            (20, 10, false),
            (21, 11, true),
            (22, 11, false),
        ] {
            let library = Fixture::holding("hold_floor_edge", some("book", "b", live, false)).await;
            library.hands(some("book", "b", gone, true));
            let what = format!("{gone} of {live}, walk: {walk}");
            let judged = if walk {
                library.walk().await.map(|_| ())
            } else {
                library.run().await.map(|_| ())
            };
            let (live, gone) = (u64::try_from(live).unwrap(), u64::try_from(gone).unwrap());
            if holds {
                assert_eq!(held(judged), ("book".to_owned(), gone, live), "{what}");
                assert_eq!(library.live("book").await, i64::try_from(live).unwrap());
            } else {
                judged.unwrap_or_else(|error| panic!("{what}: {error}"));
                assert_eq!(
                    library.live("book").await,
                    i64::try_from(live - gone).unwrap(),
                    "{what}"
                );
            }
        }
    }
}

/// The floor is a kind's, not the run's: eighteen tombstones of two kinds
/// that lose nine each commit, and a run is held for the kind that reached
/// ten, with that kind's live items, whatever the others lose.
#[tokio::test]
async fn each_kind_is_judged_by_its_own_tombstones_and_live_items() {
    let stock = || {
        let mut items = some("book", "b", 12, false);
        items.extend(some("film", "f", 11, false));
        items.extend(some("map", "m", 40, false));
        items
    };
    let gone = |books, films, maps| {
        let mut items = some("book", "b", books, true);
        items.extend(some("film", "f", films, true));
        items.extend(some("map", "m", maps, true));
        items
    };
    for walk in [false, true] {
        for (handed, expected) in [
            (gone(9, 9, 0), None),
            (gone(9, 9, 20), None),
            (gone(10, 9, 0), Some(("book", 10, 12))),
            (gone(10, 9, 20), Some(("book", 10, 12))),
            // Of two held, the one that loses most.
            (gone(10, 11, 20), Some(("film", 11, 11))),
        ] {
            let library = Fixture::holding("hold_floor_kinds", stock()).await;
            library.hands(handed);
            let judged = if walk {
                library.walk().await.map(|_| ())
            } else {
                library.run().await.map(|_| ())
            };
            match expected {
                Some((kind, tombstones, live)) => {
                    assert_eq!(held(judged), (kind.to_owned(), tombstones, live));
                }
                None => judged.expect("no kind reached ten past half"),
            }
        }
    }
}

/// The sweep's tombstones and the adapter's own add up to the floor: four
/// handed and five swept commit, five and five of nineteen are held.
#[tokio::test]
async fn the_sweep_and_the_handed_tombstones_are_counted_together() {
    for (live, handed, swept, holds) in [
        (10, 4, 5, false),
        (19, 5, 5, true),
        (20, 5, 5, false),
        (20, 5, 6, true),
        (20, 0, 11, true),
    ] {
        let library = Fixture::holding("hold_floor_sweep", some("book", "b", live, false)).await;
        // The first are handed as deleted, the next are not handed at all and
        // the rest are handed as they were, in a walk of the whole kind.
        let items = some("book", "b", live, false)
            .into_iter()
            .enumerate()
            .filter(|(n, _)| *n < handed || *n >= handed + swept)
            .map(|(n, (kind, key, _))| (kind, key, n < handed))
            .collect();
        library.hands_all(Handed {
            items,
            whole: vec!["book"],
            ..Handed::default()
        });
        let ran = library.run().await;
        let gone = u64::try_from(handed + swept).unwrap();
        if holds {
            let live = u64::try_from(live).unwrap();
            assert_eq!(held(ran), ("book".to_owned(), gone, live));
        } else {
            let report = ran.expect("under ten, or no more than half");
            assert_eq!(report.deleted + report.swept, gone);
        }
    }
}

/// **Below the floor nothing is asked, and past it nothing goes unjudged**
/// (#3112). What went, as what it was live and how many were live, is all the run
/// asks the pool before it commits. With the pool closed, nine tombstones commit, ten fail the run
/// and write nothing, and a run the reader accepted commits with ten.
#[tokio::test]
async fn a_count_that_cannot_be_read_fails_the_run_and_nine_tombstones_never_ask() {
    let library = Fixture::holding("hold_floor_closed", some("book", "b", 30, false)).await;
    let closed = library.connector.pool(1).await.unwrap();
    closed.close().await;

    library.hands(some("book", "b", 9, true));
    let report = library.run_beside(&closed).await.expect("nine commit");
    assert_eq!(report.deleted, 9);
    assert_eq!(library.live("book").await, 21);

    let ten: Vec<_> = some("book", "b", 19, true).split_off(9);
    library.hands(ten.clone());
    match library.run_beside(&closed).await {
        Err(SyncError::Db(sqlx::Error::PoolClosed)) => {}
        other => panic!("ten went through unjudged: {other:?}"),
    }
    assert_eq!(library.live("book").await, 21, "nothing is tombstoned");

    // Eleven of 21 is held, and goes through once accepted. That run is
    // judged too (#3137), so it needs the count as any other does.
    let eleven: Vec<_> = some("book", "b", 20, true).split_off(9);
    library.hands(eleven);
    assert_eq!(held(library.run().await), ("book".to_owned(), 11, 21));
    library.accept().await;
    match library.run_beside(&closed).await {
        Err(SyncError::Db(sqlx::Error::PoolClosed)) => {}
        other => panic!("an accepted run went through unjudged: {other:?}"),
    }
    let report = library.run().await.expect("accepted");
    assert_eq!(report.deleted, 11);
}

/// **A first sync over no live item asks nothing either** (#3232), though it has
/// no position: not into an empty mirror, and not where all that a removed source
/// left is gone already. With the pool closed, a tombstone in it would fail a run
/// that is held for a single item.
#[tokio::test]
async fn a_first_sync_over_nothing_live_never_asks() {
    let mut three_and_one_gone = some("book", "b", 3, false);
    three_and_one_gone.extend(some("book", "old", 1, true));

    let library = Fixture::empty("hold_floor_first").await;
    let closed = library.connector.pool(1).await.unwrap();
    closed.close().await;
    library.hands(three_and_one_gone.clone());
    library.run_beside(&closed).await.expect("a first sync");
    assert_eq!(library.live("book").await, 3);

    library.hands(some("book", "b", 3, true));
    library.run().await.expect("three commit");
    assert_eq!(library.live("book").await, 0);
    assert!(
        config::delete(&library.pool, "library", false)
            .await
            .unwrap()
    );
    library.configure().await;
    // One the mirror never held beside them: only a new tombstone is asked about.
    let mut gone = some("book", "b", 3, true);
    gone.extend(some("book", "never", 1, true));
    library.hands(gone);
    library
        .run_beside(&closed)
        .await
        .expect("nothing live is left to ask about");
}

/// **Nobody else moves the source's items while a run holds its lock**, so
/// what is committed at the run's end is what was live before it (#3112).
/// With a batch written and the run about to be judged, a refresh is turned
/// away, a direct write waits, and the committed mirror is as it was.
#[tokio::test]
async fn while_a_run_goes_the_committed_mirror_is_the_one_it_found() {
    let library = Fixture::holding("hold_floor_lock", some("book", "old", 20, false)).await;
    let saw = Arc::new(Mutex::new(None));
    let mut items = some("book", "new", knobas_sync::BATCH, false);
    items.extend(some("book", "old", 9, true));
    library.hands_all(Handed {
        items,
        peek: Some(Peek {
            connector: library.connector.clone(),
            saw: Arc::clone(&saw),
        }),
        ..Handed::default()
    });
    library.run().await.expect("nine commit");
    assert_eq!(
        saw.lock().unwrap().take(),
        Some(Saw {
            refresh: RefreshOutcome::RunInFlight,
            direct_write_waits: true,
            live: 20,
        })
    );
}

/// **What cannot be held does not read the source's items** (#3112). Held to
/// the rows read of `sync.item` and `knobas.entity`, not to a clock: a run or
/// a walk that hands fewer than ten tombstones reads a few rows for each item
/// it hands, of 20,000. (Of 3,000 Postgres finds nine entities by reading the
/// table through once, which is cheaper there than nine looks and says nothing
/// of a large mirror.) At ten the count is made, which shows that the rows
/// read would tell.
#[tokio::test]
async fn under_the_floor_no_item_is_read_that_was_not_handed() {
    const HELD: usize = 20_000;
    let half = i64::try_from(HELD / 2).unwrap();
    let library = Fixture::holding("hold_floor_reads", some("book", "first", 1, false)).await;
    for grown in [
        "insert into knobas.entity (id, kind, title)
         select 'library:b-' || n, 'book', 'b-' || n || ' title' from generate_series(1, $1) n",
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         select 'library:b-' || n, 'library', 'book', 'b-' || n || ' title', '', '{}'
           from generate_series(1, $1) n",
    ] {
        sqlx::query(grown)
            .bind(i32::try_from(HELD).unwrap())
            .execute(&library.pool)
            .await
            .unwrap();
    }
    for table in ["sync.item", "knobas.entity"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "alter table {table} set (autovacuum_enabled = false)"
        )))
        .execute(&library.pool)
        .await
        .unwrap();
    }
    let read = async || -> i64 {
        sqlx::query_scalar(
            "select sum(seq_tup_read + coalesce(idx_tup_fetch, 0))::bigint
               from pg_stat_user_tables
              where (schemaname, relname) in (('sync', 'item'), ('knobas', 'entity'))",
        )
        .fetch_one(&library.pool)
        .await
        .unwrap()
    };
    // Books nothing has touched yet, deleted.
    let gone = |from: usize, n: usize| some("book", "b", from + n, true).split_off(from);
    for (what, walk, items) in [
        ("a run that hands nothing", false, Vec::new()),
        (
            "a run that hands one item",
            false,
            some("book", "b", 1, false),
        ),
        ("a run with nine tombstones", false, gone(0, 9)),
        ("a walk with one tombstone", true, gone(9, 1)),
        ("a walk with nine tombstones", true, gone(10, 9)),
    ] {
        let before = read().await;
        library.hands(items);
        if walk {
            library.walk().await.map(|_| ()).expect(what);
        } else {
            library.run().await.map(|_| ()).expect(what);
        }
        let rows = read().await - before;
        assert!(rows < half, "{what} read {rows} rows of {HELD} items");
    }
    for (walk, items) in [(true, gone(19, 10)), (false, gone(29, 10))] {
        let before = read().await;
        library.hands(items);
        if walk {
            library
                .walk()
                .await
                .map(|_| ())
                .expect("ten of many commit");
        } else {
            library.run().await.map(|_| ()).expect("ten of many commit");
        }
        // A run counts on the pool, whose connection tells within a second or
        // so of going idle.
        tokio::time::timeout(Duration::from_secs(20), async {
            while read().await - before < half {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("ten tombstones have the live items counted");
    }
}

/// Keeps the statements sqlx sends on this thread.
#[derive(Clone, Default)]
struct Sent(Arc<Mutex<Vec<String>>>);

impl Sent {
    /// Which of the hold's questions they asked, since this was last asked: what
    /// was tombstoned, as what it was live, and how many were live.
    fn questions(&self) -> [usize; 3] {
        let sent = std::mem::take(&mut *self.0.lock().unwrap());
        [
            "e.deleted_at = now() and not e.expired",
            "select i.entity_id, i.kind",
            "select i.kind, count(*)",
        ]
        .map(|question| {
            let asks = |sql: &&String| sql.contains("sync.item i") && sql.contains(question);
            sent.iter().filter(asks).count()
        })
    }
}

#[derive(Default)]
struct Statement(String);

impl tracing::field::Visit for Statement {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        // The whole text where it is long, else the summary is all of it.
        if matches!(field.name(), "summary" | "db.statement") {
            self.0.push_str(value);
        }
    }
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

impl tracing::Subscriber for Sent {
    fn enabled(&self, of: &tracing::Metadata<'_>) -> bool {
        of.target() == "sqlx::query"
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut statement = Statement::default();
        event.record(&mut statement);
        self.0.lock().unwrap().push(statement.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// Keep sqlx's line from being switched off for [`Sent`] by another test
/// (#2697). While at most one subscriber is registered, `tracing` asks only the
/// thread that reaches a line first whether anyone listens, and keeps the
/// answer for the whole process. With two more registered for good, it asks
/// every subscriber.
fn ask_every_subscriber() {
    use tracing::{Dispatch, subscriber::NoSubscriber};
    static KEPT: std::sync::OnceLock<[Dispatch; 2]> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| [(); 2].map(|()| Dispatch::new(NoSubscriber::default())));
}

/// **Below the floor the hold asks nothing at all** (#3112): not what was
/// tombstoned, not as what it was live (#3195), and not how many were live. Told
/// by the statements sent, whatever plan Postgres has for them. At ten it asks
/// each once, and so does an accepted run, which may remove no more than the
/// reader was shown (#3137).
#[tokio::test]
async fn the_hold_asks_its_three_questions_from_ten_tombstones_on() {
    ask_every_subscriber();
    let sent = Sent::default();
    let _here = tracing::subscriber::set_default(sent.clone());
    let library = Fixture::holding("hold_floor_sent", some("book", "b", 100, false)).await;
    assert!(
        !sent.0.lock().unwrap().is_empty(),
        "the statements are heard"
    );
    sent.questions();
    for (what, walk, items, asked) in [
        ("a run that hands nothing", false, Vec::new(), 0),
        ("a run with one item", false, some("book", "b", 1, false), 0),
        ("a run with nine", false, some("book", "b", 9, true), 0),
        (
            "a run with ten",
            false,
            some("book", "b", 19, true).split_off(9),
            1,
        ),
        (
            "a walk with nine",
            true,
            some("book", "b", 28, true).split_off(19),
            0,
        ),
        (
            "a walk with ten",
            true,
            some("book", "b", 38, true).split_off(28),
            1,
        ),
    ] {
        library.hands(items);
        if walk {
            library.walk().await.map(|_| ()).expect(what);
        } else {
            library.run().await.map(|_| ()).expect(what);
        }
        assert_eq!(sent.questions(), [asked; 3], "{what}");
    }

    // 62 are left: 32 more is past half, held, accepted, and judged again.
    library.hands(some("book", "b", 70, true).split_off(38));
    assert_eq!(held(library.run().await), ("book".to_owned(), 32, 62));
    library.accept().await;
    sent.questions();
    library.run().await.expect("accepted");
    assert_eq!(sent.questions(), [1; 3], "an accepted run");
}

/// Of two kinds that would lose as many, the hold names the first by name: a
/// run that finds the same again says the same (#3137).
#[tokio::test]
async fn of_two_kinds_with_as_many_the_hold_names_the_first_by_name() {
    let library = Fixture::holding("hold_floor_tie", shelves()).await;
    for first in ["film", "book"] {
        let second = if first == "film" { "book" } else { "film" };
        library.hands(gone(&[(first, 12), (second, 12)]));
        assert_eq!(held(library.run().await), ("book".to_owned(), 12, 20));
        assert_eq!(
            library.standing().await,
            named(&[("book", 12), ("film", 12)])
        );
    }
}

/// Twenty books, twenty films and twenty maps.
fn shelves() -> Vec<(&'static str, String, bool)> {
    let mut items = some("book", "book", 20, false);
    items.extend(some("film", "film", 20, false));
    items.extend(some("map", "map", 20, false));
    items
}

/// So many of each kind, handed as deleted.
fn gone(kinds: &[(&'static str, usize)]) -> Vec<(&'static str, String, bool)> {
    kinds
        .iter()
        .flat_map(|&(kind, n)| some(kind, kind, n, true))
        .collect()
}

fn named(kinds: &[(&str, u64)]) -> Vec<(String, u64)> {
    kinds
        .iter()
        .map(|&(kind, n)| (kind.to_owned(), n))
        .collect()
}

/// **An accept lets no kind through that the reader was not shown** (#3137).
/// The hold is one stored before it listed every kind, so it names books, and
/// films were past the threshold too. The accept's run is held again, and the
/// hold names both.
#[tokio::test]
async fn an_accept_of_one_kind_does_not_let_another_through() {
    let library = Fixture::holding("hold_second_kind", shelves()).await;
    sqlx::query("update knobas.source_config set tombstone_hold = $1 where id = 'library'")
        .bind(serde_json::json!({
            "kind": "book", "plural": "books", "tombstones": 15, "live": 20, "accepted": true,
        }))
        .execute(&library.pool)
        .await
        .unwrap();
    library.hands(gone(&[("book", 15), ("film", 12)]));
    assert_eq!(held(library.run().await), ("book".to_owned(), 15, 20));
    assert_eq!(library.live("book").await, 20, "nothing is tombstoned");
    assert_eq!(library.live("film").await, 20, "nothing is tombstoned");
    assert_eq!(
        library.standing().await,
        named(&[("book", 15), ("film", 12)])
    );
}

/// The same for a second kind that was shown, with fewer than go by now.
#[tokio::test]
async fn an_accept_does_not_cover_a_second_kind_that_grew() {
    let library = Fixture::holding("hold_second_grew", shelves()).await;
    library.hands(gone(&[("book", 15), ("film", 12)]));
    held(library.run().await);
    library.accept().await;
    library.hands(gone(&[("book", 15), ("film", 14)]));
    held(library.run().await);
    assert_eq!(library.live("film").await, 20, "nothing is tombstoned");
    assert_eq!(
        library.standing().await,
        named(&[("book", 15), ("film", 14)])
    );
}

/// **One accept carries every kind out that it named**, in one run. Maps stay
/// below the floor: nothing asks about them, and they go with any run that
/// commits, an accepted one too.
#[tokio::test]
async fn one_accept_of_two_kinds_carries_both_out() {
    let library = Fixture::holding("hold_both_kinds", shelves()).await;
    library.hands(gone(&[("map", 9), ("film", 12), ("book", 15)]));
    held(library.run().await);
    assert_eq!(
        library.standing().await,
        named(&[("book", 15), ("film", 12)])
    );
    library.accept().await;
    let report = library.run().await.expect("both were shown");
    assert_eq!(report.deleted, 36);
    for (kind, left) in [("book", 5), ("film", 8), ("map", 11)] {
        assert_eq!(library.live(kind).await, left, "{kind}");
    }
    assert!(library.standing().await.is_empty());
}
