//! Expiry (#2751, ADR-0068): a kind whose adapter declares that its items
//! expire loses an item that has rested in a state longer than the state is
//! kept for, though the source still has it. Judged on arrival and after
//! each run, never held by the tombstone hold, and never of an item that is
//! linked.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use knobas_db::embedded::Connector;
use knobas_source::expiry::{Expiry, ExpiryGroup, Keep, Rest};
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, KindInfo, KindPaths, PayloadPath, Sink, Source,
    SourceDescriptor, SourceError, StatePath, StateValue, SyncItem, Tone, WriteOp,
};
use knobas_sync::SyncError;
use knobas_sync::config::{self, AuthKind, InsertConfig};
use sqlx::PgPool;

const NOON: &str = "2026-12-01T12:00:00Z";

pub(super) fn noon() -> DateTime<Utc> {
    NOON.parse().unwrap()
}

/// One run as the source hands it.
#[derive(Clone)]
pub(super) struct Run {
    pub(super) key: String,
    pub(super) state: &'static str,
    pub(super) finished: Option<DateTime<Utc>>,
    pub(super) deleted: bool,
    /// Its parent lane, by key, and its group.
    pub(super) lane: &'static str,
    pub(super) flow: &'static str,
}

pub(super) fn run(key: &str, state: &'static str, finished: Option<DateTime<Utc>>) -> Run {
    Run {
        key: key.to_owned(),
        state,
        finished,
        deleted: false,
        lane: "north",
        flow: "Load",
    }
}

/// A run under `lane`, in `flow`.
fn run_in(key: &str, lane: &'static str, flow: &'static str, finished: DateTime<Utc>) -> Run {
    Run {
        lane,
        flow,
        ..run(key, "done", Some(finished))
    }
}

/// A slip of a run: an item under it that has no state of its own.
#[derive(Clone)]
pub(super) struct Slip {
    key: String,
    /// What it names as its parent, by key: a run, a lane or another slip.
    run: String,
}

pub(super) fn slip(key: &str, run: &str) -> Slip {
    Slip {
        key: key.to_owned(),
        run: run.to_owned(),
    }
}

/// One thing a source hands, where the order matters (#3082).
#[derive(Clone)]
pub(super) enum Step {
    Run(Run),
    Slip(Slip),
    /// Everything handed so far is written before what comes next.
    NextBatch,
}

/// A source whose `run`s are kept a day when done and a week when failed,
/// handing what it is told, with the runs' `slip`s.
#[derive(Clone)]
pub(super) struct Runs {
    pub(super) id: String,
    pub(super) next: Arc<Mutex<Vec<Run>>>,
    /// The lanes it hands, a kind walked whole: a lane left out is swept.
    pub(super) lanes: Arc<Mutex<Vec<&'static str>>>,
    /// The slips it hands.
    pub(super) slips: Arc<Mutex<Vec<Slip>>>,
    /// What it hands before the rest, in this order.
    pub(super) steps: Arc<Mutex<Vec<Step>>>,
    /// What a refresh walks under the run it asks for (ADR-0047), where set.
    pub(super) walk: Arc<Mutex<Option<Vec<Step>>>>,
    /// Declares that a slip leaves with its run.
    pub(super) slips_leave: bool,
    /// Declares a lane as a slip's only parent.
    pub(super) slips_under_lanes_only: bool,
    /// Declares the finished instant where no record has it.
    pub(super) wrong_finished: bool,
    /// Declares the group where no record has it.
    pub(super) wrong_group: bool,
}

#[async_trait]
impl Source for Runs {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(serde_json::json!({
            "id": self.id, "adapter_kind": "runs", "name": "Runs", "capabilities": [],
            "adapter_version": "0.1.0", "auth_methods": ["Pat"], "write_ops": [],
            "entity_kinds": [], "config_schema": { "type": "object", "properties": {} }
        }))
        .unwrap();
        d.entity_kinds = vec![
            KindInfo {
                id: "run".into(),
                label: "Run".into(),
                plural: "Runs".into(),
                monogram: "RN".into(),
                full_sync_exhaustive: false,
                refreshes: false,
                title_stays_in_mirror: false,
                searchable: true,
            },
            KindInfo {
                id: "lane".into(),
                label: "Lane".into(),
                plural: "Lanes".into(),
                monogram: "LN".into(),
                full_sync_exhaustive: true,
                refreshes: false,
                title_stays_in_mirror: false,
                searchable: true,
            },
            KindInfo {
                id: "slip".into(),
                label: "Slip".into(),
                plural: "Slips".into(),
                monogram: "SL".into(),
                full_sync_exhaustive: false,
                refreshes: false,
                title_stays_in_mirror: false,
                searchable: true,
            },
        ];
        let at = |key: &str| vec![PayloadPath::of([key])];
        d.payload_paths = vec![KindPaths {
            kind: "run".into(),
            parent: vec![knobas_source::ParentPath {
                kind: "lane".into(),
                at: PayloadPath::of(["lane"]),
                names: vec![PayloadPath::of(["key"])],
                key: vec![PayloadPath::of(["key"])],
            }],
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                values: vec![
                    StateValue::of("running", Tone::Info),
                    StateValue::of("done", Tone::Ok),
                    StateValue::of("failed", Tone::Err),
                ],
                ..StatePath::default()
            }],
            expiry: Some(Expiry {
                finished: at(if self.wrong_finished {
                    "ended"
                } else {
                    "finished"
                }),
                rest: vec![
                    Rest {
                        value: "done".into(),
                        keep: Keep::Day,
                    },
                    Rest {
                        value: "failed".into(),
                        keep: Keep::Week,
                    },
                ],
                group: Some(ExpiryGroup {
                    label: "Flow".into(),
                    at: at(if self.wrong_group {
                        "flow_name"
                    } else {
                        "flow"
                    }),
                }),
            }),
            ..KindPaths::default()
        }];
        // A slip names its run in either of two places, or a lane, or the
        // slip it is stapled to: the first that reads is its parent.
        let under = |kind: &str, at: &str| knobas_source::ParentPath {
            kind: kind.into(),
            at: PayloadPath::of([at]),
            names: vec![PayloadPath::of(["key"])],
            key: vec![PayloadPath::of(["key"])],
        };
        d.payload_paths.push(KindPaths {
            kind: "slip".into(),
            parent: if self.slips_under_lanes_only {
                vec![under("lane", "lane")]
            } else {
                vec![
                    under("run", "run"),
                    under("run", "runs"),
                    under("lane", "lane"),
                    under("slip", "slip"),
                ]
            },
            leaves_with_parent: self.slips_leave,
            ..KindPaths::default()
        });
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
        let steps = self.steps.lock().unwrap().clone();
        for step in &steps {
            match step {
                Step::Run(r) => sink.item(self.item(r)).await?,
                Step::Slip(n) => sink.item(self.slip(n)).await?,
                Step::NextBatch => {
                    // The engine writes at a full buffer: one item, over and
                    // over, fills it.
                    let filler = self.item(&run("filler", "running", None));
                    for _ in 0..knobas_sync::BATCH {
                        sink.item(filler.clone()).await?;
                    }
                }
            }
        }
        let next = self.next.lock().unwrap().clone();
        for r in &next {
            sink.item(self.item(r)).await?;
        }
        let slips = self.slips.lock().unwrap().clone();
        for n in &slips {
            sink.item(self.slip(n)).await?;
        }
        let lanes = self.lanes.lock().unwrap().clone();
        for lane in &lanes {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new(&self.id, &format!("lane-{lane}")),
                kind: "lane".to_owned(),
                title: format!("{lane} lane"),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({ "key": format!("lane-{lane}") }),
                web_url: None,
                deleted: false,
            })
            .await?;
        }
        if !lanes.is_empty() {
            sink.walked_whole("lane").await;
        }
        Ok(format!("handed-{}", next.len()))
    }

    /// A run by id, as the source hands it now; one it no longer hands is
    /// gone.
    async fn refresh(&self, entity: &str) -> Result<knobas_source::RefreshAnswer, SourceError> {
        if self.walk.lock().unwrap().is_some() {
            return Ok(knobas_source::RefreshAnswer::NotOffered);
        }
        let next = self.next.lock().unwrap().clone();
        Ok(next
            .iter()
            .find(|r| format!("{}:{}", self.id, r.key) == entity)
            .map_or(knobas_source::RefreshAnswer::Gone, |r| {
                knobas_source::RefreshAnswer::Item(self.item(r))
            }))
    }

    async fn refresh_under(
        &self,
        _entity: &str,
        _cursor: Option<&str>,
    ) -> Result<knobas_source::UnderAnswer, SourceError> {
        let Some(steps) = self.walk.lock().unwrap().clone() else {
            return Ok(knobas_source::UnderAnswer::NotOffered);
        };
        let items = steps
            .iter()
            .filter_map(|step| match step {
                Step::Run(r) => Some(self.item(r)),
                Step::Slip(n) => Some(self.slip(n)),
                Step::NextBatch => None,
            })
            .collect();
        Ok(knobas_source::UnderAnswer::Walked {
            items,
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

impl Runs {
    /// `n` as the source hands it: its run under `run`, or, for a key that
    /// starts with `chained`, as the last of a chain under `runs`.
    fn slip(&self, n: &Slip) -> SyncItem {
        let payload = if n.key.starts_with("chained") {
            serde_json::json!({ "run": null, "runs": [{ "key": "no-such" }, { "key": n.run }] })
        } else {
            let at = ["lane", "slip"]
                .into_iter()
                .find(|kind| n.run.starts_with(&format!("{kind}-")))
                .unwrap_or("run");
            serde_json::json!({ at: { "key": n.run } })
        };
        let title_run = if n.run.len() > 64 {
            &n.run[..64]
        } else {
            &n.run
        };
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, &n.key),
            kind: "slip".to_owned(),
            title: format!("{} of {title_run}", n.key),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload,
            web_url: None,
            deleted: false,
        }
    }

    /// `r` as the source hands it.
    fn item(&self, r: &Run) -> SyncItem {
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, &r.key),
            kind: "run".to_owned(),
            title: format!("{} {}", r.key, r.state),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({
                "state": r.state,
                "finished": r.finished.map(|t| t.to_rfc3339()),
                "flow": r.flow,
                "lane": { "key": format!("lane-{}", r.lane) },
            }),
            web_url: None,
            deleted: r.deleted,
        }
    }
}

