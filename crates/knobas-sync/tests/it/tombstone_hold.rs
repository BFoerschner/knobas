//! The tombstone hold (#2702): a run that would tombstone more than half of
//! a kind's live items, at least ten of them, is rolled back and held until
//! the reader accepts it once.
//!
//! The case it is for: a credential that stopped working, answered by the
//! product as an anonymous guest with a `200` and a smaller listing. A whole
//! walk on that answer sweeps everything the guest cannot see, and an
//! adapter that diffs a listing tombstones the rest (the XWiki adapter
//! v0.2.0: all 17 pages of the test wiki). The engine's other guards (an
//! empty kind, a backfill, a budgeted kind) do not see it, because a guest
//! usually sees something.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use knobas_secrets::{MemoryStore, Secret, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::{
    AuthMethod, Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor,
    SourceError, SyncItem, UnderAnswer, WriteOp,
};
use knobas_sync::SyncError;
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::health::AuthState;
use knobas_sync::run_log::{self, SyncOutcome, SyncTrigger};
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, RunMode, SchedulerDeps, SyncEvents};
use sqlx::PgPool;

/// What the next run of a [`Wiki`] hands over.
#[derive(Clone, Default)]
struct Next {
    /// The pages it hands live.
    live: Vec<String>,
    /// The pages it hands as deleted (`deleted: true`).
    gone: Vec<String>,
    /// Whether it says it walked `page` whole.
    whole: bool,
    /// Whether it says it walked `ticket` whole (#3194).
    whole_tickets: bool,
    /// Keeps a hold on the source through this pool while the run is in
    /// flight, after the run looked whether one stands.
    hold_mid_run: Option<PgPool>,
    /// Fails the run, after what it hands.
    fails: bool,
    /// The pages a refresh under a parent (ADR-0047) hands as deleted.
    walk_gone: Vec<String>,
    /// Which of all these it hands under the kind `ticket`, whatever their key
    /// says (#3195).
    as_ticket: Vec<String>,
    /// The line it leaves out, after its walk.
    left_out: Option<String>,
    /// The pages it hands with an author no index takes (#3231).
    too_large: Vec<String>,
    /// What it does with a position it is handed, where it can't go on from
    /// one. A walk from the top doesn't meet it.
    refuses: Option<Refusal>,
}

/// A position the wiki can't go on from (#3145).
#[derive(Clone)]
struct Refusal {
    /// What it hands before it finds out.
    handed: Vec<String>,
    /// What it says of it (`Sink::position_refused`), line by line.
    says: Vec<String>,
    ends: Ends,
    /// It refuses the walk from the top too, in the same words.
    anew: bool,
    /// Drops the source's hold through this pool while the refused walk is in
    /// flight.
    drops_the_hold: Option<PgPool>,
}

/// How a run that met a [`Refusal`] ends.
#[derive(Clone, Copy)]
enum Ends {
    /// It fails, as the adapter's contract asks.
    Fails,
    /// It goes on after all, with nothing new.
    GoesOn,
    /// It hands an item the sink refuses.
    AtTheSink,
}

impl Refusal {
    fn said() -> Self {
        Self {
            handed: Vec::new(),
            // The last line said is the one that counts.
            says: vec![
                "reading journal 4711".to_owned(),
                "the server no longer has journal 4711.".to_owned(),
            ],
            ends: Ends::Fails,
            anew: false,
            drops_the_hold: None,
        }
    }
}

/// A wiki of two exhaustive kinds, `page` and `ticket`, handing what [`Next`]
/// says.
#[derive(Clone)]
struct Wiki {
    id: String,
    next: Arc<Mutex<Next>>,
    /// How many runs asked it.
    asked: Arc<AtomicUsize>,
    /// The positions it was handed to walk from the top without
    /// (`sync_anew`), in order.
    anew: Arc<Mutex<Vec<Cursor>>>,
}

/// Keep a hold on `id`, as a run or a walk that was held back does.
async fn keep(pool: &PgPool, id: &str, kind: &str, tombstones: u64, accepted: bool) {
    let hold = serde_json::json!({
        "kind": kind, "plural": format!("{kind}s"), "tombstones": tombstones, "live": 20,
        "accepted": accepted,
    });
    sqlx::query("update knobas.source_config set tombstone_hold = $2 where id = $1")
        .bind(id)
        .bind(hold)
        .execute(pool)
        .await
        .unwrap();
}

/// The item `key` names: `T-1` is a ticket, and every other a page.
fn item(id: &str, key: &str, deleted: bool) -> SyncItem {
    let kind = if key.starts_with("T-") {
        "ticket"
    } else {
        "page"
    };
    SyncItem {
        entity: knobas_core::entity::EntityRef::new(id, key),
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

impl Next {
    /// [`item`] as this run hands it: under `ticket` where it is to be.
    fn item(&self, id: &str, key: &str, deleted: bool) -> SyncItem {
        let mut item = item(id, key, deleted);
        if self.as_ticket.iter().any(|other| other == key) {
            item.kind = "ticket".to_owned();
        }
        if self.too_large.iter().any(|other| other == key) {
            let parts = (0..200).map(|_| uuid::Uuid::new_v4().simple().to_string());
            item.author = Some(parts.collect());
        }
        item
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
        SourceDescriptor {
            id: self.id.clone(),
            adapter_kind: "wiki".into(),
            name: "Wiki".into(),
            // It reads a page with what is under it (`refresh_under`).
            capabilities: vec![Capability::Refresh],
            adapter_version: "0.1.0".into(),
            auth_methods: vec![AuthMethod::Pat],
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
            credential_spelling: None,
            undeclared_reasons: Default::default(),
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            write_ops: Vec::new(),
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            entity_kinds: [("page", "PG"), ("ticket", "TI")]
                .map(|(kind, monogram)| KindInfo {
                    id: kind.into(),
                    label: kind.into(),
                    plural: format!("{kind}s"),
                    monogram: monogram.into(),
                    full_sync_exhaustive: true,
                    refreshes: true,
                    title_stays_in_mirror: false,
                    searchable: true,
                })
                .into(),
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            payload_paths: Vec::new(),
        }
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        let next = self.next.lock().unwrap().clone();
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some(pool) = &next.hold_mid_run {
            keep(pool, &self.id, "page", 12, false).await;
        }
        if let (Some(position), Some(refusal)) = (&cursor, &next.refuses) {
            for key in &refusal.handed {
                sink.item(item(&self.id, key, false)).await?;
            }
            for why in &refusal.says {
                sink.position_refused(why).await;
            }
            if let Some(pool) = &refusal.drops_the_hold {
                sqlx::query("update knobas.source_config set tombstone_hold = null where id = $1")
                    .bind(&self.id)
                    .execute(pool)
                    .await
                    .unwrap();
            }
            return match refusal.ends {
                Ends::Fails => Err(SourceError::protocol("journal 4711: 404")),
                Ends::GoesOn => Ok(position.clone()),
                Ends::AtTheSink => {
                    let mut unknown = item(&self.id, "P-1", false);
                    unknown.kind = "undeclared".to_owned();
                    sink.item(unknown).await?;
                    Ok(position.clone())
                }
            };
        }
        for key in &next.live {
            sink.item(next.item(&self.id, key, false)).await?;
        }
        for key in &next.gone {
            sink.item(next.item(&self.id, key, true)).await?;
        }
        if next.whole {
            sink.walked_whole("page").await;
        }
        if next.whole_tickets {
            sink.walked_whole("ticket").await;
        }
        if let Some(why) = &next.left_out {
            sink.left_out(why).await;
        }
        if next.fails {
            return Err(SourceError::Unreachable("no route".to_owned()));
        }
        let run: u64 = cursor
            .as_deref()
            .and_then(|c| c.strip_prefix("run-"))
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        Ok(format!("run-{}", run + 1))
    }

    async fn sync_anew(
        &self,
        discarded: Cursor,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.anew.lock().unwrap().push(discarded.clone());
        let refusal = self.next.lock().unwrap().refuses.clone();
        if refusal.is_some_and(|refusal| refusal.anew) {
            return self.sync(Some(discarded), sink).await;
        }
        self.sync(None, sink).await?;
        Ok(format!("anew from {discarded}"))
    }

    async fn refresh_under(
        &self,
        _entity: &str,
        _cursor: Option<&str>,
    ) -> Result<UnderAnswer, SourceError> {
        let next = self.next.lock().unwrap().clone();
        if next.refuses.is_some() {
            return Err(SourceError::protocol("journal 4711: 404"));
        }
        Ok(UnderAnswer::Walked {
            items: next
                .walk_gone
                .iter()
                .map(|key| next.item(&self.id, key, true))
                .collect(),
            cursor: Some("walked".to_owned()),
        })
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

fn keys(prefix: &str, n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("{prefix}-{i}")).collect()
}

struct Registry(Wiki);

impl AdapterRegistry for Registry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        vec![self.0.descriptor()]
    }
    fn build(&self, _instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(self.0.clone()))
    }
}

