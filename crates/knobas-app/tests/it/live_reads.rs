//! **Live reads, kept cheap** (#2239, #2240; ADR-0032), at the app's seam:
//! `sources::crud`'s reads and writes over a [`SourcesState`]'s
//! [`LiveSources`].
//!
//! * One source per source (#2240): ten reads build it once and ask the
//!   keychain once; a new credential, an edited address and a removal are
//!   each seen by the next read.
//! * The read cache (#2239): a view the adapter says is fixed is read once
//!   per entity and section; a live one every time; the cache drops the
//!   least recently used past its bound; nothing it holds reaches the
//!   database.
//!
//! The adapter is a fake that answers what it was built with and counts what
//! it is asked, because what is under test is the app's keeping of sources
//! and views, not an adapter's drawing: against the real Gitea, the read
//! cache's round trips are `tests/read_cache_live.rs`'s.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use knobas_app::sources::live::LiveSources;
use knobas_app::sources::{self, NewSource, Registry, SecretInput, SourcesError};
use knobas_secrets::{KeychainAccount, MemoryStore, Secret, SecretError, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::view::{Block, FileBytes, SourceView, Standing, ViewSection};
use knobas_source::{AuthMethod, Source, SourceDescriptor, SourceError};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

/// What the fake saw: builds, and every `(entity, section)` read.
#[derive(Default)]
struct Seen {
    builds: AtomicUsize,
    reads: Mutex<Vec<(String, Option<String>)>>,
    /// What a moving key reads as: bumped by a test, as a push moves a branch.
    version: AtomicUsize,
    /// Every read fails while set.
    failing: std::sync::atomic::AtomicBool,
    /// How many times `refused_writes` was asked.
    grants: AtomicUsize,
    /// How many times `reachable_transitions` was asked.
    transitions: AtomicUsize,
    /// How many times `ticket_fields` was asked.
    fields: AtomicUsize,
    /// The lane each view read was sent on (`knobas_http::current_lane`).
    lanes: Mutex<Vec<knobas_http::Lane>>,
}

impl Seen {}

struct Building(Arc<Seen>);

impl AdapterRegistry for Building {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process().descriptors()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        self.0.builds.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            instance,
            seen: self.0.clone(),
        }))
    }
}

/// Draws one text block naming the address and secret it was built with,
/// [`MARK`] and, for a key `big:<n>:…`, `n` bytes of padding. A key under
/// `commit/` is fixed, anything else live.
struct Fake {
    instance: SourceInstance,
    seen: Arc<Seen>,
}

/// In every view the fake draws, so the database can be searched for it.
const MARK: &str = "kept-in-memory-only-7f3a";
/// How long the fake takes over a key under `commit/slow`: a source further
/// away than any the spec's budget allows for.
const SLOW: std::time::Duration = std::time::Duration::from_millis(400);

fn key(entity: &str) -> &str {
    entity.split_once(':').map_or("", |(_, key)| key)
}