pub(super) struct Fixture {
    pub(super) pool: PgPool,
    pub(super) connector: Connector,
    pub(super) source: Runs,
}

/// Add the source `id`.
async fn configure(pool: &PgPool, id: &str) {
    config::insert(
        pool,
        &InsertConfig {
            id: id.to_owned(),
            adapter_kind: "runs".into(),
            display_name: "Runs".into(),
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

impl Fixture {
    async fn new() -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        Self::on(pool, knobas_db::test_util::test_connector().await).await
    }

    /// One in a database of its own: for what reads or deletes whatever
    /// expired in the whole of it.
    pub(super) async fn alone(label: &str) -> Self {
        let connector = knobas_db::test_util::scratch_database(label).await;
        Self::on(connector.pool(5).await.unwrap(), connector).await
    }

    pub(super) async fn on(pool: PgPool, connector: Connector) -> Self {
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("exp-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        configure(&pool, &id).await;
        Self {
            pool,
            connector,
            source: Runs {
                id,
                next: Arc::new(Mutex::new(Vec::new())),
                lanes: Arc::new(Mutex::new(Vec::new())),
                slips: Arc::new(Mutex::new(Vec::new())),
                steps: Arc::new(Mutex::new(Vec::new())),
                walk: Arc::new(Mutex::new(None)),
                slips_leave: false,
                slips_under_lanes_only: false,
                wrong_finished: false,
                wrong_group: false,
            },
        }
    }

    pub(super) fn hands(&self, runs: Vec<Run>) {
        *self.source.next.lock().unwrap() = runs;
    }

    pub(super) fn hands_slips(&self, slips: Vec<Slip>) {
        *self.source.slips.lock().unwrap() = slips;
    }

    pub(super) fn hands_in_order(&self, steps: Vec<Step>) {
        *self.source.steps.lock().unwrap() = steps;
    }

    /// *Do not keep*, for a done run.
    pub(super) async fn do_not_keep_done_runs(&self) {
        knobas_sync::expiry::set_keep(
            &self.pool,
            &self.source.id,
            "run",
            &knobas_sync::expiry::KeepScope::Source,
            "done",
            Some(Keep::DoNotKeep),
        )
        .await
        .unwrap();
    }

    /// The keys of the source with a row of any kind, in `knobas.entity` or
    /// `sync.item`, live or not, but the filler's.
    pub(super) async fn written(&self) -> Vec<String> {
        let ids: Vec<String> = sqlx::query_scalar(
            "select id from (select id from knobas.entity where starts_with(id, $1 || ':')
                             union select entity_id from sync.item where source_id = $1) held
              where id <> $1 || ':filler' order by id collate \"C\"",
        )
        .bind(&self.source.id)
        .fetch_all(&self.pool)
        .await
        .unwrap();
        let prefix = format!("{}:", self.source.id);
        ids.into_iter()
            .map(|id| id.strip_prefix(&prefix).unwrap().to_owned())
            .collect()
    }

    /// Each slip the mirror holds, by key: whether it is live, and whether
    /// it expired.
    pub(super) async fn slips(&self) -> Vec<(String, bool, bool)> {
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "select e.id, e.deleted_at is null, e.expired
               from knobas.entity e join sync.item i on i.entity_id = e.id
              where i.source_id = $1 and i.kind = 'slip' order by e.id",
        )
        .bind(&self.source.id)
        .fetch_all(&self.pool)
        .await
        .unwrap();
        let prefix = format!("{}:", self.source.id);
        rows.into_iter()
            .map(|(id, live, expired)| {
                (id.strip_prefix(&prefix).unwrap().to_owned(), live, expired)
            })
            .collect()
    }

    pub(super) fn id(&self, key: &str) -> String {
        format!("{}:{key}", self.source.id)
    }

    /// A run of the engine from the stored cursor, judged at `now`.
    pub(super) async fn run_at(
        &self,
        now: DateTime<Utc>,
    ) -> Result<knobas_sync::SyncReport, SyncError> {
        let mut conn = self.connector.connect().await.unwrap();
        knobas_sync::expiry::at(
            now,
            knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, &self.source),
        )
        .await
    }

    /// A refresh of the run `key` by id, judged at `now`.
    pub(super) async fn refresh_at(
        &self,
        now: DateTime<Utc>,
        key: &str,
    ) -> Result<knobas_sync::refresh::RefreshOutcome, SyncError> {
        let mut conn = self.connector.connect().await.unwrap();
        knobas_sync::expiry::at(
            now,
            knobas_sync::refresh::refresh_item(&mut conn, &self.source, &self.id(key)),
        )
        .await
    }

    /// Each of the source's items the mirror holds, by key: whether it is
    /// live, and whether it expired.
    pub(super) async fn held(&self) -> Vec<(String, bool, bool)> {
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "select e.id, e.deleted_at is null, e.expired
               from knobas.entity e join sync.item i on i.entity_id = e.id
              where i.source_id = $1 and i.kind = 'run' order by e.id",
        )
        .bind(&self.source.id)
        .fetch_all(&self.pool)
        .await
        .unwrap();
        let prefix = format!("{}:", self.source.id);
        rows.into_iter()
            .map(|(id, live, expired)| {
                (id.strip_prefix(&prefix).unwrap().to_owned(), live, expired)
            })
            .collect()
    }

    pub(super) async fn live(&self) -> Vec<String> {
        self.held()
            .await
            .into_iter()
            .filter(|(_, live, _)| *live)
            .map(|(key, _, _)| key)
            .collect()
    }

    pub(super) async fn link(&self, from: &str, to: &str) {
        sqlx::query(
            "insert into knobas.link (from_id, to_id, origin, created_by)
             values ($1, $2, 'manual', 'user')",
        )
        .bind(self.id(from))
        .bind(self.id(to))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A job whose context is anchored on `key`.
    pub(super) async fn anchor_a_job(&self, key: &str) {
        let job = format!("ctx:{}", self.source.id);
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1, 'ctx', 'Slip')")
            .bind(&job)
            .execute(&self.pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into knobas.context (id, kind, title, anchor_id)
             values ($1, 'ticket', 'Slip', $2)",
        )
        .bind(&job)
        .bind(self.id(key))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A proposal between `from` and `to` that nobody has confirmed: a
    /// detector's guess, not a link (#2769). Shaped as the detector writes
    /// one (`knobas_core::suggest`'s `driver_head!`).
    pub(super) async fn propose(&self, from: &str, to: &str) {
        sqlx::query(
            "insert into knobas.link
                    (from_id, to_id, relation, origin, created_by,
                     confirmed_at, rule, rule_class, reason)
             values ($1, $2, 'related', 'suggested', 'knobas',
                     null, 'branch_name_key', 'exact_key', 'both name the same key')",
        )
        .bind(self.id(from))
        .bind(self.id(to))
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

/// A finished run is kept for its state's time and then leaves the mirror,
/// marked as expired, after the run that finds it past: a done run after a
/// day, a failed one after a week. A run still running stays whatever its
/// age.
#[tokio::test]
async fn a_finished_item_leaves_the_mirror_once_past_its_state_s_keep_time() {
    let f = Fixture::new().await;
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("failed", "failed", Some(noon())),
        run("running", "running", None),
    ]);
    f.run_at(noon() + Duration::hours(1)).await.unwrap();
    assert_eq!(f.live().await, ["done", "failed", "running"]);

    // A day on, the source hands nothing new: the run after it judges the
    // mirror it left.
    f.hands(Vec::new());
    f.run_at(noon() + Duration::days(1)).await.unwrap();
    assert_eq!(
        f.held().await,
        [
            ("done".to_owned(), false, true),
            ("failed".to_owned(), true, false),
            ("running".to_owned(), true, false),
        ]
    );
    f.run_at(noon() + Duration::days(8)).await.unwrap();
    assert_eq!(f.live().await, ["running"]);
}