/// The events a scheduled run sends, of which the health ones are kept.
#[derive(Default)]
struct Told(Mutex<Vec<knobas_sync::config::CredentialHealth>>);
impl SyncEvents for Told {
    fn sync_state(&self, _status: knobas_sync::scheduler::SourceSyncStatus) {}
    fn source_health(&self, health: knobas_sync::config::CredentialHealth) {
        self.0.lock().unwrap().push(health);
    }
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

struct Connections(knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

/// Add the wiki source `id`.
async fn configure(pool: &PgPool, id: &str) {
    config::insert(
        pool,
        &InsertConfig {
            id: id.to_owned(),
            adapter_kind: "wiki".into(),
            display_name: "Team wiki".into(),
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

/// A configured wiki source with its credential stored, and the scheduler's
/// dependencies to run it as a scheduled run is run.
struct Fixture {
    pool: PgPool,
    deps: SchedulerDeps,
    id: String,
    next: Arc<Mutex<Next>>,
    asked: Arc<AtomicUsize>,
    anew: Arc<Mutex<Vec<Cursor>>>,
    told: Arc<Told>,
}

impl Fixture {
    async fn new() -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("hold-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        configure(&pool, &id).await;
        let store = Arc::new(MemoryStore::new());
        store
            .put(
                &knobas_secrets::KeychainAccount::source(&id),
                &Secret::just(AuthMethod::Pat, "tok"),
            )
            .unwrap();
        let next = Arc::new(Mutex::new(Next::default()));
        let asked = Arc::new(AtomicUsize::new(0));
        let anew = Arc::new(Mutex::new(Vec::new()));
        let wiki = Wiki {
            id: id.clone(),
            next: Arc::clone(&next),
            asked: Arc::clone(&asked),
            anew: Arc::clone(&anew),
        };
        let told = Arc::new(Told::default());
        let deps = SchedulerDeps {
            pool: pool.clone(),
            connections: Arc::new(Connections(knobas_db::test_util::test_connector().await)),
            registry: Arc::new(Registry(wiki)),
            secrets: store,
            events: Arc::clone(&told) as Arc<dyn SyncEvents>,
            timing: knobas_sync::scheduler::SchedulerTiming::default(),
            quit: knobas_sync::scheduler::Quit::default(),
        };
        Self {
            pool,
            deps,
            id,
            next,
            asked,
            anew,
            told,
        }
    }

    fn wiki(&self) -> Wiki {
        Wiki {
            id: self.id.clone(),
            next: Arc::clone(&self.next),
            asked: Arc::clone(&self.asked),
            anew: Arc::clone(&self.anew),
        }
    }

    fn hands(&self, next: Next) {
        *self.next.lock().unwrap() = next;
    }

    /// One run of the engine from the stored cursor, as the scheduler's.
    async fn engine_run(&self) -> Result<knobas_sync::SyncReport, SyncError> {
        let mut conn = knobas_db::test_util::test_connector()
            .await
            .connect()
            .await
            .unwrap();
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, &self.wiki()).await
    }

    /// A refresh of page `key`, which the wiki answers with a walk under it.
    async fn refresh(&self, key: &str) -> Result<knobas_sync::refresh::RefreshOutcome, SyncError> {
        let mut conn = knobas_db::test_util::test_connector()
            .await
            .connect()
            .await
            .unwrap();
        let entity = knobas_core::entity::EntityRef::new(&self.id, key).to_string();
        knobas_sync::refresh::refresh_item(&mut conn, &self.wiki(), &entity).await
    }

    /// One scheduled run: logged, judged and settled as the scheduler does.
    async fn scheduled_run(&self) -> SyncOutcome {
        self.scheduled_run_in(RunMode::Incremental).await
    }

    /// [`scheduled_run`](Self::scheduled_run), in a chosen mode.
    async fn scheduled_run_in(&self, mode: RunMode) -> SyncOutcome {
        let run_id = run_log::start(&self.pool, &self.id, SyncTrigger::Manual)
            .await
            .unwrap();
        let result = knobas_sync::scheduler::execute_run(
            &self.deps,
            &self.id,
            run_id,
            mode,
            None,
            std::time::Instant::now(),
        )
        .await;
        knobas_sync::scheduler::settle(&self.deps, &self.id, run_id, &result).await;
        result.outcome
    }

    async fn live(&self) -> i64 {
        sqlx::query_scalar("select count(*) from sync.live_item where source_id = $1")
            .bind(&self.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn cursor(&self) -> Option<String> {
        sqlx::query_scalar("select cursor from knobas.source_config where id = $1")
            .bind(&self.id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn health(&self) -> knobas_sync::config::CredentialHealth {
        config::health_all(&self.pool)
            .await
            .unwrap()
            .into_iter()
            .find(|h| h.source_id == self.id)
            .unwrap()
    }

    /// What a guest sees of the wiki: `n` pages, and it says that is all.
    fn shows_a_guest(&self, n: usize) {
        self.hands(Next {
            live: keys("P", n),
            whole: true,
            ..Next::default()
        });
    }

    /// What a guest sees, where the wiki can't go on from a position either
    /// (#3145).
    fn shows_a_guest_and_refuses(&self, n: usize, refusal: Refusal) {
        self.hands(Next {
            live: keys("P", n),
            refuses: Some(refusal),
            ..Next::default()
        });
    }

    /// The positions the wiki was asked to walk from the top without.
    fn walked_anew(&self) -> Vec<Cursor> {
        self.anew.lock().unwrap().clone()
    }

    /// What a walk from the top finds: `pages` pages and `tickets` tickets,
    /// where the wiki refuses the position.
    fn refuses_and_shows(&self, pages: usize, tickets: usize) {
        self.hands(Next {
            live: [keys("P", pages), keys("T", tickets)].concat(),
            refuses: Some(Refusal::said()),
            ..Next::default()
        });
    }

    /// The hold that stands, kind by kind: its name, what would go and what
    /// was live. Nobody has accepted it.
    async fn waits_for(&self) -> Vec<(String, u64, u64)> {
        let hold = self.health().await.hold.expect("a hold");
        assert!(!hold.accepted, "{hold:?}");
        hold.kinds()
            .map(|held| (held.kind, held.tombstones, held.live))
            .collect()
    }

    /// How many pages and how many tickets are live.
    async fn live_kinds(&self) -> (i64, i64) {
        sqlx::query_as(
            "select count(*) filter (where kind = 'page'), count(*) filter (where kind = 'ticket')
               from sync.live_item where source_id = $1",
        )
        .bind(&self.id)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Accept the hold that stands, as a reader who sees it does.
    async fn accept(&self) {
        let shown = self.health().await.hold.expect("a hold to show");
        config::accept_tombstones(&self.pool, &self.id, &shown)
            .await
            .unwrap()
            .expect("a hold to accept");
    }

    /// The hold that stands: how much it would have removed, and whether the
    /// reader accepted it.
    async fn standing(&self) -> Option<(u64, bool)> {
        let hold = self.health().await.hold;
        hold.map(|hold| (hold.tombstones, hold.accepted))
    }

    /// The wiki's first sync: `n` pages, live.
    async fn seeded(n: usize) -> Self {
        let fixture = Self::new().await;
        fixture.hands(Next {
            live: keys("P", n),
            ..Next::default()
        });
        fixture.engine_run().await.expect("the first sync commits");
        fixture
    }

    /// [`seeded`](Self::seeded), then the source removed with its items kept and
    /// added again under the same id (#3232).
    async fn added_again_over(n: usize) -> Self {
        let fixture = Self::seeded(n).await.added_again().await;
        assert_eq!(fixture.live().await, i64::try_from(n).unwrap());
        fixture
    }

    /// The source removed with its items kept, and added again.
    async fn added_again(self) -> Self {
        assert!(config::delete(&self.pool, &self.id, false).await.unwrap());
        configure(&self.pool, &self.id).await;
        assert_eq!(self.cursor().await, None);
        self
    }

    /// The wiki's next run finds `n` pages.
    fn lists(&self, n: usize) {
        self.hands(Next {
            live: keys("P", n),
            ..Next::default()
        });
    }
}

fn held(result: Result<knobas_sync::SyncReport, SyncError>) -> knobas_sync::health::TombstoneHold {
    match result {
        Err(SyncError::Held(hold)) => *hold,
        other => panic!("the run was not held: {other:?}"),
    }
}

/// A whole walk on a guest's answer: it sees 5 of 20 pages and says it
/// walked `page` whole, so the sweep would tombstone the other 15. The run
/// is rolled back: nothing is tombstoned and the cursor does not move.
#[tokio::test]
async fn a_whole_walk_that_would_sweep_most_of_a_kind_is_rolled_back() {
    let wiki = Fixture::seeded(20).await;
    let before = wiki.cursor().await;
    wiki.hands(Next {
        live: keys("P", 5),
        whole: true,
        ..Next::default()
    });
    let hold = held(wiki.engine_run().await);
    assert_eq!(
        (hold.kind.as_str(), hold.tombstones, hold.live),
        ("page", 15, 20)
    );
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.cursor().await, before, "the cursor did not move");
}

/// The threshold, pinned at both edges: more than half of the kind's live
/// items **and** at least ten. Half exactly commits, and so does a small
/// kind removed whole.
#[tokio::test]
async fn the_threshold_is_more_than_half_and_at_least_ten() {
    // 10 of 20 is half: it commits.
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        gone: keys("P", 10),
        ..Next::default()
    });
    let report = wiki.engine_run().await.expect("half commits");
    assert_eq!(report.deleted, 10);
    // 11 of 20 is more than half: held.
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        gone: keys("P", 11),
        ..Next::default()
    });
    assert_eq!(held(wiki.engine_run().await).tombstones, 11);
    // 9 of 9 is under ten: it commits.
    let wiki = Fixture::seeded(9).await;
    wiki.hands(Next {
        gone: keys("P", 9),
        ..Next::default()
    });
    assert_eq!(wiki.engine_run().await.expect("nine commit").deleted, 9);
    // 10 of 10 is held.
    let wiki = Fixture::seeded(10).await;
    wiki.hands(Next {
        gone: keys("P", 10),
        ..Next::default()
    });
    assert_eq!(held(wiki.engine_run().await).tombstones, 10);
}

/// A first sync into an empty mirror has nothing live to retire, and neither has
/// an empty kind: a tombstone handed for a page the mirror never held is no
/// retirement.
#[tokio::test]
async fn a_first_sync_and_an_empty_kind_are_never_held() {
    let wiki = Fixture::new().await;
    wiki.hands(Next {
        live: keys("P", 3),
        gone: keys("G", 15),
        ..Next::default()
    });
    let report = wiki.engine_run().await.expect("a first sync commits");
    assert_eq!(report.deleted, 15);
    assert_eq!(wiki.live().await, 3);
}

/// Accepting a hold lets the next run commit as it would have; the run
/// after that is guarded again.
#[tokio::test]
async fn accepting_once_lets_the_next_run_commit_and_the_one_after_is_guarded_again() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 5),
        whole: true,
        ..Next::default()
    });
    held(wiki.engine_run().await);
    wiki.accept().await;

