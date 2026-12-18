//! The backfill: a deliberate cursor-less run whose purpose is re-fetching
//! unchanged items after the *fetched payload* widened (CONTEXT.md, and issue
//! #32's third part).
//!
//! Why it needs an entry point of its own, and is not just "clear the cursor
//! and let the scheduler run":
//!
//! 1. **An incremental run cannot repair the mirror.** It re-fetches only what
//!    *changed upstream*, and a payload widening changes nothing upstream. An
//!    issue nobody has touched since keeps whatever the narrow query stored,
//!    for ever. That is the first test here, and it is the whole reason #32
//!    has a third part at all.
//! 2. **A cursor-less run sweeps, and a backfill must not.** The engine
//!    tombstones every row of an exhaustive kind that a `cursor: None` run did
//!    not return (ADR-0003), which is right for a source's *first* sync and
//!    wrong for a backfill: an operator asking for a wider payload is not
//!    asking to reconcile deletions, and the two failure modes are not
//!    comparable. A source whose credential has quietly narrowed answers with
//!    a smaller corpus and no error at all -- there is nothing for an error
//!    classification to catch -- so a sweeping backfill tombstones every issue
//!    the credential can no longer see. A stale row is the cheap error; a
//!    tombstoned corpus is not, and it is the *same* trade the engine already
//!    makes for a full sync that emitted nothing.
//!
//! So a backfill hands the adapter `None` and takes the sweep away. It still
//! writes the position the run came back with, so the next scheduled run is
//! incremental again.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use knobas_source::{
    Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, WriteOp,
};
use sqlx::PgPool;

/// The Jira shape, reduced to what this file is about.
///
/// A full run (`cursor: None`) emits the whole corpus; an incremental run
/// emits only the keys currently marked as changed. Every item carries
/// `payload_version`, which stands in for "how wide the `fields=` list was
/// when this record was fetched" -- widening it is a change to the *query*,
/// invisible to the source's own notion of what has been touched.
struct Widening {
    id: String,
    corpus: Arc<Mutex<Vec<&'static str>>>,
    changed: Arc<Mutex<Vec<&'static str>>>,
    payload_version: Arc<Mutex<u32>>,
    /// Every cursor the adapter was handed, in order.
    seen: Arc<Mutex<Vec<Option<Cursor>>>>,
}

#[async_trait]
impl Source for Widening {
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
            adapter_kind: "widening".into(),
            name: "Widening".into(),
            capabilities: Vec::<Capability>::new(),
            adapter_version: "0.1.0".into(),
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
            // Jira's `ticket` declares `true`, which is exactly what makes a
            // cursor-less run over this source a sweeping one.
            entity_kinds: vec![KindInfo {
                id: "ticket".into(),
                label: "Ticket".into(),
                plural: "Tickets".into(),
                monogram: "WI".into(),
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

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.seen.lock().unwrap().push(cursor.clone());
        let version = *self.payload_version.lock().unwrap();
        let keys: Vec<&'static str> = if cursor.is_none() {
            self.corpus.lock().unwrap().clone()
        } else {
            let corpus = self.corpus.lock().unwrap().clone();
            self.changed
                .lock()
                .unwrap()
                .iter()
                .filter(|k| corpus.contains(k))
                .copied()
                .collect()
        };
        for key in &keys {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new(&self.id, key),
                kind: "ticket".into(),
                title: format!("{key} title"),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({ "key": key, "payload_version": version }),
                web_url: None,
                deleted: false,
            })
            .await?;
        }
        if keys.is_empty() {
            return Ok(cursor.unwrap_or_default());
        }
        Ok(format!(
            r#"{{"v":1,"n":{}}}"#,
            self.seen.lock().unwrap().len()
        ))
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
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

struct Handles {
    corpus: Arc<Mutex<Vec<&'static str>>>,
    changed: Arc<Mutex<Vec<&'static str>>>,
    payload_version: Arc<Mutex<u32>>,
    seen: Arc<Mutex<Vec<Option<Cursor>>>>,
}

fn source(id: &str, corpus: &[&'static str]) -> (Widening, Handles) {
    let h = Handles {
        corpus: Arc::new(Mutex::new(corpus.to_vec())),
        changed: Arc::new(Mutex::new(Vec::new())),
        payload_version: Arc::new(Mutex::new(1)),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    (
        Widening {
            id: id.to_owned(),
            corpus: Arc::clone(&h.corpus),
            changed: Arc::clone(&h.changed),
            payload_version: Arc::clone(&h.payload_version),
            seen: Arc::clone(&h.seen),
        },
        h,
    )
}

async fn pool() -> PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    pool
}

/// A connection of this run's own -- interfaces §10.6(c), the same requirement
/// `run_from_stored_cursor` carries.
async fn dedicated() -> sqlx::PgConnection {
    knobas_db::test_util::test_connector()
        .await
        .connect()
        .await
        .expect("a connection outside every pool")
}

fn unique() -> String {
    format!("bkf-{}", uuid::Uuid::new_v4().simple())
}

async fn configure(pool: &PgPool, id: &str) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind)
         values ($1, 'widening', 'Widening', '', 'none')",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