/// On arrival, an item already past its keep time is not written; one the
/// mirror holds live is expired; one within it is written.
#[tokio::test]
async fn an_item_that_arrives_past_its_keep_time_is_not_written() {
    let f = Fixture::new().await;
    f.hands(vec![
        run("old", "done", Some(noon() - Duration::days(2))),
        run("new", "done", Some(noon() - Duration::hours(2))),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.held().await,
        [("new".to_owned(), true, false)],
        "the old one was never written"
    );

    // The new one comes to be past its day while the source still hands it.
    f.hands(vec![run("new", "done", Some(noon() - Duration::hours(2)))]);
    f.run_at(noon() + Duration::days(1)).await.unwrap();
    assert_eq!(f.held().await, [("new".to_owned(), false, true)]);
}

/// A refresh is an arrival too (ADR-0031: it goes through the run's item
/// write): a run read by id past its keep time is expired where the mirror
/// holds it live and is not written back, and the refresh says it is gone;
/// read again in a state that is kept, it is live again.
#[tokio::test]
async fn a_refresh_past_the_keep_time_expires_the_item_and_writes_nothing() {
    use knobas_sync::refresh::RefreshOutcome;
    let f = Fixture::new().await;
    f.hands(vec![run("r", "done", Some(noon()))]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.live().await, ["r"]);

    let read = f.refresh_at(noon() + Duration::days(2), "r").await;
    assert_eq!(read.unwrap(), RefreshOutcome::Gone);
    assert_eq!(f.held().await, [("r".to_owned(), false, true)]);
    let again = f.refresh_at(noon() + Duration::days(2), "r").await;
    assert_eq!(again.unwrap(), RefreshOutcome::Gone);
    assert_eq!(
        f.held().await,
        [("r".to_owned(), false, true)],
        "an expired item read again past its day is not brought back"
    );

    f.hands(vec![run("r", "running", None)]);
    let rerun = f.refresh_at(noon() + Duration::days(2), "r").await;
    assert_eq!(rerun.unwrap(), RefreshOutcome::Refreshed);
    assert_eq!(f.held().await, [("r".to_owned(), true, false)]);
}

/// An item that is linked does not expire, on arrival or after a run.
#[tokio::test]
async fn a_linked_item_does_not_expire() {
    let f = Fixture::new().await;
    f.hands(vec![
        run("a", "done", Some(noon())),
        run("b", "done", Some(noon())),
        run("c", "done", Some(noon())),
    ]);
    f.run_at(noon()).await.unwrap();
    f.link("a", "b").await;

    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.live().await, ["a", "b"], "both ends of the link stay");
}

/// A proposal is not a link until it is confirmed (#2769): an item whose
/// only link is an unconfirmed proposal expires, handed again or not, while
/// the ends of a confirmed link stay. A run sweeps after its arrivals, so
/// arrival alone is witnessed by the refresh test below.
#[tokio::test]
async fn an_item_with_only_a_proposed_link_expires() {
    for handed_again in [true, false] {
        let f = Fixture::new().await;
        let all = || {
            vec![
                run("a", "done", Some(noon())),
                run("b", "done", Some(noon())),
                run("c", "done", Some(noon())),
                run("d", "done", Some(noon())),
            ]
        };
        f.hands(all());
        f.run_at(noon()).await.unwrap();
        f.link("a", "b").await;
        f.propose("c", "d").await;

        f.hands(if handed_again { all() } else { Vec::new() });
        f.run_at(noon() + Duration::days(2)).await.unwrap();
        assert_eq!(
            f.live().await,
            ["a", "b"],
            "only the confirmed link's ends stay (handed again: {handed_again})"
        );
    }
}

/// On arrival alone (a refresh sweeps nothing), an item whose only link is
/// a proposal is expired and one at a confirmed link's end is kept (#2769).
#[tokio::test]
async fn a_refresh_expires_an_item_with_only_a_proposed_link() {
    use knobas_sync::refresh::RefreshOutcome;
    let f = Fixture::new().await;
    f.hands(vec![
        run("a", "done", Some(noon())),
        run("b", "done", Some(noon())),
        run("c", "done", Some(noon())),
        run("d", "done", Some(noon())),
    ]);
    f.run_at(noon()).await.unwrap();
    f.link("a", "b").await;
    f.propose("c", "d").await;

    let later = noon() + Duration::days(2);
    assert_eq!(
        f.refresh_at(later, "c").await.unwrap(),
        RefreshOutcome::Gone
    );
    assert_ne!(
        f.refresh_at(later, "a").await.unwrap(),
        RefreshOutcome::Gone
    );
    assert_eq!(
        f.live().await,
        ["a", "b", "d"],
        "only the refreshed proposal's end expired"
    );
}

/// A run that expires most of a kind is not held and raises no health
/// line; one that tombstones most of it for another reason still is.
#[tokio::test]
async fn expiry_is_never_held_and_the_hold_still_holds_the_rest() {
    let f = Fixture::new().await;
    let many = |state: &'static str, finished: Option<DateTime<Utc>>, n: usize| {
        (0..n)
            .map(|i| run(&format!("{state}-{i:02}"), state, finished))
            .collect::<Vec<_>>()
    };
    let mut first = many("done", Some(noon()), 12);
    first.extend(many("running", None, 14));
    f.hands(first);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.live().await.len(), 26);

    // Twelve of 26 expire, and the source tombstones the fourteen running:
    // 14 of the 26 live are removed for another reason, so the run is held,
    // and nothing of it lands.
    let mut gone = many("running", None, 14);
    for r in &mut gone {
        r.deleted = true;
    }
    f.hands(gone);
    let held = f.run_at(noon() + Duration::days(2)).await;
    assert!(
        matches!(held, Err(SyncError::Held(ref h)) if h.tombstones == 14),
        "{held:?}"
    );
    assert_eq!(f.live().await.len(), 26);

    // The source hands the twelve done ones again, past their day, and
    // tombstones two running ones: fourteen of 26 leave, but twelve of
    // them expired, so the run commits.
    let mut again = many("done", Some(noon()), 12);
    let mut two = many("running", None, 2);
    for r in &mut two {
        r.deleted = true;
    }
    again.extend(two);
    f.hands(again);
    let committed = f.run_at(noon() + Duration::days(2)).await;
    assert!(committed.is_ok(), "{committed:?}");
    assert_eq!(f.live().await.len(), 12);

    // A whole kind expiring at once, after a run that hands nothing.
    let g = Fixture::new().await;
    g.hands(many("done", Some(noon()), 20));
    g.run_at(noon()).await.unwrap();
    g.hands(Vec::new());
    g.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(
        g.live().await,
        Vec::<String>::new(),
        "all twenty expired, none held"
    );
}

/// The first sync's data check: a finished instant no record resolves turns
/// expiry off for the kind and names the path, and nothing expires.
#[tokio::test]
async fn a_finished_instant_no_record_resolves_turns_expiry_off() {
    let mut f = Fixture::new().await;
    f.source.wrong_finished = true;
    f.hands(vec![run("r", "done", Some(noon() - Duration::days(30)))]);
    f.run_at(noon()).await.unwrap();
    f.run_at(noon() + Duration::days(60)).await.unwrap();
    assert_eq!(f.live().await, ["r"]);
    let misses = knobas_sync::expiry::misses(&f.pool).await.unwrap();
    assert_eq!(
        misses.get(&f.source.id).cloned().unwrap_or_default(),
        [knobas_sync::expiry::Miss {
            kind: "run".into(),
            field: "finished".into(),
            path: "ended".into(),
        }]
    );
}