    let report = wiki.engine_run().await.expect("the accepted run commits");
    assert_eq!(report.swept, 15);
    assert_eq!(wiki.live().await, 5);

    // 20 new pages, then a walk that sees 3 of the 25: held again.
    wiki.hands(Next {
        live: keys("N", 20),
        ..Next::default()
    });
    wiki.engine_run().await.expect("new pages commit");
    wiki.hands(Next {
        live: keys("N", 3),
        whole: true,
        ..Next::default()
    });
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (22, 25));
    assert!(!hold.accepted);
}

/// A tombstone handed again for a page already dead keeps its first stamp,
/// so it retires nothing: ten pages removed in a committed run and handed
/// as deleted again by the next do not hold it, though ten is past half of
/// the ten still live.
#[tokio::test]
async fn a_tombstone_handed_again_for_a_dead_page_is_not_counted() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        gone: keys("P", 10),
        ..Next::default()
    });
    assert_eq!(wiki.engine_run().await.expect("half commits").deleted, 10);
    let report = wiki
        .engine_run()
        .await
        .expect("the same ten tombstones again retire nothing");
    assert_eq!(report.deleted, 10);
    assert_eq!(wiki.live().await, 10);
}

/// **The source's row names a page the mirror could not take** (#3231), before
/// what the wiki itself left out. The next run that doesn't meet the page says
/// nothing of it, though it is still not stored: no list is kept.
#[tokio::test]
async fn the_row_names_a_page_that_was_not_stored_until_the_next_run() {
    let wiki = Fixture::seeded(3).await;
    wiki.hands(Next {
        live: keys("P", 4),
        too_large: vec!["P-4".to_owned()],
        left_out: Some("boards unavailable".to_owned()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    let health = wiki.health().await;
    assert_eq!(health.state, AuthState::Ok);
    assert_eq!(
        health.detail,
        Some(format!(
            "1 item too large to index was not stored: {}:P-4; boards unavailable",
            wiki.id
        ))
    );
    assert_eq!(wiki.live().await, 3);

    wiki.hands(Next::default());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.health().await.detail, None);
}

/// **A backfill reads nothing while a hold stands** (#3137), accepted or not:
/// it sweeps nothing, and the position it would store is one from which the
/// removal may not be found again. The hold it met is still there, and so is
/// the position, for the run that carries the removal out.
#[tokio::test]
async fn a_backfill_that_meets_a_hold_reads_nothing() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    let (before, asked) = (wiki.cursor().await, wiki.asked.load(Ordering::SeqCst));
    for accepted in [false, true] {
        if accepted {
            wiki.accept().await;
        }
        assert_eq!(
            wiki.scheduled_run_in(RunMode::Backfill).await,
            SyncOutcome::Unauthorized
        );
        assert_eq!(wiki.asked.load(Ordering::SeqCst), asked, "{accepted}");
        assert_eq!(wiki.standing().await, Some((15, false)), "{accepted}");
        assert_eq!(wiki.health().await.state, AuthState::Unauthorized);
        assert_eq!(wiki.cursor().await, before);
        assert_eq!(wiki.live().await, 20);
    }
    wiki.accept().await;
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 5, "the accepted removal is carried out");
    assert_eq!(wiki.standing().await, None);
}

/// **A hold kept while a backfill ran outlives it**: the backfill judged
/// nothing, so neither its commit nor the scheduler after it drops one.
#[tokio::test]
async fn a_hold_kept_while_a_backfill_ran_outlives_it() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 20),
        hold_mid_run: Some(wiki.pool.clone()),
        ..Next::default()
    });
    assert_eq!(
        wiki.scheduled_run_in(RunMode::Backfill).await,
        SyncOutcome::Ok
    );
    assert_eq!(wiki.standing().await, Some((12, false)));
}

/// **An accept ends with the run it was given to** (#3137), also where that
/// run failed: left standing, it would let a removal through hours later that
/// the reader was never shown. The source's health says that it waits again.
#[tokio::test]
async fn an_accept_whose_run_fails_is_withdrawn() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    wiki.accept().await;
    wiki.told.0.lock().unwrap().clear();
    wiki.hands(Next {
        fails: true,
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unreachable);
    assert_eq!(wiki.standing().await, Some((15, false)));
    let told = wiki.told.0.lock().unwrap().clone();
    let last = told.last().and_then(|health| health.hold.clone());
    assert!(last.is_some_and(|hold| !hold.accepted), "{told:?}");

    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.live().await, 20, "held again, and nothing removed");
}

/// **An accept covers what the reader was shown**: no more of that kind, and
/// nothing of another. What goes past it is held again, with its own numbers
/// and unaccepted.
#[tokio::test]
async fn an_accept_does_not_cover_a_larger_removal() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(5);
    held(wiki.engine_run().await);
    wiki.accept().await;
    wiki.shows_a_guest(4);
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.accepted), (16, false));
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.standing().await, Some((16, false)));
}

#[tokio::test]
async fn an_accept_does_not_cover_another_kind() {
    let wiki = Fixture::seeded(20).await;
    keep(&wiki.pool, &wiki.id, "space", 19, true).await;
    wiki.shows_a_guest(5);
    assert_eq!(held(wiki.engine_run().await).kind, "page");
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.standing().await, Some((15, false)));
}

/// Some came back since, so fewer go than the reader agreed to.
#[tokio::test]
async fn an_accept_covers_a_smaller_removal_of_its_kind() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(5);
    held(wiki.engine_run().await);
    wiki.accept().await;
    wiki.shows_a_guest(8);
    let report = wiki.engine_run().await.expect("covered, so it commits");
    assert_eq!(report.swept, 12);
    assert_eq!(wiki.live().await, 8);
    assert_eq!(wiki.standing().await, None);
}

/// The scheduler's run: the source's health line names the count and the
/// kind and says to check the credential, the hold rides on the health for
/// Settings to offer the accept, and an accepted run clears both.
#[tokio::test]
async fn a_held_run_shows_on_the_source_s_health_line_until_a_run_commits() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 4),
        whole: true,
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    let health = wiki.health().await;
    assert_eq!(health.state, AuthState::Unauthorized);
    let detail = health.detail.clone().unwrap_or_default();
    assert!(
        detail.contains("16 of 20 pages") && detail.contains("credential"),
        "{detail}"
    );
    let hold = health.hold.expect("the hold rides on the health");
    assert_eq!(
        (hold.kind.as_str(), hold.plural.as_str(), hold.tombstones),
        ("page", "pages", 16)
    );
    assert_eq!(wiki.live().await, 20);

    wiki.accept().await;
    assert!(wiki.health().await.hold.is_some_and(|h| h.accepted));
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    let health = wiki.health().await;
    assert_eq!(health.state, AuthState::Ok);
    assert!(health.hold.is_none(), "{health:?}");
    assert_eq!(wiki.live().await, 4);
}

/// A refresh under a parent (ADR-0047) writes what the walk hands, its
/// tombstones included, so it is held as a run is (the final review of
/// #2638, finding 1): a component's walk that hands 11 of 20 pages as
/// deleted is rolled back, the cursor stays where it stood, and the hold
/// rides on the source's health for the reader to accept.
#[tokio::test]
async fn a_refresh_under_a_parent_that_would_retire_most_of_a_kind_is_held() {
    let wiki = Fixture::seeded(20).await;
    let before = wiki.cursor().await;
    let verdict = wiki.health().await;
    wiki.hands(Next {
        walk_gone: keys("P", 20)[1..12].to_vec(),
        ..Next::default()
    });
    match wiki.refresh("P-1").await {
        Err(SyncError::Held(hold)) => {
            assert_eq!(
                (hold.kind.as_str(), hold.tombstones, hold.live),
                ("page", 11, 20)
            );
        }
        other => panic!("the refresh was not held: {other:?}"),
    }
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.cursor().await, before, "the cursor did not move");
    let hold = wiki
        .health()
        .await
        .hold
        .expect("the hold rides on the health");
    assert_eq!((hold.tombstones, hold.accepted), (11, false));
    // A refresh records no credential verdict, held or not: the hold is all
    // it keeps.
    let after = wiki.health().await;
    assert_eq!(
        (after.state, after.checked_at, after.detail),
        (verdict.state, verdict.checked_at, verdict.detail)
    );

    // An accept is for the one run it starts (#3137). The same walk is held
    // again beside it, or as many could go twice, and leaves the accept to that
    // run, which carries the removal out.
    wiki.accept().await;
    assert!(matches!(wiki.refresh("P-1").await, Err(SyncError::Held(_))));
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.standing().await, Some((11, true)));
    wiki.hands(Next {
        gone: keys("P", 20)[1..12].to_vec(),
        ..Next::default()
    });
    assert_eq!(wiki.engine_run().await.expect("accepted").deleted, 11);
    assert_eq!(wiki.live().await, 9);
    assert_eq!(wiki.standing().await, None);
}

