//! A refresh handed the payload the mirror holds (#2778, ADR-0031 amended
//! 2026-12-04): a source that drops an item the mirror is to keep answers it
//! rebuilt from that payload, its state changed, rather than gone.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use knobas_source::{
    AuthMethod, Capability, ConnectionInfo, Cursor, KindInfo, RefreshAnswer, Sink, Source,
    SourceDescriptor, SourceError, SyncItem, UnderAnswer, WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::refresh::RefreshOutcome;
use serde_json::{Value, json};
use sqlx::PgPool;

/// One refresh as the server was asked it: the entity, and the payload it
/// was handed, if any.
type Asked = (String, Option<Value>);

/// A server that keeps its processes for a while and then drops them: it
/// hands the processes it still has, and a refresh of one it dropped,
/// handed the mirror's payload, answers that payload marked `removed`.
#[derive(Clone)]
struct Server {
    id: String,
    /// The keys it still has, each with its state.
    has: Arc<Mutex<Vec<(&'static str, &'static str)>>>,
    /// What each refresh was handed: the entity and the payload, if any.
    asked: Arc<Mutex<Vec<Asked>>>,
    /// Who it says wrote every process.
    author: Arc<Mutex<Option<String>>>,
    /// Whether it answers a refresh by a walk under the process (ADR-0047).
    walks: Arc<Mutex<bool>>,
}

impl Server {
    fn item(&self, key: &str, payload: Value) -> SyncItem {
        SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, key),
            kind: "process".to_owned(),
            title: format!("Process {key}"),
            body_text: String::new(),
            author: self.author.lock().unwrap().clone(),
            updated_at: None,
            payload,
            web_url: None,
            deleted: false,
        }
    }

    fn held(&self, entity: &str) -> Option<SyncItem> {
        let has = self.has.lock().unwrap().clone();
        has.iter()
            .find(|(key, _)| format!("{}:{key}", self.id) == entity)
            .map(|(key, state)| self.item(key, json!({ "key": key, "state": state })))
    }
}

