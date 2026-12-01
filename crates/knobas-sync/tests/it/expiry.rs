//! Expiry (#2751, ADR-0068): a kind whose adapter declares that its items
//! expire loses an item that has rested in a state longer than the state is
//! kept for, though the source still has it. Judged on arrival and after
//! each run, never held by the tombstone hold, and never of an item that is
//! linked.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use knobas_source::expiry::{Expiry, ExpiryGroup, Keep, Rest};
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, KindInfo, KindPaths, PayloadPath, Sink, Source,
    SourceDescriptor, SourceError, StatePath, StateValue, SyncItem, Tone, WriteOp,
};
use knobas_sync::SyncError;
use knobas_sync::config::{self, AuthKind, InsertConfig};
use sqlx::PgPool;

const NOON: &str = "2026-12-01T12:00:00Z";

fn noon() -> DateTime<Utc> {
    NOON.parse().unwrap()
}

/// One run as the source hands it.
#[derive(Clone)]
struct Run {
    key: String,
    state: &'static str,
    finished: Option<DateTime<Utc>>,
    deleted: bool,
}

fn run(key: &str, state: &'static str, finished: Option<DateTime<Utc>>) -> Run {
    Run {
        key: key.to_owned(),
        state,
        finished,
        deleted: false,
    }
}

/// A source of one kind, `run`, whose done runs are kept a day and failed
/// ones a week, handing what it is told.
#[derive(Clone)]
struct Runs {
    id: String,
    next: Arc<Mutex<Vec<Run>>>,
    /// Declares the finished instant where no record has it.
    wrong_finished: bool,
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
        d.entity_kinds = vec![KindInfo {
            id: "run".into(),
            label: "Run".into(),
            plural: "Runs".into(),
            monogram: "RN".into(),
            full_sync_exhaustive: false,
            refreshes: false,
            title_stays_in_mirror: false,
        }];
        let at = |key: &str| vec![PayloadPath::of([key])];
        d.payload_paths = vec![KindPaths {
            kind: "run".into(),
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
                    at: at("flow"),
                }),
            }),
            ..KindPaths::default()
        }];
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
        for r in &next {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new(&self.id, &r.key),
                kind: "run".to_owned(),
                title: format!("{} {}", r.key, r.state),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({
                    "state": r.state,
                    "finished": r.finished.map(|t| t.to_rfc3339()),
                    "flow": "Load",
                }),
                web_url: None,
                deleted: r.deleted,
            })
            .await?;
        }
        Ok(format!("handed-{}", next.len()))
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Err(SourceError::protocol(format!("no workflow for {entity:?}")))
    }
}

struct Fixture {
    pool: PgPool,
    source: Runs,
}

impl Fixture {
    async fn new() -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("exp-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        config::insert(
            &pool,
            &InsertConfig {
                id: id.clone(),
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
        Self {
            pool,
            source: Runs {
                id,
                next: Arc::new(Mutex::new(Vec::new())),
                wrong_finished: false,
            },
        }
    }

    fn hands(&self, runs: Vec<Run>) {
        *self.source.next.lock().unwrap() = runs;
    }

    fn id(&self, key: &str) -> String {
        format!("{}:{key}", self.source.id)
    }

    /// A run of the engine from the stored cursor, judged at `now`.
    async fn run_at(&self, now: DateTime<Utc>) -> Result<knobas_sync::SyncReport, SyncError> {
        let mut conn = knobas_db::test_util::test_connector()
            .await
            .connect()
            .await
            .unwrap();
        knobas_sync::expiry::at(
            now,
            knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, &self.source),
        )
        .await
    }

    /// Each of the source's items the mirror holds, by key: whether it is
    /// live, and whether it expired.
    async fn held(&self) -> Vec<(String, bool, bool)> {
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "select e.id, e.deleted_at is null, e.expired
               from knobas.entity e join sync.item i on i.entity_id = e.id
              where i.source_id = $1 order by e.id",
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

    async fn live(&self) -> Vec<String> {
        self.held()
            .await
            .into_iter()
            .filter(|(_, live, _)| *live)
            .map(|(key, _, _)| key)
            .collect()
    }

    async fn link(&self, from: &str, to: &str) {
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

/// An expired item the source hands again in a state that is kept is live
/// again; handed again in the state it expired in, it stays expired.
#[tokio::test]
async fn an_expired_item_handed_again_in_a_kept_state_is_live_again() {
    let f = Fixture::new().await;
    f.hands(vec![run("r", "done", Some(noon()))]);
    f.run_at(noon()).await.unwrap();
    f.hands(Vec::new());
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.held().await, [("r".to_owned(), false, true)]);

    f.hands(vec![run("r", "done", Some(noon()))]);
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(
        f.held().await,
        [("r".to_owned(), false, true)],
        "still past its day"
    );

    // Rerun at the source: running again, then failed, which is kept a week.
    f.hands(vec![run("r", "running", None)]);
    f.run_at(noon() + Duration::days(2)).await.unwrap();
    assert_eq!(f.held().await, [("r".to_owned(), true, false)]);
    f.hands(vec![run("r", "failed", Some(noon() + Duration::days(2)))]);
    f.run_at(noon() + Duration::days(3)).await.unwrap();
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