/// **The hold a walk keeps is told**, or the page goes on showing the one
/// before it, and the reader accepts another removal than they read (#3137).
#[tokio::test]
async fn a_walk_that_is_held_tells_the_health() {
    let wiki = Fixture::seeded(20).await;
    keep(&wiki.pool, &wiki.id, "space", 15, false).await;
    wiki.hands(Next {
        walk_gone: keys("P", 20)[1..12].to_vec(),
        ..Next::default()
    });
    let entity = knobas_core::entity::EntityRef::new(&wiki.id, "P-1").to_string();
    let lock = knobas_sync::refresh::Lock::Wait;
    let walked = knobas_sync::refresh::of_entity(&wiki.deps, &entity, lock).await;
    assert!(
        matches!(
            walked,
            Err(knobas_sync::refresh::RefreshError::Sync(SyncError::Held(_)))
        ),
        "{walked:?}"
    );
    let told = wiki.told.0.lock().unwrap().clone();
    let hold = told.last().and_then(|health| health.hold.clone());
    let hold = hold.expect("the health is told with the hold");
    assert_eq!((hold.kind.as_str(), hold.tombstones), ("page", 11));

    // Beside an accepted hold it has nothing to tell: that one stands, and a
    // late word of it could follow its run's last one.
    wiki.accept().await;
    wiki.told.0.lock().unwrap().clear();
    let walked = knobas_sync::refresh::of_entity(&wiki.deps, &entity, lock).await;
    assert!(walked.is_err(), "{walked:?}");
    assert!(wiki.told.0.lock().unwrap().is_empty());
}

/// **What is compared is what is accepted** (#3137). A walk replaces the hold
/// while the press is on its way: the press waits for the row, and then judges
/// the hold that stands.
#[tokio::test]
async fn an_accept_judges_the_hold_that_stands_when_it_writes() {
    let wiki = Fixture::seeded(20).await;
    keep(&wiki.pool, &wiki.id, "page", 15, false).await;
    let shown = wiki.health().await.hold.expect("a hold to show");
    let mut walk = wiki.pool.begin().await.unwrap();
    let walks: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *walk)
        .await
        .unwrap();
    sqlx::query(
        "update knobas.source_config
            set tombstone_hold = tombstone_hold || '{\"tombstones\": 19}' where id = $1",
    )
    .bind(&wiki.id)
    .execute(&mut *walk)
    .await
    .unwrap();
    let press = tokio::spawn({
        let (pool, id) = (wiki.pool.clone(), wiki.id.clone());
        async move { config::accept_tombstones(&pool, &id, &shown).await }
    });
    // A hang guard, not a measurement.
    let mut waits = false;
    for _ in 0..3000 {
        waits = sqlx::query_scalar(
            "select exists (select 1 from pg_stat_activity where $1 = any(pg_blocking_pids(pid)))",
        )
        .bind(walks)
        .fetch_one(&wiki.pool)
        .await
        .unwrap();
        if waits || press.is_finished() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(waits, "the press did not wait for the row");
    walk.commit().await.unwrap();
    let accepted = press.await.unwrap().unwrap();
    assert!(accepted.is_none(), "accepted unseen: {accepted:?}");
    assert_eq!(wiki.standing().await, Some((19, false)));
}

/// A hold with fewer of the same kind than the reader was shown is accepted,
/// and as it is stored: the run may remove no more than that one says. How many
/// are live is not compared, since every write moves it.
#[tokio::test]
async fn an_accept_takes_a_smaller_hold_of_its_kind_as_stored() {
    let wiki = Fixture::seeded(20).await;
    keep(&wiki.pool, &wiki.id, "page", 12, false).await;
    let mut shown = wiki.health().await.hold.expect("a hold to show");
    (shown.tombstones, shown.live) = (15, 23);
    let health = config::accept_tombstones(&wiki.pool, &wiki.id, &shown)
        .await
        .unwrap();
    assert!(health.is_some_and(|health| health.hold.is_some_and(|hold| hold.accepted)));
    assert_eq!(wiki.standing().await, Some((12, true)));
    wiki.shows_a_guest(7);
    assert_eq!(held(wiki.engine_run().await).tombstones, 13);
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
}

/// **A held walk leaves an accepted hold as it is**, also one for another
/// removal: its run is on its way. One nobody accepted it replaces (#3137).
#[tokio::test]
async fn a_held_walk_leaves_an_accepted_hold_as_it_is() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        walk_gone: keys("P", 20)[1..12].to_vec(),
        ..Next::default()
    });
    for (accepted, after) in [(true, (15, true)), (false, (11, false))] {
        keep(&wiki.pool, &wiki.id, "space", 15, accepted).await;
        match wiki.refresh("P-1").await {
            Err(SyncError::Held(hold)) => assert_eq!(hold.tombstones, 11),
            other => panic!("the walk went through: {other:?}"),
        }
        assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
        assert_eq!(wiki.standing().await, Some(after));
    }
}

/// The accepted run's own commit drops the hold it spent (the final
/// whole-branch review of #2638, finding 12), so nothing offers *Accept
/// removal* again for a hold that no longer stands, whatever becomes of the
/// scheduler's part after it.
#[tokio::test]
async fn an_accepted_run_drops_its_hold_in_its_own_commit() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 5),
        whole: true,
        ..Next::default()
    });
    held(wiki.engine_run().await);
    wiki.accept().await;
    wiki.engine_run().await.expect("the accepted run commits");
    assert!(
        wiki.health().await.hold.is_none(),
        "{:?}",
        wiki.health().await
    );
}

/// A hold a refresh kept leaves the credential's state as it was, so the
/// accepted run that drops it changes no state; the source's health is told
/// all the same, without the hold.
#[tokio::test]
async fn the_accepted_run_tells_the_health_without_the_hold_it_spent() {
    let wiki = Fixture::seeded(20).await;
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    wiki.hands(Next {
        walk_gone: keys("P", 20)[1..12].to_vec(),
        ..Next::default()
    });
    assert!(matches!(wiki.refresh("P-1").await, Err(SyncError::Held(_))));
    wiki.accept().await;
    wiki.told.0.lock().unwrap().clear();
    wiki.hands(Next {
        live: keys("P", 20),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    let told = wiki.told.0.lock().unwrap().clone();
    let last = told.last().expect("the run told the source's health");
    assert!(last.hold.is_none(), "{told:?}");
    assert!(wiki.health().await.hold.is_none());
}

/// **No more goes on an accept than the reader was shown, also where a walk
/// comes first** (#3137). The accept for 31 pages is stored and its run waits
/// for the source's lock, which a walk under a parent has: the walk finds 31
/// gone, and the run after it the 29 others.
#[tokio::test]
async fn a_walk_and_the_accepts_run_do_not_both_use_the_accept() {
    let wiki = Fixture::seeded(60).await;
    keep(&wiki.pool, &wiki.id, "page", 31, true).await;
    wiki.hands(Next {
        walk_gone: keys("P", 60)[..31].to_vec(),
        ..Next::default()
    });
    let walked = wiki.refresh("P-1").await;
    assert!(
        matches!(walked, Err(SyncError::Held(_))),
        "the walk is held, whatever is accepted: {walked:?}"
    );
    wiki.hands(Next {
        gone: keys("P", 60)[31..].to_vec(),
        ..Next::default()
    });
    let ran = wiki.engine_run().await.map(|report| report.deleted);
    let went = 60 - wiki.live().await;
    assert!(
        went <= 31,
        "{went} pages went on an accept for 31: {walked:?}, {ran:?}"
    );
}

// -- #3145: the adapter can't go on from the position the hold kept -----------

/// What the source's row says of a run that read from the top, up to what it
/// did not find again.
const READ_FROM_THE_TOP: &str = "read from the top, the adapter could not go on from the stored \
     position: the server no longer has journal 4711";

/// Twenty pages, and a held run that would have removed fifteen of them.
async fn held_at_fifteen() -> Fixture {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.standing().await, Some((15, false)));
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
    wiki
}

/// **An accepted removal is carried out where the adapter refuses the
/// position**: the accept's one run reads from the top, sweeps, stores the
/// position it ends on, and the source's row says what it did.
#[tokio::test]
async fn an_accepted_removal_is_carried_out_past_a_refused_position() {
    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    wiki.shows_a_guest_and_refuses(5, Refusal::said());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 5, "the accepted removal is carried out");
    assert_eq!(wiki.standing().await, None);
    assert_eq!(wiki.walked_anew(), ["run-1"], "handed the refused position");
    assert_eq!(wiki.cursor().await.as_deref(), Some("anew from run-1"));
    let health = wiki.health().await;
    assert_eq!(health.state, AuthState::Ok);
    assert_eq!(health.detail.as_deref(), Some(READ_FROM_THE_TOP));
}