/// What the mirror is holding for one entity, which is the thing a payload
/// widening is about.
async fn stored_version(pool: &PgPool, entity_id: &str) -> Option<u64> {
    let (payload,): (serde_json::Value,) =
        sqlx::query_as("select payload from sync.item where entity_id = $1")
            .bind(entity_id)
            .fetch_one(pool)
            .await
            .unwrap();
    payload["payload_version"].as_u64()
}

/// **M2 exit criterion 6, and #32's "done when": an untouched issue carries
/// the widened payload after the backfill.**
///
/// The three-run shape is the point, and no shorter sequence can show it. The
/// middle run is the control: it proves the scheduled path *cannot* repair the
/// mirror, so the backfill is not merely a faster way of doing what would have
/// happened anyway. Drop it and the test still passes with `run_backfill`
/// aliased to `run_from_stored_cursor`.
#[tokio::test]
async fn a_backfill_rewrites_the_payload_of_an_item_nobody_touched() {
    let pool = pool().await;
    let id = unique();
    configure(&pool, &id).await;
    let (src, h) = source(&id, &["A-1", "A-2", "A-3"]);

    // 1. The mirror is filled by the narrow query.
    let mut conn = dedicated().await;
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, &src)
        .await
        .unwrap();
    for key in ["A-1", "A-2", "A-3"] {
        assert_eq!(stored_version(&pool, &format!("{id}:{key}")).await, Some(1));
    }

    // 2. The query widens, and one issue happens to be edited upstream. The
    //    scheduled run brings back that issue and nothing else.
    *h.payload_version.lock().unwrap() = 2;
    *h.changed.lock().unwrap() = vec!["A-2"];
    let incremental = knobas_sync::run_from_stored_cursor(&mut conn, &pool, &src)
        .await
        .unwrap();
    assert_eq!(incremental.upserted, 1);
    assert_eq!(stored_version(&pool, &format!("{id}:A-2")).await, Some(2));
    assert_eq!(
        stored_version(&pool, &format!("{id}:A-1")).await,
        Some(1),
        "an untouched item keeps the narrow payload -- this is the defect #32 exists to fix, \
         and it is not repaired by waiting"
    );
    assert_eq!(stored_version(&pool, &format!("{id}:A-3")).await, Some(1));

    // 3. The backfill.
    let backfill = knobas_sync::run_backfill(&mut conn, &pool, &src)
        .await
        .unwrap();
    assert_eq!(backfill.upserted, 3, "the whole corpus is re-fetched");
    for key in ["A-1", "A-2", "A-3"] {
        assert_eq!(
            stored_version(&pool, &format!("{id}:{key}")).await,
            Some(2),
            "{key} still carries the narrow payload after the backfill"
        );
    }

    // It is a cursor-less run *at the adapter*, and only the third one is.
    let seen = h.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    assert!(
        seen[0].is_none(),
        "the first sync has no position to resume"
    );
    assert!(
        seen[1].is_some(),
        "the middle run must resume, or it is not the control it claims to be"
    );
    assert!(
        seen[2].is_none(),
        "a backfill hands the adapter no position, whatever is stored: {seen:?}"
    );
}

/// An integration server's shape (#2821): its position follows every
/// process that has not ended. A walk from the top lists only what the
/// server still holds, so a process that ended and was let go between two
/// runs is listed by no walk, and only the position knows it was running.
///
/// The position is the keys it follows, comma-separated. A run from it
/// hands each followed process as it stands now (`ended` where the server
/// no longer holds it) and each new one; [`Source::sync_anew`] hands what
/// the walk from the top lists and then each followed one the walk missed.
struct Following {
    id: String,
    /// What the server holds now, with each one's state.
    held: Arc<Mutex<Vec<(&'static str, &'static str)>>>,
    /// Every position `sync_anew` was handed, in order.
    anew: Arc<Mutex<Vec<Cursor>>>,
    /// Every position `sync` was handed, in order.
    seen: Arc<Mutex<Vec<Option<Cursor>>>>,
}

impl Following {
    async fn hand(
        &self,
        sink: &mut (dyn Sink + Send),
        key: &str,
        state: &str,
    ) -> Result<(), SourceError> {
        sink.item(SyncItem {
            entity: knobas_core::entity::EntityRef::new(&self.id, key),
            kind: "process".into(),
            title: format!("{key} title"),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({ "key": key, "state": state }),
            web_url: None,
            deleted: false,
        })
        .await
    }

    /// The position after a walk: what is still running.
    fn position(&self) -> Cursor {
        let held = self.held.lock().unwrap().clone();
        held.iter()
            .filter(|(_, state)| *state == "running")
            .map(|(key, _)| *key)
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The walk from the top: what the server holds now.
    async fn walk(&self, sink: &mut (dyn Sink + Send)) -> Result<Vec<&'static str>, SourceError> {
        let held = self.held.lock().unwrap().clone();
        for (key, state) in &held {
            self.hand(sink, key, state).await?;
        }
        Ok(held.iter().map(|(key, _)| *key).collect())
    }
}