/// The reader's keep times for the source (#2752): a longer one than the
/// suggestion holds a done run past its day; *do not keep* never writes a
/// failed one; and a value put back to the suggestion keeps a day again.
#[tokio::test]
async fn the_source_s_keep_times_beat_the_adapter_s_suggestion() {
    use knobas_sync::expiry::{KeepScope, set_keep};
    let f = Fixture::new().await;
    set_keep(
        &f.pool,
        &f.source.id,
        "run",
        &KeepScope::Source,
        "done",
        Some(Keep::Week),
    )
    .await
    .unwrap();
    set_keep(
        &f.pool,
        &f.source.id,
        "run",
        &KeepScope::Source,
        "failed",
        Some(Keep::DoNotKeep),
    )
    .await
    .unwrap();
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("failed", "failed", Some(noon())),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.live().await, ["done"], "a failed run is never written");

    f.hands(Vec::new());
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.live().await, ["done"], "kept a week");

    // Back to the suggestion: a shorter time takes effect at the next run.
    set_keep(
        &f.pool,
        &f.source.id,
        "run",
        &KeepScope::Source,
        "done",
        None,
    )
    .await
    .unwrap();
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.live().await, Vec::<String>::new());

    // A longer one brings nothing back by itself.
    set_keep(
        &f.pool,
        &f.source.id,
        "run",
        &KeepScope::Source,
        "done",
        Some(Keep::Forever),
    )
    .await
    .unwrap();
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.live().await, Vec::<String>::new());
    assert_eq!(
        knobas_sync::expiry::settings(&f.pool, &f.source.id)
            .await
            .unwrap()
            .kinds["run"]
            .source,
        [
            ("done".to_owned(), Keep::Forever),
            ("failed".to_owned(), Keep::DoNotKeep)
        ]
        .into_iter()
        .collect()
    );
}

/// The nearest keep time wins (#2753): a group's inside its parent, then
/// the parent's, then the source's, then the adapter's suggestion. Two
/// lanes and two flows with different times; and a lane that no longer
/// exists takes its settings with it.
#[tokio::test]
async fn the_nearest_keep_time_wins_and_a_gone_parent_takes_its_own() {
    use knobas_sync::expiry::{KeepScope, set_keep};
    let f = Fixture::new().await;
    let (north, south) = (f.id("lane-north"), f.id("lane-south"));
    let set = |scope: KeepScope, keep: Keep| {
        let (pool, id) = (f.pool.clone(), f.source.id.clone());
        async move {
            set_keep(&pool, &id, "run", &scope, "done", Some(keep))
                .await
                .unwrap()
        }
    };
    // The source keeps done runs a week; north a month, and north's Restow
    // flow forever; south's Load flow not at all.
    set(KeepScope::Source, Keep::Week).await;
    set(KeepScope::Parent(north.clone()), Keep::Month).await;
    set(
        KeepScope::Group {
            parent: north.clone(),
            group: "Restow".into(),
        },
        Keep::Forever,
    )
    .await;
    set(
        KeepScope::Group {
            parent: south.clone(),
            group: "Load".into(),
        },
        Keep::DoNotKeep,
    )
    .await;
    *f.source.lanes.lock().unwrap() = vec!["north", "south"];
    f.hands(vec![
        run_in("north-load", "north", "Load", noon()),
        run_in("north-restow", "north", "Restow", noon()),
        run_in("south-load", "south", "Load", noon()),
        run_in("south-restow", "south", "Restow", noon()),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.live().await,
        ["north-load", "north-restow", "south-restow"]
    );

    f.hands(Vec::new());
    f.run_at(noon() + Duration::days(8)).await.unwrap();
    assert_eq!(
        f.live().await,
        ["north-load", "north-restow"],
        "south's Restow follows the source's week"
    );
    f.run_at(noon() + Duration::days(31)).await.unwrap();
    assert_eq!(
        f.live().await,
        ["north-restow"],
        "north's Load follows north's month"
    );

    // The south lane goes from the source: its settings go with it at the
    // next run; north's stay.
    *f.source.lanes.lock().unwrap() = vec!["north"];
    f.run_at(noon() + Duration::days(31)).await.unwrap();
    let kept = knobas_sync::expiry::settings(&f.pool, &f.source.id)
        .await
        .unwrap();
    assert_eq!(
        kept.kinds["run"].parents.keys().collect::<Vec<_>>(),
        [&north]
    );
    assert_eq!(kept.at("run", &KeepScope::Source, "done"), Some(Keep::Week));
}

/// A run whose only change is that items expired changed the mirror, and
/// says so (#2770): what `last_changed` and the run's activity line read
/// (`RunCounts::touched`) counts the items expired after the run and the
/// live copies expired on arrival, so the nav's counts are read again.
#[tokio::test]
async fn a_run_that_only_expired_items_says_it_changed_the_mirror() {
    use knobas_sync::run_log::RunCounts;

    // After the run: the source hands nothing new, from the same position.
    let f = Fixture::new().await;
    f.hands(vec![run("done", "done", Some(noon()))]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.run_at(noon() + Duration::hours(1)).await.unwrap();
    let report = f.run_at(noon() + Duration::days(1)).await.unwrap();
    assert_eq!(f.live().await, Vec::<String>::new(), "the done run expired");
    assert_eq!(
        RunCounts::of(&report).touched(),
        1,
        "one item expired after the run, and nothing else moved"
    );

    // On arrival: the source hands the same run again, from the same
    // position, and the mirror's live copy of it expires.
    let f = Fixture::new().await;
    f.hands(vec![run("new", "done", Some(noon() - Duration::hours(2)))]);
    f.run_at(noon()).await.unwrap();
    let report = f.run_at(noon() + Duration::days(1)).await.unwrap();
    assert_eq!(f.held().await, [("new".to_owned(), false, true)]);
    assert_eq!(
        RunCounts::of(&report).touched(),
        1,
        "one live copy expired on arrival, and nothing was written"
    );
}

/// The kind's kept counts (#2828) follow what expires: an item that expires
/// after the run that finds it past its keep time leaves them in that run's
/// transaction, and so does one that expires on arrival.
#[tokio::test]
async fn the_kept_counts_follow_what_expires() {
    let f = Fixture::new().await;
    let by = vec![vec!["state".to_owned()]];
    let kept = || async {
        let mut kept: Vec<(String, u64)> =
            knobas_sync::kind_count::read(&f.pool, &[f.source.id.as_str()], "run", &by)
                .await
                .unwrap()
                .into_iter()
                .map(|row| {
                    let state = row.vals[0].as_ref().and_then(|v| v.as_str()).unwrap_or("");
                    (state.to_owned(), row.items)
                })
                .collect();
        kept.sort();
        kept
    };
    let at = |pairs: &[(&str, u64)]| -> Vec<(String, u64)> {
        pairs.iter().map(|(s, n)| ((*s).to_owned(), *n)).collect()
    };
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("failed", "failed", Some(noon())),
        run("running", "running", None),
    ]);
    f.run_at(noon() + Duration::hours(1)).await.unwrap();
    assert_eq!(
        kept().await,
        at(&[("done", 1), ("failed", 1), ("running", 1)])
    );

    // Past the done run's day, handed nothing: it expires after the run.
    f.hands(Vec::new());
    f.run_at(noon() + Duration::days(1)).await.unwrap();
    assert_eq!(kept().await, at(&[("failed", 1), ("running", 1)]));

    // Past the failed run's week, handed again: it expires on arrival.
    f.hands(vec![run("failed", "failed", Some(noon()))]);
    f.run_at(noon() + Duration::days(8)).await.unwrap();
    assert_eq!(kept().await, at(&[("running", 1)]));
}