/// Nothing of the refused walk stays, also what it had written by then.
#[tokio::test]
async fn what_a_refused_walk_handed_is_dropped() {
    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    let refusal = Refusal {
        handed: keys("X", knobas_sync::BATCH + 1),
        ..Refusal::said()
    };
    wiki.shows_a_guest_and_refuses(5, refusal);
    let report = wiki.engine_run().await.expect("the accepted run commits");
    assert_eq!((report.upserted, report.swept), (5, 15));
    let stayed: i64 =
        sqlx::query_scalar("select count(*) from knobas.entity where id like $1 || ':X-%'")
            .bind(&wiki.id)
            .fetch_one(&wiki.pool)
            .await
            .unwrap();
    assert_eq!(stayed, 0, "live or tombstoned");
}

/// Twenty pages and thirty tickets, and a held run that would have removed
/// fifteen of the pages.
async fn held_beside_tickets() -> Fixture {
    let wiki = Fixture::new().await;
    wiki.hands(Next {
        live: [keys("P", 20), keys("T", 30)].concat(),
        ..Next::default()
    });
    wiki.engine_run().await.expect("the first sync commits");
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.waits_for().await, [("page".to_owned(), 15, 20)]);
    wiki
}

/// **Not one item goes from the top that no accept covers**, however small its
/// share: not with no accept, not of a kind the reader wasn't shown, and not one
/// more than they were. The run is held with its own numbers.
#[tokio::test]
async fn a_walk_from_the_top_is_held_for_a_single_item() {
    type Held = &'static [(&'static str, u64, u64)];
    let cases: [(bool, usize, usize, Held); 4] = [
        (false, 20, 18, &[("ticket", 12, 30)]),
        (false, 19, 30, &[("page", 1, 20)]),
        (true, 5, 29, &[("page", 15, 20), ("ticket", 1, 30)]),
        (true, 4, 30, &[("page", 16, 20)]),
    ];
    for (accepted, pages, tickets, held) in cases {
        let wiki = held_beside_tickets().await;
        if accepted {
            wiki.accept().await;
        }
        wiki.refuses_and_shows(pages, tickets);
        assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
        let held: Vec<_> = held
            .iter()
            .map(|(kind, goes, live)| ((*kind).to_owned(), *goes, *live))
            .collect();
        assert_eq!(wiki.waits_for().await, held);
        assert!(!wiki.health().await.hold.unwrap().never_handed, "{held:?}");
        assert_eq!(wiki.live_kinds().await, (20, 30), "{held:?}");
        assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
    }
}

/// The reader gets out: what the walk from the top was held for is what they
/// are shown, and the accept of that covers the next one.
#[tokio::test]
async fn a_second_accept_covers_what_the_walk_from_the_top_was_held_for() {
    let wiki = held_beside_tickets().await;
    wiki.accept().await;
    wiki.refuses_and_shows(5, 18);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(
        wiki.waits_for().await,
        [("page".to_owned(), 15, 20), ("ticket".to_owned(), 12, 30)]
    );
    assert_eq!(wiki.live_kinds().await, (20, 30));
    wiki.accept().await;
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live_kinds().await, (5, 18));
    assert_eq!(wiki.standing().await, None);
    assert_eq!(wiki.cursor().await.as_deref(), Some("anew from run-1"));
    assert_eq!(
        wiki.health().await.detail.as_deref(),
        Some(READ_FROM_THE_TOP)
    );
}

/// A run that goes on from its position is judged by the threshold, also under
/// a hold: nine of twenty pages go, as before.
#[tokio::test]
async fn a_run_from_the_position_under_a_hold_keeps_the_threshold() {
    let wiki = held_at_fifteen().await;
    wiki.hands(Next {
        gone: keys("P", 9),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 11);
    assert_eq!(wiki.standing().await, None);
}

/// The walk from the top is as careful where the hold it was started under is
/// gone by the time it is judged.
#[tokio::test]
async fn a_walk_from_the_top_is_held_for_one_item_with_the_hold_gone() {
    let wiki = held_at_fifteen().await;
    let refusal = Refusal {
        drops_the_hold: Some(wiki.pool.clone()),
        ..Refusal::said()
    };
    wiki.shows_a_guest_and_refuses(19, refusal);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.waits_for().await, [("page".to_owned(), 1, 20)]);
    assert_eq!(wiki.live().await, 20);
}

/// Nothing can leave a kind that has nothing live: a ticket handed as deleted
/// that the mirror never held doesn't hold the walk.
#[tokio::test]
async fn a_walk_from_the_top_is_not_held_for_a_kind_with_nothing_live() {
    let wiki = held_at_fifteen().await;
    wiki.hands(Next {
        live: keys("P", 20),
        gone: keys("T", 1),
        refuses: Some(Refusal::said()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live_kinds().await, (20, 0));
    assert_eq!(wiki.standing().await, None);
}

/// Three of the held pages go with a refresh before the accept. The walk then
/// removes the other twelve, and the row says twelve of fifteen, and not that
/// three stay.
#[tokio::test]
async fn the_row_is_true_where_a_refresh_took_some_of_the_held() {
    let wiki = held_at_fifteen().await;
    wiki.hands(Next {
        walk_gone: keys("P", 20)[17..].to_vec(),
        ..Next::default()
    });
    wiki.refresh("P-1").await.expect("three pages are no hold");
    assert_eq!(wiki.live().await, 17);
    wiki.accept().await;
    wiki.shows_a_guest_and_refuses(5, Refusal::said());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 5);
    let says =
        format!("{READ_FROM_THE_TOP}. This sync removed fewer than were held back: 12 of 15 pages");
    assert_eq!(wiki.health().await.detail, Some(says));
}

/// **Nothing goes that no accept covers** where most of a kind would, either:
/// with no accept the walk from the top is held, with its own numbers.
#[tokio::test]
async fn a_walk_from_the_top_that_nobody_accepted_is_held() {
    let wiki = held_at_fifteen().await;
    wiki.shows_a_guest_and_refuses(4, Refusal::said());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.walked_anew(), ["run-1"]);
    assert_eq!(wiki.live().await, 20, "nothing is tombstoned");
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
    assert_eq!(wiki.standing().await, Some((16, false)));
}

/// Nor does an accept cover more than the reader was shown, or another kind.
#[tokio::test]
async fn an_accept_covers_no_more_from_the_top() {
    for (shown, sees, held) in [("page", 4, 16), ("space", 5, 15)] {
        let wiki = held_at_fifteen().await;
        keep(&wiki.pool, &wiki.id, shown, 15, true).await;
        wiki.shows_a_guest_and_refuses(sees, Refusal::said());
        assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
        assert_eq!(wiki.walked_anew(), ["run-1"], "{shown}");
        assert_eq!(wiki.live().await, 20, "{shown}: nothing is tombstoned");
        assert_eq!(wiki.standing().await, Some((held, false)), "{shown}");
    }
}

/// The reader re-entered the credential instead: the walk from the top finds
/// every page, so the hold is gone with nobody's accept, and the next guest is
/// held again.
#[tokio::test]
async fn a_walk_from_the_top_that_finds_the_items_ends_the_hold() {
    let wiki = held_at_fifteen().await;
    wiki.shows_a_guest_and_refuses(20, Refusal::said());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 20);
    assert_eq!(wiki.standing().await, None);
    let says =
        format!("{READ_FROM_THE_TOP}. This sync removed fewer than were held back: 0 of 15 pages");
    assert_eq!(wiki.health().await.detail, Some(says));
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.live().await, 20, "held again");
}

/// Where fewer go than the reader accepted, the row gives both numbers, and then
/// what the adapter left out.
#[tokio::test]
async fn the_row_says_where_fewer_went_than_were_held_back() {
    for (sees, stays, went) in [(8, 8, 12), (0, 20, 0)] {
        let wiki = held_at_fifteen().await;
        wiki.accept().await;
        wiki.hands(Next {
            live: keys("P", sees),
            left_out: Some("boards unavailable (403)".to_owned()),
            refuses: Some(Refusal::said()),
            ..Next::default()
        });
        assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
        assert_eq!(wiki.live().await, stays, "a kind it handed none of stays");
        assert_eq!(wiki.standing().await, None);
        let says = format!(
            "{READ_FROM_THE_TOP}. This sync removed fewer than were held back: {went} of 15 pages; \
             boards unavailable (403)"
        );
        assert_eq!(wiki.health().await.detail, Some(says));
    }
}

/// **With no hold nothing changes**: the run fails with the adapter's error,
/// and *Backfill*, which is let through then, is the way on.
#[tokio::test]
async fn a_refused_position_with_no_hold_fails_the_run() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest_and_refuses(5, Refusal::said());
    let failed = wiki.engine_run().await;
    assert!(
        matches!(&failed, Err(SyncError::Source(SourceError::Protocol { message, .. }))
            if message == "journal 4711: 404"),
        "{failed:?}"
    );
    assert_eq!(wiki.walked_anew(), [""; 0]);
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
    assert_eq!(
        wiki.scheduled_run_in(RunMode::Backfill).await,
        SyncOutcome::Ok
    );
    assert_eq!(wiki.live().await, 20, "a backfill sweeps nothing");
}