#[async_trait]
impl Source for Following {
    fn descriptor(&self) -> SourceDescriptor {
        let mut descriptor = Widening {
            id: self.id.clone(),
            corpus: Arc::default(),
            changed: Arc::default(),
            payload_version: Arc::default(),
            seen: Arc::default(),
        }
        .descriptor();
        // Exhaustive, so a backfill that swept would tombstone the ended
        // process the walk no longer lists: the sweep is what stays off.
        descriptor.entity_kinds[0].id = "process".into();
        descriptor
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.seen.lock().unwrap().push(cursor.clone());
        match cursor {
            None => {
                self.walk(sink).await?;
            }
            Some(followed) => {
                let held = self.held.lock().unwrap().clone();
                for key in followed.split(',').filter(|k| !k.is_empty()) {
                    match held.iter().find(|(k, _)| *k == key) {
                        Some((_, state)) => self.hand(sink, key, state).await?,
                        None => self.hand(sink, key, "ended").await?,
                    }
                }
            }
        }
        Ok(self.position())
    }

    async fn sync_anew(
        &self,
        discarded: Cursor,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        self.anew.lock().unwrap().push(discarded.clone());
        let listed = self.walk(sink).await?;
        for key in discarded.split(',').filter(|k| !k.is_empty()) {
            if !listed.contains(&key) {
                self.hand(sink, key, "ended").await?;
            }
        }
        Ok(self.position())
    }

    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }

    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }
}

fn following(id: &str, held: &[(&'static str, &'static str)]) -> Following {
    Following {
        id: id.to_owned(),
        held: Arc::new(Mutex::new(held.to_vec())),
        anew: Arc::default(),
        seen: Arc::default(),
    }
}

/// The state the mirror holds for one entity, and whether it is live.
async fn stored_state(pool: &PgPool, entity_id: &str) -> (Option<String>, bool) {
    let (payload, deleted): (serde_json::Value, bool) = sqlx::query_as(
        "select i.payload, e.deleted_at is not null
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.entity_id = $1",
    )
    .bind(entity_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (payload["state"].as_str().map(str::to_owned), deleted)
}

/// **#2821**: a backfill hands the adapter the position it discards, so a
/// process the old position followed, which ended and which the walk from
/// the top no longer lists, is brought to rest in the mirror. Without it
/// the mirror keeps it `running` for good: the backfill does not sweep, and
/// the position the next run resumes from no longer follows it.
#[tokio::test]
async fn a_backfill_hands_the_adapter_the_position_it_discards() {
    let pool = pool().await;
    let id = unique();
    configure(&pool, &id).await;
    let src = following(&id, &[("P-1", "running"), ("P-2", "running")]);

    let mut conn = dedicated().await;
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, &src)
        .await
        .unwrap();
    assert_eq!(
        stored_state(&pool, &format!("{id}:P-1")).await,
        (Some("running".into()), false)
    );

    // P-1 ends and the server lets it go before the backfill.
    *src.held.lock().unwrap() = vec![("P-2", "running"), ("P-3", "running")];
    knobas_sync::run_backfill(&mut conn, &pool, &src)
        .await
        .unwrap();

    assert_eq!(
        src.anew.lock().unwrap().clone(),
        vec!["P-1,P-2".to_owned()],
        "the backfill hands the adapter the stored position it does not resume from"
    );
    assert_eq!(
        stored_state(&pool, &format!("{id}:P-1")).await,
        (Some("ended".into()), false),
        "the process the old position followed comes to rest, live: no sweep"
    );
    assert_eq!(
        stored_state(&pool, &format!("{id}:P-3")).await,
        (Some("running".into()), false)
    );
    // The walk from the top is the run's: no `sync` was asked from a position.
    assert_eq!(src.seen.lock().unwrap().clone(), vec![None]);

    // The position it came back with is stored: the next run resumes there.
    knobas_sync::run_from_stored_cursor(&mut conn, &pool, &src)
        .await
        .unwrap();
    assert_eq!(
        src.seen.lock().unwrap().last().cloned().flatten(),
        Some("P-2,P-3".to_owned())
    );
}

/// A backfill of a source that has stored no position yet has nothing to
/// hand: it asks `sync(None)`, as before #2821.
#[tokio::test]
async fn a_backfill_with_no_stored_position_asks_the_walk_from_the_top() {
    let pool = pool().await;
    let id = unique();
    configure(&pool, &id).await;
    let src = following(&id, &[("P-1", "running")]);

    let mut conn = dedicated().await;
    knobas_sync::run_backfill(&mut conn, &pool, &src)
        .await
        .unwrap();
    assert!(src.anew.lock().unwrap().is_empty());
    assert_eq!(src.seen.lock().unwrap().clone(), vec![None]);
}