/// What the readers' statement before #2828 answers for `kind` of `source`
/// by `by`, from every live payload: the truth the kept counts must hold.
async fn counted_from_the_payloads(
    pool: &PgPool,
    source: &str,
    kind: &str,
    by: &[Vec<String>],
) -> Vec<(String, u64)> {
    use sqlx::Row as _;
    let columns: String = (0..by.len())
        .map(|n| format!("i.payload #> ${}::text[], ", n + 3))
        .collect();
    let groups = (1..=by.len())
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let grouped = if by.is_empty() {
        String::new()
    } else {
        format!(" group by {groups}")
    };
    let sql = format!(
        "select {columns}count(*) from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.kind = $1 and i.source_id = $2 and e.deleted_at is null{grouped}"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(kind)
        .bind(source);
    for path in by {
        query = query.bind(path);
    }
    let mut rows: Vec<(String, u64)> = query
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .map(|row| {
            let vals: Vec<Option<serde_json::Value>> =
                (0..by.len()).map(|n| row.try_get(n).unwrap()).collect();
            let n: i64 = row.try_get(by.len()).unwrap();
            (
                serde_json::json!(vals).to_string(),
                u64::try_from(n).unwrap(),
            )
        })
        .filter(|(_, n)| *n > 0)
        .collect();
    rows.sort();
    rows
}

/// **The kept counts never drift from the payloads (#2828).** A seeded
/// random sequence of runs (items written, changed, tombstoned by the
/// source, expired after the run and on arrival, lanes swept) and refreshes
/// (an item read again, or gone), each followed by the kept counts of both
/// kinds held to what the readers' old statement answers from every live
/// payload.
#[tokio::test]
async fn the_kept_counts_match_the_payloads_over_a_random_sequence() {
    let f = Fixture::new().await;
    let source = f.source.id.clone();
    let declared = f.source.descriptor().payload_paths;
    let by_run = knobas_sync::kind_count::paths_of(declared.iter().find(|p| p.kind == "run"));
    assert_eq!(
        by_run.len(),
        3,
        "the state, and the lane's key as an object and a chain"
    );
    let by_lane = vec![vec!["key".to_owned()]];
    let kept = |kind: &'static str, by: Vec<Vec<String>>| {
        let (pool, source) = (f.pool.clone(), source.clone());
        async move {
            let mut rows: Vec<(String, u64)> =
                knobas_sync::kind_count::read(&pool, &[source.as_str()], kind, &by)
                    .await
                    .unwrap()
                    .into_iter()
                    .map(|row| (serde_json::json!(row.vals).to_string(), row.items))
                    .collect();
            rows.sort();
            rows
        }
    };

    // A fixed seed: a failure replays.
    let mut seed: u64 = 0x2828_2026_1209;
    let mut next = move |n: u64| -> u64 {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    const STATES: [&str; 3] = ["running", "done", "failed"];
    const LANES: [&str; 4] = ["north", "south", "east", "west"];
    let mut clock = noon();
    let (mut swept, mut refreshed, mut gone, mut runs) = (0u64, 0u32, 0u32, 0u32);
    for step in 0..60 {
        clock += Duration::hours(i64::try_from(next(30)).unwrap());
        if step > 0 && next(4) == 0 {
            // The source moved on since the run: some of what it holds
            // changed state, so a refresh reads it anew.
            for r in f.source.next.lock().unwrap().iter_mut() {
                if next(2) == 0 {
                    r.state = STATES[usize::try_from(next(3)).unwrap()];
                    r.finished = (r.state != "running").then_some(clock);
                }
            }
            let key = format!("R-{}", next(12));
            match f.refresh_at(clock, &key).await.unwrap() {
                knobas_sync::refresh::RefreshOutcome::Refreshed => refreshed += 1,
                knobas_sync::refresh::RefreshOutcome::Gone => gone += 1,
                _ => {}
            }
        } else {
            let mut hand = Vec::new();
            for n in 0..12 {
                if next(3) == 0 {
                    continue;
                }
                let state = STATES[usize::try_from(next(3)).unwrap()];
                let finished = (state != "running")
                    .then(|| clock - Duration::hours(i64::try_from(next(24 * 10)).unwrap()));
                hand.push(Run {
                    deleted: next(10) == 0,
                    lane: LANES[usize::try_from(next(4)).unwrap()],
                    ..run(&format!("R-{n}"), state, finished)
                });
            }
            f.hands(hand);
            *f.source.lanes.lock().unwrap() =
                LANES.iter().copied().filter(|_| next(4) != 0).collect();
            if let Ok(report) = f.run_at(clock).await {
                swept += report.swept;
                runs += 1;
            }
        }
        assert_eq!(
            kept("run", by_run.clone()).await,
            counted_from_the_payloads(&f.pool, &source, "run", &by_run).await,
            "the runs' kept counts after step {step}"
        );
        assert_eq!(
            kept("lane", by_lane.clone()).await,
            counted_from_the_payloads(&f.pool, &source, "lane", &by_lane).await,
            "the lanes' kept counts after step {step}"
        );
    }
    let expired: i64 = sqlx::query_scalar(
        "select count(*) from knobas.entity e join sync.item i on i.entity_id = e.id
          where i.source_id = $1 and e.expired",
    )
    .bind(&source)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    eprintln!("runs {runs}, swept {swept}, refreshed {refreshed}, gone {gone}, expired {expired}");
    assert!(runs > 20 && swept > 0 && refreshed > 0 && gone > 0 && expired > 0);
}

/// What a slip is once it left with its run, and while it stays, as
/// [`Fixture::slips`] answers it.
pub(super) fn left(key: &str) -> (String, bool, bool) {
    (key.to_owned(), false, true)
}
pub(super) fn stays(key: &str) -> (String, bool, bool) {
    (key.to_owned(), true, false)
}

/// **A kind that leaves with its parent** (#2855): a done run kept a day
/// takes its slips with it when it expires, in the same run, marked as
/// expired and counted in the report; another run's slip stays. The source
/// hands neither again, so the slips' own state is never asked. A slip is
/// found under its run wherever the first of its declared places reads.
#[tokio::test]
async fn an_item_leaves_with_its_expired_parent() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("failed", "failed", Some(noon())),
    ]);
    f.hands_slips(vec![
        slip("a", "done"),
        slip("b", "failed"),
        slip("chained", "done"),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.slips().await, [stays("a"), stays("b"), stays("chained")]);

    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let report = f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.live().await, ["failed"]);
    assert_eq!(f.slips().await, [left("a"), stays("b"), left("chained")]);
    assert_eq!(report.swept, 3, "the run and its two slips");
}

/// A child written after its parent expired in an earlier run, as one the
/// source hands late, leaves in the run that wrote it; and one written
/// before the kind declared it leaves with the next run.
#[tokio::test]
async fn an_item_leaves_when_its_parent_expired_in_an_earlier_run() {
    let mut f = Fixture::new().await;
    f.hands(vec![run("done", "done", Some(noon()))]);
    f.hands_slips(vec![slip("early", "done")]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();
    assert_eq!(f.live().await, Vec::<String>::new());
    assert_eq!(
        f.slips().await,
        [stays("early")],
        "the kind declares nothing"
    );

    f.source.slips_leave = true;
    f.hands_slips(vec![slip("late", "done")]);
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("early"), left("late")]);
}

/// A parent the adapter tombstones, and one the sweep does, take their
/// children along as an expired one does: marked as expired, so the
/// tombstone hold never counts them, though the twelve slips are every slip
/// the source has.
#[tokio::test]
async fn an_item_leaves_with_a_parent_the_adapter_or_the_sweep_tombstoned() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    let running = run("live", "running", None);
    f.hands(vec![run("cut", "running", None), running.clone()]);
    *f.source.lanes.lock().unwrap() = vec!["north", "south"];
    let mut slips: Vec<Slip> = (10..21).map(|n| slip(&format!("s{n}"), "cut")).collect();
    slips.push(slip("swept", "lane-south"));
    f.hands_slips(slips.clone());
    f.run_at(noon()).await.unwrap();
    assert!(f.slips().await.iter().all(|(_, live, _)| *live));

    let mut cut = run("cut", "running", None);
    cut.deleted = true;
    f.hands(vec![cut, running]);
    f.hands_slips(Vec::new());
    *f.source.lanes.lock().unwrap() = vec!["north"];
    f.run_at(noon()).await.expect("nothing held the run");
    assert_eq!(
        f.slips().await,
        slips.iter().map(|s| left(&s.key)).collect::<Vec<_>>()
    );
    let of_run: Vec<(String, bool, bool)> = f.held().await;
    assert!(
        of_run.contains(&("cut".to_owned(), false, false)),
        "the parent itself is the source's tombstone: {of_run:?}"
    );
}