/// Only the adapter's word starts the walk from the top. A run that fails
/// without it, as any component built before 1.22.0 does, fails as before and
/// its accept is withdrawn. So does one the sink stopped.
#[tokio::test]
async fn a_failure_the_adapter_says_nothing_of_is_a_failure() {
    let silent = Refusal {
        says: Vec::new(),
        ..Refusal::said()
    };
    let at_the_sink = Refusal {
        ends: Ends::AtTheSink,
        ..Refusal::said()
    };
    for refusal in [silent, at_the_sink] {
        let wiki = held_at_fifteen().await;
        wiki.accept().await;
        wiki.shows_a_guest_and_refuses(5, refusal);
        assert_eq!(wiki.scheduled_run().await, SyncOutcome::Error);
        assert_eq!(wiki.walked_anew(), [""; 0]);
        assert_eq!(wiki.standing().await, Some((15, false)));
        assert_eq!(wiki.live().await, 20);
    }
}

/// An adapter that refuses the walk from the top too isn't asked a third time:
/// the run fails, and its accept is withdrawn.
#[tokio::test]
async fn a_walk_from_the_top_that_is_refused_too_ends_the_run() {
    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    let refusal = Refusal {
        anew: true,
        ..Refusal::said()
    };
    wiki.shows_a_guest_and_refuses(5, refusal);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Error);
    assert_eq!(wiki.walked_anew(), ["run-1"], "once");
    assert_eq!(wiki.standing().await, Some((15, false)));
    assert_eq!(wiki.live().await, 20);
}

/// A word with nothing in it still starts the walk, and the row says no reason.
#[tokio::test]
async fn a_position_refused_without_a_reason_leaves_none_on_the_row() {
    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    let refusal = Refusal {
        says: vec![" ".to_owned()],
        ..Refusal::said()
    };
    wiki.shows_a_guest_and_refuses(8, refusal);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    let (says, _) = READ_FROM_THE_TOP.split_once(':').unwrap();
    let says = format!("{says}. This sync removed fewer than were held back: 12 of 15 pages");
    assert_eq!(wiki.health().await.detail, Some(says));
}

/// An adapter that says it and goes on all the same is believed: its run is
/// the one walk there is.
#[tokio::test]
async fn a_run_that_goes_on_after_all_is_the_only_walk() {
    let wiki = held_at_fifteen().await;
    let asked = wiki.asked.load(Ordering::SeqCst);
    let refusal = Refusal {
        ends: Ends::GoesOn,
        ..Refusal::said()
    };
    wiki.shows_a_guest_and_refuses(5, refusal);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.asked.load(Ordering::SeqCst), asked + 1);
    assert_eq!(wiki.walked_anew(), [""; 0]);
    assert_eq!(wiki.health().await.detail, None);
}

/// A walk from the top that fails leaves all as it was, and the accept is
/// withdrawn as after any failed run.
#[tokio::test]
async fn a_walk_from_the_top_that_fails_changes_nothing() {
    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    wiki.hands(Next {
        live: keys("P", 5),
        fails: true,
        refuses: Some(Refusal::said()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unreachable);
    assert_eq!(wiki.live().await, 20);
    assert_eq!(wiki.standing().await, Some((15, false)));
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
}

/// A refresh under a parent never reads from the top: it fails, and the hold
/// and the position stay.
#[tokio::test]
async fn a_refresh_under_a_hold_never_reads_from_the_top() {
    let wiki = held_at_fifteen().await;
    wiki.shows_a_guest_and_refuses(5, Refusal::said());
    let failed = wiki.refresh("P-1").await;
    assert!(matches!(failed, Err(SyncError::Source(_))), "{failed:?}");
    assert_eq!(wiki.walked_anew(), [""; 0]);
    assert_eq!(wiki.standing().await, Some((15, false)));
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
}

// -- #3195: an item counts for the kind it was live in ------------------------

/// What [`Fixture::waits_for`] answers for one kind.
fn held_kind(kind: &str, goes: u64, live: u64) -> [(String, u64, u64); 1] {
    [(kind.to_owned(), goes, live)]
}

/// **A tombstone counts for the kind the mirror held the item live in**,
/// whatever kind it is handed under: pages that go as tickets are pages that
/// go, in a source with no ticket and in one with more tickets than pages.
#[tokio::test]
async fn a_page_handed_gone_as_a_ticket_counts_as_a_page() {
    for (tickets, goes) in [(0, 20), (30, 11)] {
        let wiki = Fixture::new().await;
        wiki.hands(Next {
            live: [keys("P", 20), keys("T", tickets)].concat(),
            ..Next::default()
        });
        wiki.engine_run().await.expect("the first sync commits");
        wiki.hands(Next {
            gone: keys("P", goes),
            as_ticket: keys("P", goes),
            ..Next::default()
        });
        let hold = held(wiki.engine_run().await);
        assert_eq!(hold.plural, "pages");
        assert_eq!(wiki.waits_for().await, held_kind("page", goes as u64, 20));
        assert_eq!(wiki.live_kinds().await, (20, tickets as i64));
    }
}

/// So does a walk under a parent, read before it writes.
#[tokio::test]
async fn a_walk_s_page_handed_gone_as_a_ticket_counts_as_a_page() {
    for tickets in [0, 30] {
        let wiki = Fixture::new().await;
        wiki.hands(Next {
            live: [keys("P", 20), keys("T", tickets)].concat(),
            ..Next::default()
        });
        wiki.engine_run().await.expect("the first sync commits");
        let gone = keys("P", 20)[1..12].to_vec();
        wiki.hands(Next {
            walk_gone: gone.clone(),
            as_ticket: gone,
            ..Next::default()
        });
        let walked = wiki.refresh("P-1").await;
        assert!(matches!(walked, Err(SyncError::Held(_))), "{walked:?}");
        assert_eq!(wiki.waits_for().await, held_kind("page", 11, 20));
        assert_eq!(wiki.live_kinds().await, (20, tickets as i64));
        assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));
    }
}

/// And the walk from the top, which is held for one page, and whose row counts
/// the pages that went as pages.
#[tokio::test]
async fn the_walk_from_the_top_counts_a_page_handed_gone_as_a_ticket_as_a_page() {
    let wiki = held_at_fifteen().await;
    let last = keys("P", 20)[19..].to_vec();
    wiki.hands(Next {
        live: keys("P", 19),
        gone: last.clone(),
        as_ticket: last,
        refuses: Some(Refusal::said()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.waits_for().await, held_kind("page", 1, 20));
    assert_eq!(wiki.live().await, 20);

    let wiki = held_at_fifteen().await;
    wiki.accept().await;
    let gone = keys("P", 20)[5..].to_vec();
    wiki.hands(Next {
        live: keys("P", 5),
        gone: gone.clone(),
        as_ticket: gone,
        refuses: Some(Refusal::said()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live().await, 5);
    assert_eq!(
        wiki.health().await.detail.as_deref(),
        Some(READ_FROM_THE_TOP)
    );
}

/// A run that hands the pages live as tickets first, and deletes them a batch
/// later, has rewritten their kind by then. They were pages before it began.
#[tokio::test]
async fn a_page_the_run_itself_made_a_ticket_still_counts_as_a_page() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: [keys("P", 20), keys("N", knobas_sync::BATCH)].concat(),
        gone: keys("P", 20),
        as_ticket: keys("P", 20),
        ..Next::default()
    });
    held(wiki.engine_run().await);
    assert_eq!(wiki.waits_for().await, held_kind("page", 20, 20));
    assert_eq!(wiki.live_kinds().await, (20, 0));
}

/// A tombstone for a page that was not live removes nothing and counts for
/// nothing: one the mirror never held, and one that was dead and that the same
/// run raises and deletes again.
#[tokio::test]
async fn a_tombstone_for_a_page_that_was_not_live_counts_for_nothing() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        gone: keys("X", 11),
        ..Next::default()
    });
    let report = wiki.engine_run().await.expect("nothing is removed");
    assert_eq!((report.deleted, wiki.live().await), (11, 20));

    wiki.hands(Next {
        gone: keys("P", 10),
        ..Next::default()
    });
    wiki.engine_run().await.expect("half commits");
    wiki.hands(Next {
        live: [keys("P", 10), keys("N", knobas_sync::BATCH)].concat(),
        gone: keys("P", 10),
        ..Next::default()
    });
    wiki.engine_run().await.expect("nothing is removed");
    let new = i64::try_from(knobas_sync::BATCH).unwrap();
    assert_eq!(wiki.live_kinds().await, (10 + new, 0));
}

/// A live page that becomes a ticket leaves nothing, and holds nothing. From
/// then on it is a ticket, and goes as one.
#[tokio::test]
async fn a_live_page_that_becomes_a_ticket_is_not_held_and_then_goes_as_one() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 20),
        as_ticket: keys("P", 20),
        ..Next::default()
    });
    wiki.engine_run().await.expect("nothing is removed");
    assert_eq!(wiki.live_kinds().await, (0, 20));
    wiki.hands(Next {
        gone: keys("P", 20),
        ..Next::default()
    });
    held(wiki.engine_run().await);
    assert_eq!(wiki.waits_for().await, held_kind("ticket", 20, 20));
}

// -- #3232: a source added again over the items it left ----------------------