#[async_trait]
impl Source for Server {
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut d: SourceDescriptor = serde_json::from_value(json!({
            "id": self.id, "adapter_kind": "server", "name": "Server", "capabilities": [],
            "adapter_version": "0.1.0", "auth_methods": ["Pat"], "write_ops": [],
            "entity_kinds": [], "config_schema": { "type": "object", "properties": {} }
        }))
        .unwrap();
        d.capabilities = vec![Capability::Refresh];
        d.entity_kinds = vec![KindInfo {
            id: "process".into(),
            label: "Process".into(),
            plural: "Processes".into(),
            monogram: "PR".into(),
            full_sync_exhaustive: false,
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
        _cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        let has = self.has.lock().unwrap().clone();
        for (key, state) in has {
            sink.item(self.item(key, json!({ "key": key, "state": state })))
                .await?;
        }
        Ok("synced".to_owned())
    }

    /// Asked without a payload: what the server has, or gone.
    async fn refresh(&self, entity: &str) -> Result<RefreshAnswer, SourceError> {
        self.asked.lock().unwrap().push((entity.to_owned(), None));
        Ok(self
            .held(entity)
            .map_or(RefreshAnswer::Gone, RefreshAnswer::Item))
    }

    /// Asked with the mirror's payload: what the server has, or the payload
    /// marked removed.
    async fn refresh_with_payload(
        &self,
        entity: &str,
        payload: &Value,
    ) -> Result<RefreshAnswer, SourceError> {
        self.asked
            .lock()
            .unwrap()
            .push((entity.to_owned(), Some(payload.clone())));
        if *self.walks.lock().unwrap() {
            return Ok(RefreshAnswer::NotOffered);
        }
        if let Some(item) = self.held(entity) {
            return Ok(RefreshAnswer::Item(item));
        }
        let mut kept = payload.clone();
        kept["state"] = json!("removed");
        let key = entity.rsplit_once(':').map_or(entity, |(_, key)| key);
        Ok(RefreshAnswer::Item(self.item(key, kept)))
    }

    /// Every process it has, as a walk under any of them.
    async fn refresh_under(
        &self,
        _entity: &str,
        _cursor: Option<&str>,
    ) -> Result<UnderAnswer, SourceError> {
        let has = self.has.lock().unwrap().clone();
        Ok(UnderAnswer::Walked {
            items: has
                .iter()
                .map(|(key, state)| self.item(key, json!({ "key": key, "state": state })))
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

struct Fixture {
    pool: PgPool,
    server: Server,
}

impl Fixture {
    async fn new() -> Self {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.unwrap();
        let id = format!("rec-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        config::insert(
            &pool,
            &InsertConfig {
                id: id.clone(),
                adapter_kind: "server".into(),
                display_name: "Server".into(),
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
        Self {
            pool,
            server: Server {
                id,
                has: Arc::new(Mutex::new(Vec::new())),
                asked: Arc::new(Mutex::new(Vec::new())),
                author: Arc::new(Mutex::new(None)),
                walks: Arc::new(Mutex::new(false)),
            },
        }
    }

    fn has(&self, processes: Vec<(&'static str, &'static str)>) {
        *self.server.has.lock().unwrap() = processes;
    }

    fn id(&self, key: &str) -> String {
        format!("{}:{key}", self.server.id)
    }

    async fn connection(&self) -> sqlx::PgConnection {
        knobas_db::test_util::test_connector()
            .await
            .connect()
            .await
            .unwrap()
    }

    async fn run(&self) {
        let mut conn = self.connection().await;
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, &self.server)
            .await
            .unwrap();
    }

    async fn refresh(&self, key: &str) -> RefreshOutcome {
        let mut conn = self.connection().await;
        knobas_sync::refresh::refresh_item(&mut conn, &self.server, &self.id(key))
            .await
            .unwrap()
    }

    async fn tombstone(&self, key: &str) {
        sqlx::query("update knobas.entity set deleted_at = now() where id = $1")
            .bind(self.id(key))
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// The mirror's row for `key`: whether it is live, and its payload.
    async fn row(&self, key: &str) -> Option<(bool, Value)> {
        sqlx::query_as(
            "select e.deleted_at is null, i.payload
               from knobas.entity e join sync.item i on i.entity_id = e.id
              where e.id = $1",
        )
        .bind(self.id(key))
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.server.asked.lock().unwrap())
    }
}

/// The server dropped a process the mirror holds: the refresh is handed the
/// payload the sync wrote, and what it answers from it is written, live, so
/// the process stays in every view in its new state.
#[tokio::test]
async fn a_refresh_of_an_item_the_source_dropped_keeps_it_from_the_mirror_s_payload() {
    let f = Fixture::new().await;
    f.has(vec![("p-1", "done"), ("p-2", "running")]);
    f.run().await;

    f.has(vec![("p-2", "running")]);
    assert_eq!(f.refresh("p-1").await, RefreshOutcome::Refreshed);
    assert_eq!(
        f.asked(),
        [(f.id("p-1"), Some(json!({ "key": "p-1", "state": "done" })))],
        "handed the payload the sync wrote"
    );
    assert_eq!(
        f.row("p-1").await,
        Some((true, json!({ "key": "p-1", "state": "removed" })))
    );

    // Asked again, it is handed what the last refresh wrote, which it
    // answers unchanged.
    assert_eq!(f.refresh("p-1").await, RefreshOutcome::Unchanged);
    assert_eq!(
        f.asked(),
        [(
            f.id("p-1"),
            Some(json!({ "key": "p-1", "state": "removed" }))
        )]
    );
}

/// No live item, nothing handed: an id the mirror never held, and one it
/// holds tombstoned, are asked as a plain refresh, so an item the source
/// dropped is not brought back from a tombstone.
#[tokio::test]
async fn an_item_the_mirror_holds_no_live_payload_of_is_refreshed_without_one() {
    let f = Fixture::new().await;
    f.has(vec![("p-1", "done")]);
    f.run().await;
    f.tombstone("p-1").await;
    f.has(Vec::new());

    assert_eq!(f.refresh("p-1").await, RefreshOutcome::Gone);
    assert_eq!(f.refresh("p-9").await, RefreshOutcome::Gone);
    assert_eq!(f.asked(), [(f.id("p-1"), None), (f.id("p-9"), None)]);
    assert_eq!(f.row("p-1").await.map(|(live, _)| live), Some(false));
    assert_eq!(f.row("p-9").await, None);
}

/// **A read outside a run fails where the mirror can't take what it brought**
/// (#3231), and writes nothing: a refresh, a walk under a parent and a direct
/// write. None has a source's row to say it on, and an answer that nothing changed
/// would hide it. The position stays, so the next run meets the item.
#[tokio::test]
async fn a_refresh_a_walk_and_a_direct_write_fail_on_an_item_too_large_to_index() {
    let f = Fixture::new().await;
    f.has(vec![("p-1", "running"), ("p-2", "running")]);
    f.run().await;
    let before = (f.row("p-1").await, f.row("p-2").await);
    let says = format!(
        "{} is too large to index and was not stored. The mirror keeps what it had.",
        f.id("p-1")
    );
    f.has(vec![("p-1", "done"), ("p-2", "done")]);
    // No index takes it: PostgreSQL can't compress it under its limit.
    let author: String = (0..200)
        .map(|_| uuid::Uuid::new_v4().simple().to_string())
        .collect();
    *f.server.author.lock().unwrap() = Some(author);

    let mut conn = f.connection().await;
    let refreshed = knobas_sync::refresh::refresh_item(&mut conn, &f.server, &f.id("p-1")).await;
    *f.server.walks.lock().unwrap() = true;
    let walked = knobas_sync::refresh::refresh_item(&mut conn, &f.server, &f.id("p-1")).await;
    let item = f
        .server
        .item("p-1", json!({ "key": "p-1", "state": "done" }));
    let written = knobas_sync::refresh::write_direct(&mut conn, &f.server, item).await;
    for (what, error) in [
        ("a refresh", refreshed.unwrap_err()),
        ("a direct write", written.unwrap_err()),
    ] {
        let knobas_sync::SyncError::Source(SourceError::Sink(why)) = error else {
            panic!("{what}: {error:?}");
        };
        assert_eq!(why, says, "{what}");
    }
    let walked = walked.unwrap_err().to_string();
    assert!(
        walked.contains("was not stored, nor were 1 more."),
        "{walked}"
    );
    assert_eq!((f.row("p-1").await, f.row("p-2").await), before);
    let cursor: Option<String> =
        sqlx::query_scalar("select cursor from knobas.source_config where id = $1")
            .bind(&f.server.id)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(cursor.as_deref(), Some("synced"));
}

/// The kind's kept counts (#2828) follow what the engine writes: a run that
/// changed the mirror counts the kind again, and a refresh moves its item
/// from the values it held to the ones it holds, each in its own
/// transaction, so a read after either answers the mirror as it is.
#[tokio::test]
async fn a_run_and_a_refresh_move_the_kind_s_kept_counts() {
    let f = Fixture::new().await;
    let by = vec![vec!["state".to_owned()]];
    let counts = || async {
        let mut counts: Vec<(String, u64)> =
            knobas_sync::kind_count::read(&f.pool, &[f.server.id.as_str()], "process", &by)
                .await
                .unwrap()
                .into_iter()
                .map(|row| {
                    let state = row.vals[0].as_ref().and_then(Value::as_str).unwrap_or("");
                    (state.to_owned(), row.items)
                })
                .collect();
        counts.sort();
        counts
    };
    let at = |pairs: &[(&str, u64)]| -> Vec<(String, u64)> {
        pairs.iter().map(|(s, n)| ((*s).to_owned(), *n)).collect()
    };
    f.has(vec![
        ("p-1", "running"),
        ("p-2", "waiting"),
        ("p-3", "waiting"),
    ]);
    f.run().await;
    assert_eq!(
        counts().await,
        at(&[("running", 1), ("waiting", 2)]),
        "the first read counts"
    );

    f.has(vec![
        ("p-1", "waiting"),
        ("p-2", "waiting"),
        ("p-3", "failed"),
    ]);
    f.run().await;
    assert_eq!(
        counts().await,
        at(&[("failed", 1), ("waiting", 2)]),
        "a run that changed the mirror counted again"
    );

    f.has(vec![("p-3", "running")]);
    assert_eq!(f.refresh("p-3").await, RefreshOutcome::Refreshed);
    assert_eq!(
        counts().await,
        at(&[("running", 1), ("waiting", 2)]),
        "a refresh moved its item"
    );
    // Dropped by the server, kept from the mirror's payload as `removed`.
    assert_eq!(f.refresh("p-1").await, RefreshOutcome::Refreshed);
    assert_eq!(
        counts().await,
        at(&[("removed", 1), ("running", 1), ("waiting", 1)])
    );
    // Unchanged, nothing moves.
    assert_eq!(f.refresh("p-1").await, RefreshOutcome::Unchanged);
    assert_eq!(
        counts().await,
        at(&[("removed", 1), ("running", 1), ("waiting", 1)])
    );
}