/// What keeps a child: a link of its own, a job's context anchored on it, a
/// parent the mirror never held, one whose item went with a removed source
/// and left only its entity, and a parent that is itself linked and so never
/// expires. A child naming no parent stays too. Once its link is removed, a
/// child leaves with the next run.
#[tokio::test]
async fn a_linked_an_anchored_and_a_parentless_item_stay() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("linked", "done", Some(noon())),
        run("other", "running", None),
    ]);
    f.hands_slips(vec![
        slip("a-gone", "done"),
        slip("b-linked", "done"),
        slip("c-anchored", "done"),
        slip("d-unmirrored", "never-held"),
        slip("e-under-a-linked-run", "linked"),
        slip("f-blank", " "),
        slip("g-purged", "purged"),
    ]);
    sqlx::query("insert into knobas.entity (id, kind, deleted_at) values ($1, 'run', now())")
        .bind(f.id("purged"))
        .execute(&f.pool)
        .await
        .unwrap();
    f.run_at(noon()).await.unwrap();
    f.link("b-linked", "other").await;
    f.link("linked", "other").await;
    f.anchor_a_job("c-anchored").await;

    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();
    assert_eq!(f.live().await, ["linked", "other"]);
    assert_eq!(
        f.slips().await,
        [
            left("a-gone"),
            stays("b-linked"),
            stays("c-anchored"),
            stays("d-unmirrored"),
            stays("e-under-a-linked-run"),
            stays("f-blank"),
            stays("g-purged"),
        ]
    );

    sqlx::query("delete from knobas.link where from_id = $1 or to_id = $1")
        .bind(f.id("b-linked"))
        .execute(&f.pool)
        .await
        .unwrap();
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await[1], left("b-linked"));
}

/// An item under one that left with its parent leaves in the same run.
#[tokio::test]
async fn an_item_under_one_that_left_leaves_too() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![run("done", "done", Some(noon()))]);
    f.hands_slips(vec![
        slip("slip-1", "slip-2"),
        slip("slip-2", "slip-3"),
        slip("slip-3", "done"),
        slip("slip-4", "slip-5"),
        slip("slip-5", "never-held"),
    ]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(
        f.slips().await,
        [
            left("slip-1"),
            left("slip-2"),
            left("slip-3"),
            stays("slip-4"),
            stays("slip-5"),
        ]
    );
}

/// A parent handed again in a kept state is live again; its children come
/// back only when the source hands them again.
#[tokio::test]
async fn a_parent_that_comes_back_brings_no_item_back() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![run("done", "done", Some(noon()))]);
    f.hands_slips(vec![slip("a", "done"), slip("b", "done")]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("a"), left("b")]);

    f.hands(vec![run("done", "running", None)]);
    f.run_at(later).await.unwrap();
    assert_eq!(f.live().await, ["done"]);
    assert_eq!(f.slips().await, [left("a"), left("b")]);

    f.hands_slips(vec![slip("b", "done")]);
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("a"), stays("b")]);
}

/// A done run as it first arrives, and the same one still running.
fn done(key: &str) -> Step {
    Step::Run(run(key, "done", Some(noon())))
}
fn running(key: &str) -> Step {
    Step::Run(run(key, "running", None))
}
fn under(key: &str, parent: &str) -> Step {
    Step::Slip(slip(key, parent))
}

/// **An item whose parent the run refuses is refused with it** (#3082), in
/// the parent's own batch, on either side of it, and in later ones: neither
/// leaves a row. *Do not keep* and a keep time that passed before the run
/// first arrived are the same case. An item of a run that is kept is written.
#[tokio::test]
async fn an_item_handed_with_or_after_its_refused_parent_is_not_written() {
    for (keeps_none, now) in [(true, noon()), (false, noon() + Duration::days(2))] {
        let mut f = Fixture::new().await;
        f.source.slips_leave = true;
        if keeps_none {
            f.do_not_keep_done_runs().await;
        }
        f.hands_in_order(vec![
            under("a", "over"),
            done("over"),
            under("b", "over"),
            under("chained", "over"),
            running("on"),
            under("d", "on"),
            Step::NextBatch,
            under("e", "over"),
            Step::NextBatch,
            under("f", "over"),
            under("g", "on"),
        ]);
        let report = f.run_at(now).await.unwrap();
        assert_eq!(f.written().await, ["d", "g", "on"], "{keeps_none}");
        assert_eq!(f.slips().await, [stays("d"), stays("g")]);
        assert_eq!(report.swept, 0, "nothing was written to be removed");
    }
}

/// An item written before the run refused its parent expires at the run's
/// end: marked as expired and counted in what the run removed.
#[tokio::test]
async fn an_item_handed_before_its_refused_parent_expires_at_the_run_s_end() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![
        under("a", "over"),
        under("b", "over"),
        under("c", "never-handed"),
        Step::NextBatch,
        done("over"),
        under("d", "over"),
    ]);
    let report = f.run_at(noon()).await.unwrap();
    assert_eq!(f.slips().await, [left("a"), left("b"), stays("c")]);
    assert_eq!(report.swept, 2);
}

/// Items the mirror held live, under a parent it never held, leave in the run
/// that refuses the parent, handed again or not. The tombstone hold judges
/// that run, since the source tombstones a run of its own in it, and does not
/// count them, though twelve of the fourteen slips left on arrival.
#[tokio::test]
async fn items_held_live_leave_in_the_run_that_refuses_their_parent() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    let keys: Vec<String> = (10..24).map(|n| format!("s{n}")).collect();
    let mut first = vec![running("cut"), running("on")];
    first.extend(keys.iter().map(|key| under(key, "over")));
    f.hands_in_order(first);
    f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.slips().await,
        keys.iter().map(|key| stays(key)).collect::<Vec<_>>(),
        "no run handed their parent"
    );

    let mut cut = run("cut", "running", None);
    cut.deleted = true;
    let mut again = vec![Step::Run(cut), done("over")];
    again.extend(keys[..6].iter().map(|key| under(key, "over")));
    again.push(Step::NextBatch);
    again.extend(keys[6..12].iter().map(|key| under(key, "over")));
    f.hands_in_order(again);
    let report = f.run_at(noon()).await.expect("nothing held the run");
    assert_eq!(report.deleted, 1, "the hold looked at the run");
    assert_eq!(
        f.slips().await,
        keys.iter().map(|key| left(key)).collect::<Vec<_>>()
    );
    assert_eq!(report.swept, 14, "on arrival and after the run");
    assert!(!f.written().await.contains(&"over".to_owned()));
}

/// An item that is linked, or anchors a job's context, is written and stays
/// wherever it stands to its refused parent, and so does an item under it.
#[tokio::test]
async fn a_linked_or_an_anchored_item_of_a_refused_parent_is_written() {
    for again in [
        // With its parent, after it, before it, and not handed again.
        vec![
            done("over"),
            under("slip-linked", "over"),
            under("slip-job", "over"),
        ],
        vec![
            done("over"),
            Step::NextBatch,
            under("slip-linked", "over"),
            under("slip-job", "over"),
        ],
        vec![
            under("slip-linked", "over"),
            under("slip-job", "over"),
            Step::NextBatch,
            done("over"),
        ],
        vec![done("over")],
    ] {
        let mut f = Fixture::new().await;
        f.source.slips_leave = true;
        f.do_not_keep_done_runs().await;
        f.hands_in_order(vec![
            running("other"),
            under("slip-linked", "over"),
            under("slip-job", "over"),
            under("slip-loose", "over"),
            under("under-linked", "slip-linked"),
        ]);
        f.run_at(noon()).await.unwrap();
        f.link("slip-linked", "other").await;
        f.anchor_a_job("slip-job").await;

        sqlx::query("update sync.item set title = 'old' where source_id = $1 and kind = 'slip'")
            .bind(&f.source.id)
            .execute(&f.pool)
            .await
            .unwrap();

        let handed = again.len() > 1;
        let mut steps = again;
        steps.push(under("under-linked", "slip-linked"));
        f.hands_in_order(steps);
        f.run_at(noon()).await.unwrap();
        for key in ["slip-linked", "slip-job"] {
            let title: String =
                sqlx::query_scalar("select title from sync.item where entity_id = $1")
                    .bind(f.id(key))
                    .fetch_one(&f.pool)
                    .await
                    .unwrap();
            assert_eq!(title != "old", handed, "{key} is written when it is handed");
        }
        assert_eq!(
            f.slips().await,
            [
                stays("slip-job"),
                stays("slip-linked"),
                left("slip-loose"),
                stays("under-linked"),
            ]
        );
    }
}