/// **The first sync of a source added again removes nothing unasked**, not a
/// single page: the wiki has no position to check its listing against, and its
/// index may lack a page that is still there. Nothing of the run is kept.
#[tokio::test]
async fn a_source_added_again_over_its_items_is_held_for_a_single_item() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (1, 20));
    assert!(hold.no_position, "{hold:?}");
    assert_eq!(wiki.live().await, 20);
    assert_eq!(wiki.cursor().await, None);
    assert_eq!(wiki.waits_for().await, held_kind("page", 1, 20));
}

/// Also where the source is switched off, whose items no view shows: *Sync now*
/// runs it all the same.
#[tokio::test]
async fn a_source_added_again_is_held_while_it_is_switched_off() {
    let wiki = Fixture::added_again_over(20).await;
    sqlx::query("update knobas.source_config set enabled = false where id = $1")
        .bind(&wiki.id)
        .execute(&wiki.pool)
        .await
        .unwrap();
    assert_eq!(wiki.live().await, 0);
    wiki.lists(19);
    assert_eq!(held(wiki.engine_run().await).tombstones, 1);
}

/// Where the wiki still lists every page, nobody is asked, whatever is new.
#[tokio::test]
async fn a_source_added_again_that_finds_every_item_asks_nothing() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(23);
    let report = wiki.engine_run().await.unwrap();
    assert_eq!((report.upserted, report.swept), (23, 0));
    assert_eq!(wiki.live().await, 23);
    assert!(wiki.cursor().await.is_some());
}

/// `run_once` with no position is its caller's choice, and *Load demo data* rests
/// on its sweep. It keeps the threshold.
#[tokio::test]
async fn run_once_without_a_position_keeps_the_threshold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    let report = knobas_sync::run_once(&wiki.pool, &wiki.wiki(), None)
        .await
        .unwrap();
    assert_eq!(report.swept, 1);
    assert_eq!(wiki.live().await, 19);
}

/// **An accept is for what was shown, and the runs after it are ordinary ones.**
/// The accept's run has no position either, so it is judged the same way. It
/// stores one, and from there four pages of seventeen go unasked.
#[tokio::test]
async fn an_accepted_first_sync_removes_what_was_shown_and_the_next_run_keeps_the_threshold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(17);
    assert_eq!(held(wiki.engine_run().await).tombstones, 3);
    wiki.accept().await;
    let report = wiki.engine_run().await.unwrap();
    assert_eq!(report.swept, 3);
    assert_eq!(wiki.live().await, 17);
    assert_eq!(wiki.standing().await, None);

    wiki.shows_a_guest(13);
    assert_eq!(wiki.engine_run().await.unwrap().swept, 4);
    assert_eq!(wiki.live().await, 13);
}

/// One page more than was shown is held again.
#[tokio::test]
async fn an_accept_does_not_cover_one_more_from_a_source_added_again() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(17);
    assert_eq!(held(wiki.engine_run().await).tombstones, 3);
    wiki.accept().await;
    wiki.lists(16);
    let hold = held(wiki.engine_run().await);
    assert_eq!(hold.tombstones, 4);
    assert!(hold.no_position);
    assert_eq!(wiki.standing().await, Some((4, false)));
    assert_eq!(wiki.live().await, 20);
}

/// Without an accept, a later sync that finds the pages ends the hold.
#[tokio::test]
async fn a_later_first_sync_that_finds_the_items_ends_the_hold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    held(wiki.engine_run().await);
    wiki.lists(20);
    assert_eq!(wiki.engine_run().await.unwrap().swept, 0);
    assert_eq!(wiki.standing().await, None);
    assert_eq!(wiki.live().await, 20);
}

/// A page the wiki itself hands as deleted is counted as one the sweep takes.
#[tokio::test]
async fn a_tombstone_handed_by_a_source_added_again_is_held_too() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next {
        live: keys("P", 19),
        gone: vec!["P-20".to_owned()],
        ..Next::default()
    });
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (1, 20));
    assert_eq!(wiki.live().await, 20);
}

/// The reader is told why: the health the scheduler sends carries the reason, and
/// its line is the one for a source added again.
#[tokio::test]
async fn a_held_first_sync_of_a_source_added_again_tells_the_health_why() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    let told = wiki.told.0.lock().unwrap().clone();
    let last = told.last().expect("the run told the source's health");
    assert!(
        last.hold.as_ref().is_some_and(|hold| hold.no_position),
        "{told:?}"
    );
    assert!(!last.hold.as_ref().unwrap().never_handed, "{told:?}");
    let says = wiki.health().await.detail.unwrap_or_default();
    assert!(says.contains("no earlier sync to go on from"), "{says}");
}

/// A backfill sweeps nothing, here as ever, and keeps the threshold: the page the
/// wiki says is deleted leaves, and the one it doesn't hand stays.
#[tokio::test]
async fn a_backfill_of_a_source_added_again_sweeps_nothing_and_is_not_held() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next {
        live: keys("P", 18),
        gone: vec!["P-19".to_owned()],
        ..Next::default()
    });
    assert_eq!(
        wiki.scheduled_run_in(RunMode::Backfill).await,
        SyncOutcome::Ok
    );
    assert_eq!(wiki.standing().await, None);
    assert_eq!(wiki.live().await, 19);
    assert!(wiki.cursor().await.is_some());
}

// -- #3249: and at the runs after its first ----------------------------------

/// **A first position that says nothing of the items a removed source left is no
/// word on them.** The wiki's index answers nothing at the first run, so nothing is
/// handed, nothing is held, and a position is stored. From it the wiki walks whole,
/// and its index still lacks one page.
#[tokio::test]
async fn a_source_added_again_whose_first_run_met_nothing_is_held_at_the_second() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    let position = wiki.cursor().await;
    assert!(position.is_some());
    wiki.shows_a_guest(19);
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (1, 20));
    assert!(hold.never_handed && !hold.no_position, "{hold:?}");
    assert_eq!(wiki.live().await, 20);
    assert_eq!(wiki.cursor().await, position);
}

/// Nor is the position of a *Backfill* pressed before the first run, which names
/// what it met.
#[tokio::test]
async fn a_source_added_again_whose_first_run_was_a_backfill_is_held_at_the_second() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    assert_eq!(
        wiki.scheduled_run_in(RunMode::Backfill).await,
        SyncOutcome::Ok
    );
    wiki.shows_a_guest(19);
    assert_eq!(held(wiki.engine_run().await).tombstones, 1);
    assert_eq!(wiki.live().await, 20);
}

/// Told by the item and not by the sweep: a wiki that was never removed loses a page
/// without a question.
#[tokio::test]
async fn a_whole_walk_of_a_source_never_removed_keeps_the_threshold() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(19);
    assert_eq!(wiki.engine_run().await.unwrap().swept, 1);
    assert_eq!(wiki.live().await, 19);
}

/// **By the item, and not by the source or the kind**: what a run has handed since
/// goes under the threshold, though before this run another page of its kind had been
/// met by none.
#[tokio::test]
async fn an_item_the_source_handed_since_goes_under_the_threshold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.lists(19);
    wiki.engine_run().await.unwrap();
    wiki.hands(Next {
        live: keys("P", 20)[1..].to_vec(),
        whole: true,
        ..Next::default()
    });
    assert_eq!(wiki.engine_run().await.unwrap().swept, 1);
    assert_eq!(wiki.live().await, 19);
}

/// Nor by old items of another kind that no run has met: the tickets stay, and a page
/// handed since goes.
#[tokio::test]
async fn old_items_of_another_kind_hold_no_item_handed_since() {
    let wiki = Fixture::new().await;
    wiki.hands(Next {
        live: [keys("P", 20), keys("T", 5)].concat(),
        ..Next::default()
    });
    wiki.engine_run().await.unwrap();
    let wiki = wiki.added_again().await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.lists(20);
    wiki.engine_run().await.unwrap();
    wiki.shows_a_guest(19);
    assert_eq!(wiki.engine_run().await.unwrap().swept, 1);
    assert_eq!(wiki.live_kinds().await, (19, 5));
}

/// A page the wiki itself hands as deleted is its word on that page, and no run from
/// a position asks for a single one.
#[tokio::test]
async fn a_tombstone_handed_for_an_item_never_handed_keeps_the_threshold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.hands(Next {
        live: keys("P", 19),
        gone: vec!["P-20".to_owned()],
        whole: true,
        ..Next::default()
    });
    assert_eq!(wiki.engine_run().await.unwrap().deleted, 1);
    assert_eq!(wiki.live().await, 19);
}

/// **The hold counts all that would go of the kind**, the page a run has handed since
/// too, because the accept is for a number. The accept's run is let through, and
/// after it nothing is left to ask about.
#[tokio::test]
async fn an_accept_covers_the_whole_kind_and_ends_it() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.lists(18);
    wiki.engine_run().await.unwrap();
    // P-1 was handed since, and P-20 never.
    let walk = |keys: Vec<String>| {
        wiki.hands(Next {
            live: keys,
            whole: true,
            ..Next::default()
        });
    };
    walk(keys("P", 19)[1..].to_vec());
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (2, 20));
    wiki.accept().await;
    assert_eq!(wiki.engine_run().await.unwrap().swept, 2);
    assert_eq!(wiki.live().await, 18);
    assert_eq!(wiki.standing().await, None);

    walk(keys("P", 19)[2..].to_vec());
    assert_eq!(wiki.engine_run().await.unwrap().swept, 1);
}