#[async_trait::async_trait]
impl Source for Fake {
    fn descriptor(&self) -> SourceDescriptor {
        let mut d = Registry::for_process()
            .descriptors()
            .into_iter()
            .find(|d| d.adapter_kind == "mock")
            .expect("the mock is compiled in");
        d.id = self.instance.id.clone();
        d
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }
    async fn sync(
        &self,
        cursor: Option<knobas_source::Cursor>,
        _sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        Ok(cursor.unwrap_or_default())
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }
    async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
        self.seen.transitions.fetch_add(1, Ordering::SeqCst);
        let version = self.seen.version.load(Ordering::SeqCst);
        Ok(vec![
            self.instance.secret.clone().unwrap_or_default(),
            format!("v{version}"),
        ])
    }
    async fn ticket_fields(
        &self,
        _entity: &str,
    ) -> Result<Option<knobas_source::ticket::TicketFields>, SourceError> {
        self.seen.fields.fetch_add(1, Ordering::SeqCst);
        let version = self.seen.version.load(Ordering::SeqCst);
        Ok(Some(
            serde_json::from_value(serde_json::json!({
                "fields": [{
                    "id": "title",
                    "label": "Title",
                    "kind": { "type": "text" },
                    "value": format!("v{version}")
                }]
            }))
            .expect("valid ticket field"),
        ))
    }
    fn view_standing(&self, entity: &str, _section: Option<&str>) -> Standing {
        if key(entity).starts_with("commit/") {
            Standing::Fixed
        } else if key(entity).starts_with("moving/") {
            Standing::Moving
        } else {
            Standing::Live
        }
    }
    fn refusal_standing(&self, ask: &knobas_source::grants::WriteAsk) -> Standing {
        if key(&ask.entity).starts_with("moving/") {
            Standing::Moving
        } else {
            Standing::Live
        }
    }
    /// A file `<name>-<n>.bin` is `n` bytes of `7`, refused over the cap with
    /// its size as an adapter must (never cut); read at a commit it is fixed.
    async fn file_bytes(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<Option<FileBytes>, SourceError> {
        self.seen
            .reads
            .lock()
            .unwrap()
            .push((entity.to_owned(), Some(format!("bytes:{path}@{commit:?}"))));
        if path == "gone.bin" {
            // What Gitea answers for a path the commit does not hold (#2279).
            return Err(SourceError::Protocol {
                status: Some(404),
                message: "HTTP 404 Not Found: not found".to_owned(),
            });
        }
        let size: u64 = path
            .trim_end_matches(".bin")
            .rsplit('-')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| SourceError::protocol(format!("no file {path:?}")))?;
        Ok(Some(if size > cap {
            FileBytes::TooLarge { size }
        } else {
            FileBytes::Read(vec![7; usize::try_from(size).unwrap()])
        }))
    }
    fn bytes_standing(&self, _entity: &str, _path: &str, commit: Option<&str>) -> Standing {
        if commit.is_some() {
            Standing::Fixed
        } else {
            Standing::Live
        }
    }
    /// Refuses every `commit_file` ask, naming the version, so a changed
    /// answer shows.
    async fn refused_writes(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<Vec<knobas_source::grants::RefusedWrite>, SourceError> {
        self.seen.grants.fetch_add(1, Ordering::SeqCst);
        if self.seen.failing.load(Ordering::SeqCst) {
            return Err(SourceError::protocol("down"));
        }
        let version = self.seen.version.load(Ordering::SeqCst);
        Ok(asks
            .iter()
            .filter(|ask| ask.op == "commit_file")
            .map(|ask| knobas_source::grants::RefusedWrite::of(ask, format!("v{version}")))
            .collect())
    }
    /// Under `said/`, says the standing with the answer, as an external
    /// adapter does (#2652): moving at version 0, live after. Elsewhere the
    /// trait's default, which says none.
    async fn refused_writes_with_standing(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<
        knobas_source::view::WithStanding<Vec<knobas_source::grants::RefusedWrite>>,
        SourceError,
    > {
        let refused = self.refused_writes(asks).await?;
        if !asks.iter().all(|ask| key(&ask.entity).starts_with("said/")) {
            return Ok(knobas_source::view::WithStanding::unsaid(refused));
        }
        let standing = if self.seen.version.load(Ordering::SeqCst) == 0 {
            Standing::Moving
        } else {
            Standing::Live
        };
        Ok(knobas_source::view::WithStanding::at(refused, standing))
    }
    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<SourceView>, SourceError> {
        self.seen
            .reads
            .lock()
            .unwrap()
            .push((entity.to_owned(), section.map(str::to_owned)));
        self.seen
            .lanes
            .lock()
            .unwrap()
            .push(knobas_http::current_lane());
        // Taken when the read is sent, as a server answers the state it
        // had then: a push during a slow read is not in its answer.
        let version = if key(entity).starts_with("moving/") {
            self.seen.version.load(Ordering::SeqCst)
        } else {
            0
        };
        if key(entity).starts_with("commit/slow") || key(entity).starts_with("moving/slow") {
            tokio::time::sleep(SLOW).await;
        }
        if self.seen.failing.load(Ordering::SeqCst) {
            return Err(SourceError::protocol("down"));
        }
        let padding = key(entity)
            .strip_prefix("commit/big:")
            .and_then(|rest| rest.split(':').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        // A compare of a head `held-feature` changes one file between two
        // whole shas, as Gitea's settles them (the forge-waits pass).
        if let Some(asked) = section.filter(|s| s.ends_with("...held-feature")) {
            let (files, truncated) = knobas_source::diff::parse_view(
                "diff --git a/pay.py b/pay.py\n--- a/pay.py\n+++ b/pay.py\n@@ -1 +1 @@\n-a = 1\n+a = 2\n",
            );
            return Ok(Some(SourceView::new(vec![ViewSection {
                id: asked.to_owned(),
                title: "Diff".to_owned(),
                count: None,
                deferred: false,
                blocks: vec![Block::Diff {
                    files,
                    truncated,
                    commentable: None,
                    gone: Vec::new(),
                    range: Some(knobas_source::view::DiffRange {
                        repository: entity.to_owned(),
                        base: "a".repeat(40),
                        head: "b".repeat(40),
                        commits: Vec::new(),
                        reviewed: None,
                    }),
                }],
            }])));
        }
        // A compare is a diff block, as Gitea's (#2271); one whose head is
        // `text` draws none, as a source that cannot compare would. A
        // commit's `diff` section is one too (#2319).
        if section == Some("diff")
            || section
                .and_then(|s| s.strip_prefix("compare:"))
                .is_some_and(|range| !range.ends_with("...text"))
        {
            return Ok(Some(SourceView::new(vec![ViewSection {
                id: section.unwrap_or_default().to_owned(),
                title: "Diff".to_owned(),
                count: None,
                deferred: false,
                blocks: vec![Block::Diff {
                    files: Vec::new(),
                    truncated: false,
                    commentable: None,
                    gone: Vec::new(),
                    range: None,
                }],
            }])));
        }
        Ok(Some(SourceView::new(vec![ViewSection {
            id: section.unwrap_or("whole").to_owned(),
            title: "Drawn".to_owned(),
            count: None,
            deferred: false,
            blocks: vec![Block::Text {
                text: format!(
                    "{MARK} {} {} v{version} {}",
                    self.instance.base_url,
                    self.instance.secret.as_deref().unwrap_or("-"),
                    "x".repeat(padding)
                ),
                markdown: false,
            }],
        }])))
    }
}

/// A keychain that counts its reads.
#[derive(Default)]
struct CountingKeychain {
    inner: MemoryStore,
    gets: AtomicUsize,
}

impl SecretStore for CountingKeychain {
    fn get(&self, account: &KeychainAccount) -> Result<Option<Secret>, SecretError> {
        self.gets.fetch_add(1, Ordering::SeqCst);
        self.inner.get(account)
    }
    fn put(&self, account: &KeychainAccount, secret: &Secret) -> Result<(), SecretError> {
        self.inner.put(account, secret)
    }
    fn delete(&self, account: &KeychainAccount) -> Result<(), SecretError> {
        self.inner.delete(account)
    }
}

struct Fixture {
    pool: PgPool,
    _keychain: Arc<CountingKeychain>,
    secrets: Arc<dyn SecretStore>,
    registry: Arc<dyn AdapterRegistry>,
    seen: Arc<Seen>,
    live: LiveSources,
    id: String,
}

async fn fixture_bound(bound: usize) -> Fixture {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    let keychain = Arc::new(CountingKeychain::default());
    let seen = Arc::new(Seen::default());
    let f = Fixture {
        pool,
        secrets: keychain.clone(),
        _keychain: keychain,
        registry: Arc::new(Building(seen.clone())),
        seen,
        live: LiveSources::with_bound(bound),
        id: format!("live-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
    };
    add(&f).await;
    f
}

async fn fixture() -> Fixture {
    fixture_bound(knobas_app::sources::live::DEFAULT_BOUND).await
}

async fn add(f: &Fixture) {
    sources::crud::add(
        &f.pool,
        &f.secrets,
        f.registry.as_ref(),
        NewSource {
            id: f.id.clone(),
            adapter_kind: "mock".to_owned(),
            display_name: "Fake".to_owned(),
            base_url: "https://one.example.invalid".to_owned(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: SecretInput::of("first-pat"),
            sync_interval_secs: 300,
            enabled: true,
            sync_by_hand: None,
        },
    )
    .await
    .unwrap();
}

impl Fixture {
    fn entity(&self, key: &str) -> String {
        format!("{}:{key}", self.id)
    }

    /// The view's text, read as the detail reads it.
    async fn read(&self, key: &str, section: Option<&str>) -> Result<String, SourcesError> {
        let view = sources::crud::view(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            &self.entity(key),
            section,
        )
        .await?
        .expect("the fake draws every entity");
        match &view.sections[0].blocks[0] {
            Block::Text { text, .. } => Ok(text.clone()),
            other => panic!("one text block, not {other:?}"),
        }
    }
}

// -- one source per source (#2240) --------------------------------------------

// -- the read cache (#2239) ---------------------------------------------------

// -- moving reads (#2242) and grants (#2241) ---------------------------------

impl Fixture {
    fn push(&self) {
        self.seen.version.fetch_add(1, Ordering::SeqCst);
    }
}

/// A read behind that fails keeps the kept answer and tells nobody.
#[tokio::test]
async fn a_failed_read_behind_keeps_the_answer_and_says_nothing() {
    let f = fixture().await;
    let heard = Arc::new(Mutex::new(Vec::new()));
    let ear = heard.clone();
    f.live
        .on_fresh(move |fresh| ear.lock().unwrap().push(fresh));
    let first = f.read("moving/repo", Some("branches")).await.unwrap();
    f.seen.failing.store(true, Ordering::SeqCst);
    f.push();
    assert_eq!(
        f.read("moving/repo", Some("branches")).await.unwrap(),
        first
    );
    settled(&f, "the failed read behind").await;
    assert_eq!(
        f.read("moving/repo", Some("branches")).await.unwrap(),
        first
    );
    settled(&f, "the second read behind").await;
    assert!(heard.lock().unwrap().is_empty(), "nothing said");
}

/// Until every read behind has ended, or fail naming `what`.
async fn settled(f: &Fixture, what: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(20), f.live.settled())
        .await
        .unwrap_or_else(|_| panic!("{what} never ended"));
}

// -- the byte read (#2256) ----------------------------------------------------

impl Fixture {}

// -- a range's diff: local git first (#2272, ADR-0036) ----------------------

// -- pages show what knobas last read (ADR-0042) ------------------------------

impl Fixture {}

/// By default (no explicit `page_pace` set — *Only when I press R*), cached and
/// held views are served directly with zero background re-reads — across
/// repeat visits and across restarts — until `forget_entity` (explicit `R`)
/// drops the mutable cache, or the user opts into background checks.
#[tokio::test]
async fn on_press_pace_skips_background_rechecks_until_explicit_forget() {
    let f = fixture().await;
    f.live.hold_in(f.pool.clone());

    let entity = f.entity("moving/repo");
    let first = sources::crud::shown(
        &f.pool,
        &f.secrets,
        &f.registry,
        &f.live,
        &entity,
        Some("branches"),
    )
    .await
    .unwrap()
    .expect("first view");
    settled(&f, "hold after first read").await;
    assert_eq!(f.seen.reads.lock().unwrap().len(), 1);

    // Source moves, repeat read in same session: served from memory, 0 reads behind.
    f.push();
    let again = sources::crud::shown(
        &f.pool,
        &f.secrets,
        &f.registry,
        &f.live,
        &entity,
        Some("branches"),
    )
    .await
    .unwrap()
    .expect("cached view");
    settled(&f, "no read behind on press pace").await;
    assert_eq!(again.view, first.view);
    assert_eq!(f.seen.reads.lock().unwrap().len(), 1);

    // Fresh LiveSources (restart): served from sync.held_read, 0 reads behind.
    let restarted = LiveSources::with_bound(knobas_app::sources::live::DEFAULT_BOUND);
    restarted.hold_in(f.pool.clone());
    let after_restart = sources::crud::shown(
        &f.pool,
        &f.secrets,
        &f.registry,
        &restarted,
        &entity,
        Some("branches"),
    )
    .await
    .unwrap()
    .expect("held view after restart");
    restarted.settled().await;
    assert_eq!(after_restart.view, first.view);
    assert_eq!(f.seen.reads.lock().unwrap().len(), 1);

    // Explicit forget (R refresh): next open reads live and gets v1.
    restarted.forget_entity(&entity).await;
    let refreshed = sources::crud::shown(
        &f.pool,
        &f.secrets,
        &f.registry,
        &restarted,
        &entity,
        Some("branches"),
    )
    .await
    .unwrap()
    .expect("refreshed view");
    assert_ne!(refreshed.view, first.view);
    assert_eq!(f.seen.reads.lock().unwrap().len(), 2);

    // Opting into background checks re-enables read_behind.
    sources::pace::set_page_pace(
        &f.pool,
        &f.id,
        Some(knobas_source::page::Pace::FifteenSeconds),
    )
    .await
    .unwrap();
    f.push();
    let stale = sources::crud::shown(
        &f.pool,
        &f.secrets,
        &f.registry,
        &restarted,
        &entity,
        Some("branches"),
    )
    .await
    .unwrap()
    .expect("served before read_behind");
    assert_eq!(stale.view, refreshed.view);
    restarted.settled().await;
    assert_eq!(f.seen.reads.lock().unwrap().len(), 3);
}

/// Ticket transitions and editable fields are cached in memory and
/// `sync.held_read` while the mirrored payload digest is unchanged, and
/// re-fetched automatically when the payload moves or `forget_entity` runs.
#[tokio::test]
async fn ticket_transitions_and_fields_cache_by_payload_and_invalidate() {
    let f = fixture().await;
    f.live.hold_in(f.pool.clone());
    let entity = f.entity("ticket/1");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ticket', 'Sample')")
        .bind(&entity)
        .execute(&f.pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1, $2, 'ticket', 'Sample', 'Sample', $3)",
    )
    .bind(&entity)
    .bind(&f.id)
    .bind(serde_json::json!({ "status": "To Do" }))
    .execute(&f.pool)
    .await
    .unwrap();

    // First read hits source; second read and restarted read both hit cache.
    let t1 =
        sources::crud::reachable_transitions(&f.pool, &f.secrets, &f.registry, &f.live, &entity)
            .await
            .unwrap();
    let t2 =
        sources::crud::reachable_transitions(&f.pool, &f.secrets, &f.registry, &f.live, &entity)
            .await
            .unwrap();
    assert_eq!(t1, t2);
    assert_eq!(f.seen.transitions.load(Ordering::SeqCst), 1);

    let f1 = sources::crud::ticket_fields(&f.pool, &f.secrets, &f.registry, &f.live, &entity)
        .await
        .unwrap();
    let f2 = sources::crud::ticket_fields(&f.pool, &f.secrets, &f.registry, &f.live, &entity)
        .await
        .unwrap();
    assert_eq!(f1, f2);
    assert_eq!(f.seen.fields.load(Ordering::SeqCst), 1);

    let restarted = LiveSources::with_bound(knobas_app::sources::live::DEFAULT_BOUND);
    restarted.hold_in(f.pool.clone());
    assert_eq!(
        sources::crud::reachable_transitions(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
            .await
            .unwrap(),
        t1
    );
    assert_eq!(
        sources::crud::ticket_fields(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
            .await
            .unwrap(),
        f1
    );
    assert_eq!(f.seen.transitions.load(Ordering::SeqCst), 1);
    assert_eq!(f.seen.fields.load(Ordering::SeqCst), 1);

    // Sync updates payload -> stamp moves -> re-fetched once.
    f.push();
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(&entity)
        .bind(serde_json::json!({ "status": "In Progress" }))
        .execute(&f.pool)
        .await
        .unwrap();
    let t3 =
        sources::crud::reachable_transitions(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
            .await
            .unwrap();
    let f3 = sources::crud::ticket_fields(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
        .await
        .unwrap();
    assert_ne!(t3, t1);
    assert_ne!(f3, f1);
    assert_eq!(f.seen.transitions.load(Ordering::SeqCst), 2);
    assert_eq!(f.seen.fields.load(Ordering::SeqCst), 2);

    // Explicit forget_entity (write landed or R pressed) -> re-fetched immediately.
    restarted.forget_entity(&entity).await;
    sources::crud::reachable_transitions(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
        .await
        .unwrap();
    sources::crud::ticket_fields(&f.pool, &f.secrets, &f.registry, &restarted, &entity)
        .await
        .unwrap();
    assert_eq!(f.seen.transitions.load(Ordering::SeqCst), 3);
    assert_eq!(f.seen.fields.load(Ordering::SeqCst), 3);
}

/// Write-permission grants persist in `sync.held_read` across restarts and do
/// not fire background re-probes under the default `OnPress` pace, until
/// `forget_entity` (explicit `R`) drops them.
#[tokio::test]
async fn grants_persist_across_restarts_and_skip_reprobes_on_press_pace() {
    let f = fixture().await;
    f.live.hold_in(f.pool.clone());

    let entity = f.entity("moving/repo");
    let asks = vec![knobas_source::grants::WriteAsk::new(&entity, "commit_file")];
    let first =
        sources::crud::refused_writes(&f.pool, &f.secrets, &f.registry, &f.live, &asks).await;
    assert_eq!(first.len(), 1);
    assert_eq!(f.seen.grants.load(Ordering::SeqCst), 1);

    // Aging past GRANTS_FRESH under OnPress pace does not re-probe behind.
    f.push();
    f.live.age_reads(chrono::TimeDelta::minutes(10));
    let same =
        sources::crud::refused_writes(&f.pool, &f.secrets, &f.registry, &f.live, &asks).await;
    settled(&f, "no grant re-probe on press pace").await;
    assert_eq!(same, first);
    assert_eq!(f.seen.grants.load(Ordering::SeqCst), 1);

    // Restarted LiveSources loads grants from sync.held_read with 0 probes.
    let restarted = LiveSources::with_bound(knobas_app::sources::live::DEFAULT_BOUND);
    restarted.hold_in(f.pool.clone());
    let held =
        sources::crud::refused_writes(&f.pool, &f.secrets, &f.registry, &restarted, &asks).await;
    restarted.settled().await;
    assert_eq!(held, first);
    assert_eq!(f.seen.grants.load(Ordering::SeqCst), 1);

    // Explicit forget_entity (R refresh) clears grants and re-probes live.
    restarted.forget_entity(&entity).await;
    let refreshed =
        sources::crud::refused_writes(&f.pool, &f.secrets, &f.registry, &restarted, &asks).await;
    assert_ne!(refreshed, first);
    assert_eq!(f.seen.grants.load(Ordering::SeqCst), 2);
}