/// An item under a refused one leaves with it, along a chain: in one batch,
/// in later ones, and written before any of it.
#[tokio::test]
async fn an_item_under_a_refused_item_is_not_written_either() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![
        under("early", "slip-1"),
        Step::NextBatch,
        // Against the order the batch is judged in.
        under("slip-1", "slip-2"),
        under("slip-2", "slip-3"),
        under("slip-3", "over"),
        done("over"),
        Step::NextBatch,
        under("slip-4", "slip-3"),
        Step::NextBatch,
        under("slip-5", "slip-4"),
        under("slip-6", "slip-7"),
        under("slip-7", "slip-6"),
    ]);
    let report = f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.slips().await,
        [left("early"), stays("slip-6"), stays("slip-7")],
        "two that name each other leave with nobody"
    );
    assert_eq!(f.written().await, ["early", "slip-6", "slip-7"]);
    assert_eq!(report.swept, 1);
}

/// A parent refused and then handed again in a kept state, later in the same
/// run, is written, and so is what is handed with it or after it. The item
/// refused in between is not brought back; the one written before stays.
#[tokio::test]
async fn a_refused_parent_written_later_in_the_run_is_a_parent_again() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![
        under("a-before", "over"),
        Step::NextBatch,
        done("over"),
        Step::NextBatch,
        under("b-between", "over"),
        Step::NextBatch,
        under("c-with", "over"),
        running("over"),
        Step::NextBatch,
        under("d-after", "over"),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(
        f.slips().await,
        [stays("a-before"), stays("c-with"), stays("d-after")]
    );
    assert_eq!(f.written().await, ["a-before", "c-with", "d-after", "over"]);
}

/// The memory is the run's own: an item handed in a later run than its
/// refused parent stays, as one whose parent nobody ever handed does. The run
/// that hands the parent again and refuses it again takes it along.
#[tokio::test]
async fn an_item_handed_in_a_later_run_than_its_refused_parent_stays() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![done("over")]);
    f.run_at(noon()).await.unwrap();
    f.hands_in_order(vec![under("late", "over"), under("lone", "never-handed")]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.slips().await, [stays("late"), stays("lone")]);

    f.hands_in_order(vec![done("over")]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.slips().await, [left("late"), stays("lone")]);
}

/// A kind that does not say it leaves with its parent is written whatever
/// became of the parent.
#[tokio::test]
async fn an_item_that_does_not_leave_is_written_under_a_refused_parent() {
    let f = Fixture::new().await;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![
        done("over"),
        under("a", "over"),
        Step::NextBatch,
        under("b", "over"),
    ]);
    f.run_at(noon()).await.unwrap();
    assert_eq!(f.slips().await, [stays("a"), stays("b")]);
}

/// A run that turns the kind's expiry off (the first sync's data check, here
/// its group path) takes nothing more along under the parents it had refused:
/// not what it wrote before them, nor what the mirror held.
#[tokio::test]
async fn a_kind_whose_expiry_the_run_turned_off_takes_nothing_along() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.source.wrong_group = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![under("a-held", "over"), under("b-held", "slip-c")]);
    f.run_at(noon()).await.unwrap();

    f.hands_in_order(vec![
        under("d-before", "over"),
        Step::NextBatch,
        done("over"),
        under("slip-c", "over"),
    ]);
    f.run_at(noon()).await.unwrap();
    let missed: Option<String> = sqlx::query_scalar(
        "select missed_path from sync.expiry_check where source_id = $1 and kind = 'run'",
    )
    .bind(&f.source.id)
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(missed.is_some(), "the check turned the kind's expiry off");
    assert_eq!(
        f.slips().await,
        [stays("a-held"), stays("b-held"), stays("d-before")],
        "the slip handed with its parent was refused before the verdict"
    );
}

/// A refresh that walks a parent (ADR-0047) refuses as a run does, for the
/// walk's length: what it hands under the parent it refused is not written,
/// and expires where the mirror holds it. Nothing runs after a walk, so an
/// item it does not hand waits for a run.
#[tokio::test]
async fn a_walk_that_refuses_its_parent_refuses_what_it_hands_under_it() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    f.hands_in_order(vec![
        running("on"),
        under("a-held", "over"),
        under("b-not-handed", "over"),
    ]);
    f.run_at(noon()).await.unwrap();

    *f.source.walk.lock().unwrap() = Some(vec![
        done("over"),
        under("a-held", "over"),
        under("c-new", "over"),
        under("d-on", "on"),
    ]);
    f.refresh_at(noon(), "over").await.unwrap();
    assert_eq!(
        f.slips().await,
        [left("a-held"), stays("b-not-handed"), stays("d-on")]
    );
    assert!(!f.written().await.contains(&"over".to_owned()));
}

/// A refresh takes a NUL out before it looks for a parent by what the item says
/// (#3231), as a run does: the slip is written under the run it names.
#[tokio::test]
async fn a_walk_finds_a_parent_whose_key_came_with_a_nul() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands_in_order(vec![running("on")]);
    f.run_at(noon()).await.unwrap();
    *f.source.walk.lock().unwrap() = Some(vec![running("on"), under("a", "o\0n")]);
    f.refresh_at(noon(), "on").await.unwrap();
    assert_eq!(f.slips().await, [stays("a")]);
}

/// Every one of many refused parents is remembered to the run's end: 1,200
/// over three batches, each with an item handed before all of them and one
/// after.
#[tokio::test]
async fn a_run_remembers_every_parent_it_refused() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.do_not_keep_done_runs().await;
    let all = 1_200;
    let mut steps: Vec<Step> = (0..all)
        .map(|n| under(&format!("before-{n}"), &format!("r{n}")))
        .collect();
    steps.push(Step::NextBatch);
    steps.extend((0..all).map(|n| done(&format!("r{n}"))));
    steps.push(Step::NextBatch);
    steps.extend((0..all).map(|n| under(&format!("after-{n}"), &format!("r{n}"))));
    f.hands_in_order(steps);
    let report = f.run_at(noon()).await.unwrap();
    assert_eq!(report.swept, 1_200);
    let slips = f.slips().await;
    assert_eq!(slips.len(), 1_200, "none handed after its parent");
    assert!(
        slips
            .iter()
            .all(|(key, live, expired)| key.starts_with("before-") && !live && *expired)
    );
}

/// What a run stored of the slips' parents, by key: the parent's key, or
/// `None` for a slip that names none.
async fn stored_parents(f: &Fixture) -> Vec<(String, Option<String>)> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "select entity_id, parent_id from sync.item_leaves_with
          where source_id = $1 order by entity_id",
    )
    .bind(&f.source.id)
    .fetch_all(&f.pool)
    .await
    .unwrap();
    let prefix = format!("{}:", f.source.id);
    rows.into_iter()
        .map(|(id, parent)| {
            (
                id.replacen(&prefix, "", 1),
                parent.map(|p| p.replacen(&prefix, "", 1)),
            )
        })
        .collect()
}

/// **The parents are stored, and follow what changes them** (migration
/// `0120`): a slip handed again under another run leaves with that run and
/// not with the one it stood under; one a writer past the engine moved does
/// as well; and a slip that left takes its row along, as deleting the source
/// takes them all.
#[tokio::test]
async fn an_item_moved_to_another_parent_leaves_with_that_one() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("live", "running", None),
    ]);
    f.hands_slips(vec![
        slip("a", "done"),
        slip("b", "live"),
        slip("c", "done"),
        slip("d", " "),
    ]);
    f.run_at(noon()).await.unwrap();
    let under = |key: &str, run: &str| (key.to_owned(), Some(run.to_owned()));
    assert_eq!(
        stored_parents(&f).await,
        [
            under("a", "done"),
            under("b", "live"),
            under("c", "done"),
            ("d".to_owned(), None)
        ]
    );

    f.hands(Vec::new());
    f.hands_slips(vec![slip("a", "live"), slip("b", "done")]);
    sqlx::query("update sync.item set payload = $2 where entity_id = $1")
        .bind(f.id("c"))
        .bind(serde_json::json!({ "run": { "key": "live" } }))
        .execute(&f.pool)
        .await
        .unwrap();
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(
        f.slips().await,
        [stays("a"), left("b"), stays("c"), stays("d")]
    );
    assert_eq!(
        stored_parents(&f).await,
        [
            under("a", "live"),
            under("c", "live"),
            ("d".to_owned(), None)
        ]
    );

    config::delete(&f.pool, &f.source.id, true).await.unwrap();
    assert_eq!(stored_parents(&f).await, []);
}