/// And of no other kind: a ticket the wiki hands as deleted in the same run is under
/// the threshold, and not in what the reader is asked.
#[tokio::test]
async fn the_hold_for_an_item_never_handed_leaves_other_kinds_out() {
    let wiki = Fixture::new().await;
    wiki.hands(Next {
        live: [keys("P", 20), keys("T", 20)].concat(),
        ..Next::default()
    });
    wiki.engine_run().await.unwrap();
    let wiki = wiki.added_again().await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.hands(Next {
        live: [keys("P", 19), keys("T", 20)[1..].to_vec()].concat(),
        gone: vec!["T-1".to_owned()],
        whole: true,
        ..Next::default()
    });
    held(wiki.engine_run().await);
    assert_eq!(wiki.waits_for().await, held_kind("page", 1, 20));
}

/// A page that was gone before the wiki was removed is no page of it to ask about.
#[tokio::test]
async fn an_item_tombstoned_before_the_source_was_removed_asks_nothing() {
    let wiki = Fixture::seeded(20).await;
    wiki.shows_a_guest(19);
    wiki.engine_run().await.unwrap();
    let wiki = wiki.added_again().await;
    wiki.lists(19);
    wiki.engine_run().await.unwrap();
    wiki.shows_a_guest(18);
    assert_eq!(wiki.engine_run().await.unwrap().swept, 1);
    assert_eq!(wiki.live().await, 18);
}

/// `run_once` with a position keeps the threshold too, as without one.
#[tokio::test]
async fn run_once_from_a_position_keeps_the_threshold() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.shows_a_guest(19);
    let position = Some("run-1".to_owned());
    let report = knobas_sync::run_once(&wiki.pool, &wiki.wiki(), position)
        .await
        .unwrap();
    assert_eq!(report.swept, 1);
}

/// The reader is told why, through the scheduler.
#[tokio::test]
async fn a_held_second_run_tells_the_health_that_the_items_were_never_handed() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    wiki.shows_a_guest(19);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    let told = wiki.told.0.lock().unwrap().clone();
    let hold = told.last().and_then(|last| last.hold.clone());
    assert!(hold.is_some_and(|hold| hold.never_handed), "{told:?}");
    let says = wiki.health().await.detail.unwrap_or_default();
    assert!(says.contains("no sync since has found them"), "{says}");
}

/// **What the adapter said it left out is kept with the hold**, whatever held the
/// run: the rollback takes the run, and the line says what may be missing from it.
#[tokio::test]
async fn a_held_run_keeps_what_the_adapter_said_it_left_out() {
    for added_again in [false, true] {
        let (wiki, live) = if added_again {
            (Fixture::added_again_over(20).await, 19)
        } else {
            (Fixture::seeded(20).await, 5)
        };
        wiki.hands(Next {
            live: keys("P", live),
            whole: true,
            left_out: Some("boards not read: board-21".to_owned()),
            ..Next::default()
        });
        assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
        let health = wiki.health().await;
        let hold = health.hold.expect("a hold");
        assert_eq!(hold.no_position, added_again);
        assert_eq!(hold.left_out.as_deref(), Some("boards not read: board-21"));
        let says = health.detail.unwrap_or_default();
        assert!(says.contains("(boards not read: board-21)"), "{says}");
    }
}

/// What the mirror could not take is not in that line (#3231): its copy stays, so it
/// is none of what would go. The next run that commits says it on the source's row.
#[tokio::test]
async fn a_held_run_does_not_name_what_the_mirror_could_not_take() {
    let wiki = Fixture::seeded(20).await;
    for left_out in [Some("boards not read: board-21".to_owned()), None] {
        wiki.hands(Next {
            live: keys("P", 5),
            whole: true,
            too_large: vec!["P-5".to_owned()],
            left_out: left_out.clone(),
            ..Next::default()
        });
        let hold = held(wiki.engine_run().await);
        assert_eq!(hold.tombstones, 15, "P-5 is still there");
        assert_eq!(hold.left_out, left_out);
    }
}

/// A NUL in the line costs neither the hold nor the line: no column can hold one, and
/// a hold that isn't stored can't be accepted.
#[tokio::test]
async fn a_line_with_a_nul_is_kept_with_the_hold() {
    let wiki = Fixture::seeded(20).await;
    wiki.hands(Next {
        live: keys("P", 5),
        whole: true,
        left_out: Some("boards\0 not read".to_owned()),
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    let hold = wiki.health().await.hold.expect("a hold to accept");
    assert_eq!(hold.left_out.as_deref(), Some("boards not read"));
}

/// And it goes with the next held run that left nothing out.
#[tokio::test]
async fn a_held_run_that_left_nothing_out_clears_the_line() {
    let wiki = Fixture::seeded(20).await;
    for left_out in [Some("boards not read: board-21".to_owned()), None] {
        wiki.hands(Next {
            live: keys("P", 5),
            whole: true,
            left_out: left_out.clone(),
            ..Next::default()
        });
        held(wiki.engine_run().await);
        assert_eq!(wiki.health().await.hold.unwrap().left_out, left_out);
    }
}

/// **The reason outlives a refused position** (#3145): the walk from the top says it
/// too, or the page would speak of the credential and no longer of an index that
/// lags.
#[tokio::test]
async fn a_walk_from_the_top_says_that_the_items_were_never_handed() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.hands(Next::default());
    wiki.engine_run().await.unwrap();
    wiki.shows_a_guest(19);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    wiki.refuses_and_shows(19, 0);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.walked_anew().len(), 1);
    let health = wiki.health().await;
    let hold = health.hold.unwrap();
    assert_eq!((hold.tombstones, hold.live), (1, 20));
    assert!(hold.never_handed, "{hold:?}");
    let says = health.detail.unwrap_or_default();
    assert!(says.contains("no sync since has found them"), "{says}");
}

/// By what that walk would take itself, and not by the hold that stands: it finds the
/// page no run had met, and misses one a run had.
#[tokio::test]
async fn a_walk_from_the_top_says_it_only_of_what_it_would_take() {
    let wiki = Fixture::added_again_over(20).await;
    wiki.lists(19);
    assert_eq!(
        wiki.scheduled_run_in(RunMode::Backfill).await,
        SyncOutcome::Ok
    );
    wiki.shows_a_guest(19);
    assert!(held(wiki.engine_run().await).never_handed);
    wiki.hands(Next {
        live: keys("P", 20)[1..].to_vec(),
        refuses: Some(Refusal::said()),
        ..Next::default()
    });
    let hold = held(wiki.engine_run().await);
    assert_eq!((hold.tombstones, hold.live), (1, 20));
    assert!(!hold.never_handed, "{hold:?}");
}

/// **A whole walk under a standing hold is held for any removal no accept
/// covers** (#3194): with 15 of 20 pages held back, a whole walk that lists all
/// 20 pages and misses 400 of 1,000 tickets is held rather than silently
/// sweeping the 400 tickets and dropping the hold, and an accept for the pages
/// alone does not let the 400 tickets go either. Without a standing hold, the
/// ordinary #2702 threshold still applies.
#[tokio::test]
async fn a_whole_walk_under_a_standing_hold_is_held_for_any_unaccepted_removal() {
    // Control: without a standing hold, 12 of 30 tickets (40% <= 50%) still
    // commits under #2702.
    let no_hold = Fixture::new().await;
    no_hold.hands(Next {
        live: [keys("P", 20), keys("T", 30)].concat(),
        ..Next::default()
    });
    no_hold.engine_run().await.expect("seed commits");
    no_hold.hands(Next {
        live: [keys("P", 20), keys("T", 18)].concat(),
        whole: true,
        whole_tickets: true,
        ..Next::default()
    });
    assert_eq!(no_hold.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(no_hold.live_kinds().await, (20, 18));

    // Main #3194 scenario: 20 pages and 1,000 tickets, standing hold on page.
    let wiki = Fixture::new().await;
    wiki.hands(Next {
        live: [keys("P", 20), keys("T", 1000)].concat(),
        ..Next::default()
    });
    wiki.engine_run().await.expect("seed commits");
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.waits_for().await, [("page".to_owned(), 15, 20)]);

    // Under the standing (unaccepted) hold, a whole walk that lists all pages
    // and misses 400 of 1,000 tickets is held and sweeps nothing.
    wiki.hands(Next {
        live: [keys("P", 20), keys("T", 600)].concat(),
        whole: true,
        whole_tickets: true,
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(wiki.waits_for().await, [("ticket".to_owned(), 400, 1000)]);
    assert_eq!(wiki.live_kinds().await, (20, 1000));
    assert_eq!(wiki.cursor().await.as_deref(), Some("run-1"));

    // Restore the page hold and accept it: an accept for 15 pages alone still
    // does not let the 400 tickets go.
    wiki.shows_a_guest(5);
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    wiki.accept().await;
    wiki.hands(Next {
        live: [keys("P", 5), keys("T", 600)].concat(),
        whole: true,
        whole_tickets: true,
        ..Next::default()
    });
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Unauthorized);
    assert_eq!(
        wiki.waits_for().await,
        [
            ("ticket".to_owned(), 400, 1000),
            ("page".to_owned(), 15, 20)
        ]
    );
    assert_eq!(wiki.live_kinds().await, (20, 1000));

    // Accepting the combined hold lets both go and drops the hold.
    wiki.accept().await;
    assert_eq!(wiki.scheduled_run().await, SyncOutcome::Ok);
    assert_eq!(wiki.live_kinds().await, (5, 600));
    assert_eq!(wiki.standing().await, None);
}