/// A new version of the adapter that names the parent elsewhere has every
/// item read again: the slip leaves with the parent the new declaration
/// finds, though the slip itself has not changed.
#[tokio::test]
async fn a_changed_declaration_reads_every_parent_again() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.source.slips_under_lanes_only = true;
    f.hands(vec![run("done", "done", Some(noon()))]);
    f.hands_slips(vec![slip("a", "done")]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [stays("a")]);
    assert_eq!(stored_parents(&f).await, [("a".to_owned(), None)]);

    f.source.slips_under_lanes_only = false;
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("a")]);
}

/// **Deleting a source does not wait for a run that holds its items'
/// parents** (migration `0120`): the run's closing cursor update waits on
/// the delete's lock, so a delete that waited back would deadlock with it
/// (#632's shape). It takes the rows nobody holds and returns; the purge
/// after the run takes the rest. The run is a transaction that rewrote one
/// row, as a run that reads a changed item again does.
#[tokio::test]
async fn a_delete_skips_the_parents_a_run_holds_and_the_purge_takes_them() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    f.hands(vec![run("live", "running", None)]);
    f.hands_slips(vec![slip("a", "live"), slip("b", "live")]);
    f.run_at(noon()).await.unwrap();

    let mut held = f.pool.begin().await.unwrap();
    sqlx::query("update sync.item_leaves_with set read_at = read_at where entity_id = $1")
        .bind(f.id("a"))
        .execute(&mut *held)
        .await
        .unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        config::delete(&f.pool, &f.source.id, true),
    )
    .await
    .expect("the delete waited for the run")
    .unwrap();
    assert_eq!(
        stored_parents(&f).await,
        [("a".to_owned(), Some("live".to_owned()))]
    );
    held.commit().await.unwrap();
    config::purge_if_gone(&f.pool, &f.source.id).await.unwrap();
    assert_eq!(stored_parents(&f).await, []);
}

/// An item of a source added again that expires on arrival is none its sweep takes
/// (#3249): nobody is asked about the run beside it, which the source hands as gone.
#[tokio::test]
async fn an_item_never_handed_that_expires_holds_no_run() {
    let f = Fixture::new().await;
    let old = run("old", "done", Some(noon() - Duration::hours(1)));
    let other = run("other", "running", None);
    *f.source.lanes.lock().unwrap() = vec!["north", "south"];
    f.hands(vec![old.clone(), other.clone()]);
    f.run_at(noon()).await.unwrap();
    assert!(config::delete(&f.pool, &f.source.id, false).await.unwrap());
    configure(&f.pool, &f.source.id).await;
    f.hands(vec![other.clone()]);
    f.run_at(noon()).await.unwrap();

    *f.source.lanes.lock().unwrap() = vec!["north"];
    let gone = Run {
        deleted: true,
        ..other
    };
    f.hands(vec![old, gone]);
    let report = f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(
        report.swept, 2,
        "the south lane, and the old run by its age"
    );
    assert!(f.live().await.is_empty(), "{:?}", f.live().await);
}

/// **An overlong parent key does not abort a run whose items leave with their
/// parent** (#3248): `sync.item_leaves_with.parent_id` is btree-indexed, so a
/// multi-kilobyte incompressible key hits PostgreSQL `54000`. Because no parent
/// with an id that long can exist in the mirror either, the engine stores no
/// parent (`null`) for that item, stores the other items' parents as usual, and
/// keeps syncing cleanly on later runs.
#[tokio::test]
async fn an_overlong_parent_key_stores_no_parent_and_does_not_fail_the_run() {
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    let overlong: String = (0..200)
        .map(|_| uuid::Uuid::new_v4().simple().to_string())
        .collect();
    f.hands(vec![
        run("done", "done", Some(noon())),
        run("live", "running", None),
    ]);
    f.hands_slips(vec![
        slip("a", "done"),
        slip("bad", &overlong),
        slip("b", "live"),
    ]);
    f.run_at(noon()).await.unwrap();
    let under = |key: &str, parent: &str| (key.to_owned(), Some(parent.to_owned()));
    assert_eq!(
        stored_parents(&f).await,
        [
            under("a", "done"),
            under("b", "live"),
            ("bad".to_owned(), None),
        ]
    );

    // Later run expires `done` and its slip `a`, while `b` and `bad` stay live.
    f.hands(Vec::new());
    f.hands_slips(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();
    assert_eq!(f.slips().await, [left("a"), stays("b"), stays("bad")]);

    // When `bad` is later updated with a normal parent key, that parent is stored.
    f.hands_slips(vec![slip("bad", "live")]);
    f.run_at(later).await.unwrap();
    assert_eq!(
        stored_parents(&f).await,
        [under("b", "live"), under("bad", "live")]
    );
}

/// **A live item reclassified into an expiring kind is counted by the tombstone
/// hold under its prior live kind** (#3198): both time-based expiry on arrival
/// and `leaves_with_parent` expiry (under a refused parent on arrival, or under
/// a parent already expired in an earlier run). Normal expiry of items that
/// were already of the expiring kind continues to bypass the hold.
#[tokio::test]
async fn live_items_reclassified_into_an_expiring_kind_are_counted_by_the_hold() {
    const LANES: [&str; 20] = [
        "00", "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14",
        "15", "16", "17", "18", "19",
    ];
    let mut f = Fixture::new().await;
    f.source.slips_leave = true;
    *f.source.lanes.lock().unwrap() = LANES.to_vec();
    f.hands(vec![run("gone-run", "done", Some(noon()))]);
    f.run_at(noon()).await.unwrap();

    // Expire `gone-run` in a normal run so it sits tombstoned/expired in the mirror.
    *f.source.lanes.lock().unwrap() = Vec::new();
    f.hands(Vec::new());
    let later = noon() + Duration::days(2);
    f.run_at(later).await.unwrap();

    let live_lanes = async |f: &Fixture| -> i64 {
        sqlx::query_scalar(
            "select count(*) from sync.live_item where source_id = $1 and kind = 'lane'",
        )
        .bind(&f.source.id)
        .fetch_one(&f.pool)
        .await
        .unwrap()
    };
    assert_eq!(live_lanes(&f).await, 20);

    // 1) Time-based expiry on arrival: 15 live lanes handed as expired `run`s.
    f.hands(
        LANES[..15]
            .iter()
            .map(|n| run(&format!("lane-{n}"), "done", Some(noon())))
            .collect(),
    );
    match f.run_at(later).await {
        Err(SyncError::Held(hold)) => {
            assert_eq!(
                (hold.kind.as_str(), hold.tombstones, hold.live),
                ("lane", 15, 20)
            );
        }
        other => panic!("reclassified time-based expiry bypassed the hold: {other:?}"),
    }
    assert_eq!(live_lanes(&f).await, 20);

    // 2) `leaves_with_parent` expiry on arrival under a refused parent.
    f.hands(vec![run("refused-run", "done", Some(noon()))]);
    f.hands_slips(
        LANES[..15]
            .iter()
            .map(|n| slip(&format!("lane-{n}"), "refused-run"))
            .collect(),
    );
    match f.run_at(later).await {
        Err(SyncError::Held(hold)) => {
            assert_eq!(
                (hold.kind.as_str(), hold.tombstones, hold.live),
                ("lane", 15, 20)
            );
        }
        other => panic!("reclassified leaves_with_parent (refused) bypassed the hold: {other:?}"),
    }
    assert_eq!(live_lanes(&f).await, 20);

    // 3) `leaves_with_parent` expiry after batches under an already-gone parent.
    f.hands(Vec::new());
    f.hands_slips(
        LANES[..15]
            .iter()
            .map(|n| slip(&format!("lane-{n}"), "gone-run"))
            .collect(),
    );
    match f.run_at(later).await {
        Err(SyncError::Held(hold)) => {
            assert_eq!(
                (hold.kind.as_str(), hold.tombstones, hold.live),
                ("lane", 15, 20)
            );
        }
        other => panic!("reclassified leaves_with_parent (orphaned) bypassed the hold: {other:?}"),
    }
    assert_eq!(live_lanes(&f).await, 20);

    // Control: normal expiry of 15 items already of kind `run` still bypasses the hold.
    f.hands_slips(Vec::new());
    let runs: Vec<Run> = (0..15)
        .map(|n| run(&format!("normal-{n:02}"), "done", Some(noon())))
        .collect();
    f.hands(runs.clone());
    f.run_at(noon()).await.unwrap();
    f.hands(runs);
    f.run_at(later).await.unwrap();
    assert!(f.live().await.is_empty());
    assert_eq!(live_lanes(&f).await, 20);
}
