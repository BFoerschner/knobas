//! The inbox as the interface sees it: what it offers, what it records, and
//! **an action completing through the queue to a source** (issue #45).
//!
//! # Why the end-to-end test is here and not in a store battery
//!
//! M2 exit criterion 2 is *"inbox populated and actionable end-to-end"*, and
//! #45 is explicit that a test showing items appearing does not discharge it
//! without an action completing through the queue to a source. That join --
//! derivation, the offered op, `WriteOp`, the write queue, `Source::write` --
//! exists in no other file: `knobas-core/tests/it/inbox.rs` stops at the
//! derivation and `knobas-sync/tests/it/write_queue.rs` starts at a submitted
//! write. Both can be green while the join between them is broken, which is
//! the argument `tests/it/adapter_to_mirror.rs` makes for its own seam.
//!
//! **The dispatcher is a fake `Source`** that records what it was asked to do,
//! so the assertion is on the op the adapter received rather than on a row
//! this test wrote.
//!
//! # Why every test gets a database of its own
//!
//! The derivation is a pass over the whole mirror, so the file's shared
//! database would put every other test's fixtures in this one's stream. The
//! same reasoning `knobas-core/tests/it/inbox.rs` records. `scratch_database`
//! hands back a `Connector`, which is also what the flush loop's
//! `RunConnections` needs, so the end-to-end test runs entirely inside its own
//! database too.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, TimeZone, Utc};
use knobas_app::commands::entity::{
    complete_inbox_item_inner, inbox_count_inner, inbox_items_inner,
};
use knobas_app::inbox::InboxEntry;
use knobas_core::inbox::Shelf;
use knobas_secrets::{MemoryStore, Secret, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, SchedulerDeps, SyncEvents};
use sqlx::PgPool;

const ME: &str = "mara.lindqvist";
const THEM: &str = "jonas.becker";

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 29, 12, 0, 0).unwrap()
}

// -- a source that records what it was asked to write -----------------------

/// A `Source` whose only job is to say what it received.
struct Recording {
    id: String,
    kind: String,
    ops: Arc<Mutex<Vec<WriteOp>>>,
    write_ops: Vec<String>,
}

#[async_trait]
impl Source for Recording {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        descriptor(&self.id, &self.kind, &self.write_ops)
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo {
            account: None,
            server_version: None,
            secret_expires_at: None,
            detail: None,
            discovered: std::collections::BTreeMap::new(),
        })
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        _sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        Ok(cursor.unwrap_or_default())
    }

    async fn write(&self, op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        self.ops.lock().unwrap().push(op);
        Ok(knobas_source::WriteReceipt::none())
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

fn descriptor(id: &str, kind: &str, write_ops: &[String]) -> SourceDescriptor {
    SourceDescriptor {
        id: id.to_owned(),
        adapter_kind: kind.to_owned(),
        name: kind.to_owned(),
        capabilities: Vec::new(),
        adapter_version: "0".to_owned(),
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
        held_shape: None,
        direct_actions: Vec::new(),
        compares_read: Vec::new(),
        credential_spelling: None,
        undeclared_reasons: Default::default(),
        code_pages: None,
        by_hand_by_default: false,
        search_aliases: Vec::new(),
        passwords: None,
        write_ops: write_ops.to_vec(),
        entity_kinds: vec![KindInfo {
            id: "pr".to_owned(),
            label: "Pull request".to_owned(),
            plural: "Pull requests".to_owned(),
            monogram: "PR".to_owned(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        }],
        config_schema: serde_json::json!({"type": "object", "properties": {}}),
        // Where this stand-in keeps what the inbox reads (#277). Gitea's
        // spellings, because the fixtures below are Gitea-shaped pull
        // requests: an inbox rule reads through the declaration now, so a
        // source that declares nothing produces no review requests and no
        // assignments -- which is what
        // `a_source_that_declares_no_paths_produces_no_assignments_and_no_review_requests`
        // asserts in `knobas-core/tests/it/inbox.rs`.
        payload_paths: vec![
            knobas_source::KindPaths {
                kind: "pr".to_owned(),
                reviewers: vec![knobas_source::ListPath {
                    at: knobas_source::PayloadPath::of(["requested_reviewers"]),
                    entry: knobas_source::PayloadPath::of(["login"]),
                }],
                ..knobas_source::KindPaths::default()
            },
            knobas_source::KindPaths {
                // A page's mentions where Confluence keeps them (#2683): the
                // accounts its body and comments name, beside the record.
                kind: "page".to_owned(),
                mentions: vec![knobas_source::ListPath {
                    at: knobas_source::PayloadPath::of(["mentions"]),
                    entry: knobas_source::PayloadPath::default(),
                }],
                ..knobas_source::KindPaths::default()
            },
        ],
    }
}

/// Three adapter kinds with different write ops, so "an op the source does not
/// declare is not offered" is a statement about real descriptors rather than
/// about one flag.
///
/// `wiki` declares **none**, which is the shape `knobas-source-confluence` is
/// at (#287: its `Comment` op arrives with #286). It is here so the
/// read-only-source case is witnessed by a descriptor rather than assumed.
struct Registry {
    ops: Arc<Mutex<Vec<WriteOp>>>,
}

const FORGE_OPS: &[&str] = &["approve", "comment", "create_pull_request"];
const TRACKER_OPS: &[&str] = &["comment", "transition"];
/// A read-only source: the Confluence adapter's shape until #286.
const WIKI_OPS: &[&str] = &[];

fn ops_of(kind: &str) -> Vec<String> {
    match kind {
        "forge" => FORGE_OPS,
        "wiki" => WIKI_OPS,
        _ => TRACKER_OPS,
    }
    .iter()
    .map(|op| (*op).to_owned())
    .collect()
}

impl AdapterRegistry for Registry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        ["forge", "tracker", "wiki"]
            .into_iter()
            .map(|kind| descriptor(kind, kind, &ops_of(kind)))
            .collect()
    }

    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        let kind = instance.config["adapter_kind"]
            .as_str()
            .unwrap_or("forge")
            .to_owned();
        Ok(Box::new(Recording {
            write_ops: ops_of(&kind),
            id: instance.id,
            kind,
            ops: Arc::clone(&self.ops),
        }))
    }
}

/// A newtype, because the orphan rule forbids implementing `knobas-sync`'s
/// trait for `knobas-db`'s connector from a test binary that owns neither.
struct Connections(knobas_db::embedded::Connector);

#[async_trait]
impl RunConnections for Connections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

#[derive(Default)]
struct Silent;

impl SyncEvents for Silent {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, _row: knobas_core::activity::ActivityRow) {}
}

struct Harness {
    deps: SchedulerDeps,
    registry: Arc<Registry>,
    ops: Arc<Mutex<Vec<WriteOp>>>,
}

impl Harness {
    fn pool(&self) -> &PgPool {
        &self.deps.pool
    }

    /// The stream, with each entry's offered actions.
    async fn stream(&self) -> Vec<InboxEntry> {
        inbox_items_inner(self.pool(), self.registry.as_ref(), now(), Shelf::Stream)
            .await
            .expect("the inbox reads")
    }

    async fn entry(&self, key: &str) -> InboxEntry {
        self.stream()
            .await
            .into_iter()
            .find(|entry| entry.item.key == key)
            .unwrap_or_else(|| panic!("no inbox item {key:?}"))
    }

    /// Every activity line, oldest first.
    async fn activity(&self) -> Vec<knobas_core::activity::ActivityRow> {
        let mut rows = knobas_core::activity::recent(self.pool(), 100, None)
            .await
            .unwrap();
        rows.reverse();
        rows
    }

    /// A configured source whose adapter is the recorder.
    async fn source(&self, id: &str, kind: &str, username: &str) {
        config::insert(
            self.pool(),
            &InsertConfig {
                id: id.to_owned(),
                adapter_kind: kind.to_owned(),
                display_name: id.to_owned(),
                base_url: String::new(),
                auth_kind: AuthKind::Method(AuthMethod::Pat),
                config: serde_json::json!({ "username": username, "adapter_kind": kind }),
                sync_interval_secs: 300,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .expect("the source row is written");
    }

    /// One live mirror item.
    async fn item(
        &self,
        source: &str,
        kind: &str,
        key: &str,
        author: &str,
        body: &str,
        payload: serde_json::Value,
    ) -> String {
        let id = format!("{source}:{key}");
        sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
            .bind(&id)
            .bind(kind)
            .bind(key)
            .execute(self.pool())
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item
                 (entity_id, source_id, kind, title, body_text, author, item_updated_at, payload)
             values ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(&id)
        .bind(source)
        .bind(kind)
        .bind(key)
        .bind(body)
        .bind(author)
        .bind(now() - Duration::days(1))
        .bind(payload)
        .execute(self.pool())
        .await
        .unwrap();
        id
    }

    /// A pull request asking `ME` for a review.
    async fn review_request(&self, source: &str, key: &str) -> String {
        self.item(
            source,
            "pr",
            key,
            THEM,
            "",
            serde_json::json!({
                "state": "open",
                "requested_reviewers": [{ "login": ME }],
            }),
        )
        .await
    }
}

async fn harness() -> Harness {
    let connector = knobas_db::test_util::scratch_database("inbox-ipc").await;
    let pool = connector.pool(4).await.expect("a pool onto the scratch db");

    let secrets = MemoryStore::new();
    for id in ["forge", "tracker", "wiki"] {
        secrets
            .put(
                &knobas_secrets::KeychainAccount::source(id),
                &Secret::just(AuthMethod::Pat, "tok"),
            )
            .unwrap();
    }

    let ops = Arc::new(Mutex::new(Vec::new()));
    let registry = Arc::new(Registry {
        ops: Arc::clone(&ops),
    });
    Harness {
        deps: SchedulerDeps {
            pool,
            connections: Arc::new(Connections(connector)),
            registry: Arc::clone(&registry) as Arc<dyn AdapterRegistry>,
            secrets: Arc::new(secrets),
            events: Arc::new(Silent) as Arc<dyn SyncEvents>,
            timing: knobas_sync::scheduler::SchedulerTiming::default(),
            quit: knobas_sync::scheduler::Quit::default(),
        },
        registry,
        ops,
    }
}

// -- an action, all the way to a source -------------------------------------

/// **M2 exit criterion 2.** The action an inbox item offers, submitted through
/// the write queue, reaches `Source::write` -- and the activity stream records
/// it.
///
/// The op is taken from the *entry* rather than written out, so a change that
/// made the inbox offer something else would be caught here as well as in the
/// unit test: this asserts that what the interface offers is what the adapter
/// receives.
#[tokio::test]
async fn the_action_an_item_offers_reaches_the_source_and_is_recorded() {
    let h = harness().await;
    h.source("forge", "forge", ME).await;
    let pr = h.review_request("forge", "acme/payouts#144").await;

    let entry = h.entry(&format!("review_request:{pr}")).await;
    let offered = entry.actions.first().expect("an offered action");
    assert_eq!(offered, "approve");

    // The inbox composes the op from what it offered and the item it is on;
    // `knobas_sync::write_queue` is the only thing that calls `Source::write`.
    knobas_sync::write_queue::submit(
        &h.deps,
        &entry.item.source_id,
        WriteOp::Approve {
            entity: entry.item.entity_id.clone().expect("a pull request"),
            body: String::new(),
        },
    )
    .await
    .expect("the write queues and flushes");

    let received = h.ops.lock().unwrap().clone();
    assert!(
        matches!(received.as_slice(), [WriteOp::Approve { entity, .. }] if entity == &pr),
        "the source received exactly the approval the inbox offered: {received:?}"
    );

    let verbs: Vec<String> = h.activity().await.into_iter().map(|r| r.verb).collect();
    assert!(
        verbs.contains(&"sent".to_owned()),
        "the queue records what it delivered: {verbs:?}"
    );
}

// -- what an answer records -------------------------------------------------

/// An answer to an item that is no longer derived is refused, and **nothing is
/// written**: the key arrives from a webview holding a list, and a durable row
/// plus an activity line about work that has since been resolved at the source
/// would be a record of something that never happened.
#[tokio::test]
async fn answering_an_item_that_is_no_longer_there_is_refused_and_records_nothing() {
    let h = harness().await;
    h.source("forge", "forge", ME).await;

    let error = complete_inbox_item_inner(
        h.pool(),
        h.registry.as_ref(),
        now(),
        "review_request:forge:acme/gone#1",
    )
    .await
    .expect_err("no such item");
    assert_eq!(error.code, knobas_app::IpcErrorCode::NotFound);
    assert!(error.message.contains("acme/gone#1"), "{}", error.message);
    assert!(
        h.activity().await.is_empty(),
        "nothing happened, so nothing is logged"
    );
}

/// Every candidate op a category names is one the SPI actually defines.
///
/// A typo would be an action silently never offered by any source, which
/// nothing else in the tree would catch: `Category::candidate_ops` returns
/// plain strings — deliberately, because `knobas-source` depends on
/// `knobas-core` and not the reverse — so no compiler checks them.
///
/// **In this file rather than beside the table**, and that is the choke-point
/// guard's doing rather than a preference: `knobas_sync`'s
/// `write_choke_point.rs` fails any production file under `crates/*/src/` that
/// so much as *names* `WriteOp` without implementing the trait, and it counts
/// a `#[cfg(test)]` module. `knobas_app::inbox` names ops as identifiers and
/// nothing else, which is exactly the property that guard exists to keep true,
/// so the pin belongs in `tests/` where the scan does not reach.
#[test]
fn every_candidate_op_is_one_the_spi_defines() {
    let known = [
        WriteOp::Comment {
            entity: String::new(),
            body: String::new(),
        },
        WriteOp::Transition {
            entity: String::new(),
            status: String::new(),
        },
        WriteOp::Approve {
            entity: String::new(),
            body: String::new(),
        },
        WriteOp::RerunBuild {
            entity: String::new(),
        },
        WriteOp::TriggerBuild {
            entity: String::new(),
        },
        WriteOp::CreateBranch {
            entity: String::new(),
            name: String::new(),
            from_ref: String::new(),
        },
        WriteOp::CreatePullRequest {
            entity: String::new(),
            title: String::new(),
            body: String::new(),
            head: String::new(),
            base: String::new(),
        },
        WriteOp::CreateTicket {
            entity: String::new(),
            title: String::new(),
            body: String::new(),
            ticket_type: String::new(),
        },
    ];
    let identifiers: Vec<&str> = known.iter().map(WriteOp::identifier).collect();
    for category in knobas_core::inbox::Category::ALL {
        for op in category.candidate_ops() {
            assert!(
                identifiers.contains(op),
                "{category} asks for {op:?}, which no WriteOp identifies as"
            );
        }
    }
}

// -- the alert, acked and recovered, through the seam (#446) -----------------

/// The estate an alert is about: an asset, a monitor watching it, and a
/// context holding the asset.
///
/// Written by hand except for the link's **relation**, which is
/// `knobas_app::assets::MONITORED_BY` -- the constant the estate's own writer
/// uses. That is what makes this a test of the wiring rather than of a string:
/// rename the relation on either side and this fixture stops producing an
/// inbox item.
struct Estate {
    asset: String,
    monitor: String,
}

impl Harness {
    async fn estate(&self, opened_at: DateTime<Utc>) -> Estate {
        let asset = "asset:hel1".to_owned();
        let monitor = "kuma:7".to_owned();
        for (id, kind, title) in [
            (asset.as_str(), "asset", "hel1"),
            (monitor.as_str(), "monitor", "jira (tunnel)"),
            ("ctx:payouts", "ctx", "payouts"),
        ] {
            sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
                .bind(id)
                .bind(kind)
                .bind(title)
                .execute(self.pool())
                .await
                .unwrap();
        }
        sqlx::query("insert into knobas.asset (id, type_id, name) values ($1,'vm','hel1')")
            .bind(&asset)
            .execute(self.pool())
            .await
            .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, payload)
             values ($1,'kuma','monitor','jira (tunnel)','{}'::jsonb)",
        )
        .bind(&monitor)
        .execute(self.pool())
        .await
        .unwrap();
        sqlx::query(
            "insert into knobas.context (id, kind, title) values ('ctx:payouts','adhoc','payouts')",
        )
        .execute(self.pool())
        .await
        .unwrap();
        for (from, to, relation) in [
            ("ctx:payouts", asset.as_str(), "related"),
            (
                monitor.as_str(),
                asset.as_str(),
                knobas_app::assets::MONITORED_BY,
            ),
        ] {
            sqlx::query(
                "insert into knobas.link
                     (from_id, to_id, relation, origin, created_by, confirmed_at)
                 values ($1,$2,$3,'manual','user',now())",
            )
            .bind(from)
            .bind(to)
            .bind(relation)
            .execute(self.pool())
            .await
            .unwrap();
        }
        sqlx::query(
            "insert into knobas.monitor_alert (entity_id, state, opened_at)
             values ($1,'down',$2)",
        )
        .bind(&monitor)
        .bind(opened_at)
        .execute(self.pool())
        .await
        .unwrap();
        Estate { asset, monitor }
    }

    /// The verbs on one asset's history, oldest first.
    async fn history(&self, asset: &str) -> Vec<(String, String)> {
        sqlx::query_as::<_, (String, String)>(
            "select actor, verb from knobas.activity
              where entity_id = $1 order by at asc, id asc",
        )
        .bind(asset)
        .fetch_all(self.pool())
        .await
        .unwrap()
    }

    /// The open alert of one monitor, as `(acked, closed)`.
    async fn alert_state(&self, monitor: &str) -> Option<(bool, bool)> {
        sqlx::query_as::<_, (Option<DateTime<Utc>>, Option<DateTime<Utc>>)>(
            "select acked_at, closed_at from knobas.monitor_alert where entity_id = $1",
        )
        .bind(monitor)
        .fetch_optional(self.pool())
        .await
        .unwrap()
        .map(|(acked, closed)| (acked.is_some(), closed.is_some()))
    }

    /// One sample of one monitor, as a poll would have left it.
    async fn sample(&self, monitor: &str, state: &str, taken_at: DateTime<Utc>) {
        sqlx::query(
            "insert into knobas.monitor_sample (entity_id, state, taken_at) values ($1,$2,$3)",
        )
        .bind(monitor)
        .bind(state)
        .bind(taken_at)
        .execute(self.pool())
        .await
        .unwrap();
    }
}

/// The ticket's IPC criterion, end to end: **ack from the inbox; the alert
/// reads acked and open; after recovery the item is gone and the asset's
/// history shows both lines.**
///
/// Stories 62 and 64 joined, and the join is the point: `knobas-core`'s
/// battery stops at the derivation and `knobas-sync`'s at the reconcile, and
/// both can be green while nothing clears anybody's inbox. The recovery half
/// runs the engine's own reconciler over a sample the poll would have written,
/// because that is where the close and its history line are -- a test that
/// wrote `closed_at` by hand would assert its own `update`.
#[tokio::test]
async fn an_alert_is_acked_from_the_inbox_and_recovery_takes_the_item_and_leaves_a_line() {
    let harness = harness().await;
    let estate = harness.estate(now() - Duration::hours(3)).await;
    let key = format!("alert:{}", estate.monitor);

    let entry = harness.entry(&key).await;
    assert_eq!(entry.item.category, knobas_core::inbox::Category::Alert);
    assert_eq!(entry.item.title, "jira (tunnel)");
    assert_eq!(entry.item.entity_id.as_deref(), Some(estate.asset.as_str()));
    assert!(
        entry.actions.is_empty(),
        "an alert asks a source for nothing: {:?}",
        entry.actions
    );
    assert_eq!(
        inbox_count_inner(harness.pool(), harness.registry.as_ref(), now())
            .await
            .expect("the count reads"),
        1
    );

    // Ack: seen, not fixed.
    let acked = knobas_app::assets::ack_alert(harness.pool(), &estate.monitor, now())
        .await
        .expect("the ack");
    assert_eq!(acked.value.monitor_id, estate.monitor);
    assert!(acked.value.acked_at.is_some());
    assert_eq!(
        acked
            .value
            .assets
            .iter()
            .map(|a| a.id.clone())
            .collect::<Vec<_>>(),
        vec![estate.asset.clone()],
        "the ack answers with the assets its line landed on"
    );
    assert_eq!(
        harness.alert_state(&estate.monitor).await,
        Some((true, false)),
        "the alert reads acked and still open -- only a return to up closes one"
    );
    assert!(
        !harness
            .stream()
            .await
            .iter()
            .any(|entry| entry.item.key == key),
        "and the reader's inbox is clear of it"
    );
    assert_eq!(
        harness.history(&estate.asset).await,
        vec![("user".to_owned(), "acked".to_owned())]
    );
    // The inbox item is *completed*, which spec #427 names as one of the ack's
    // three writes. Asserted directly because nothing else can see it: the
    // rule already excludes acked alerts, so the row is belt and braces and
    // the stream reads the same with or without it. What it is for is that
    // *done* means one thing across all six categories.
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "select count(*) from knobas.inbox_state
              where item_key = $1 and done_at is not null",
        )
        .bind(&key)
        .fetch_one(harness.pool())
        .await
        .unwrap(),
        1,
        "the ack did not complete the inbox item"
    );

    // Recovery, through the engine's own reconciler.
    harness
        .sample(&estate.monitor, "up", now() - Duration::minutes(1))
        .await;
    let mut tx = harness.pool().begin().await.expect("a transaction");
    knobas_sync::alerts::reconcile(&mut tx, "kuma")
        .await
        .expect("the reconcile");
    tx.commit().await.expect("the run commits");

    assert_eq!(
        harness.alert_state(&estate.monitor).await,
        Some((true, true)),
        "the return to up closed it"
    );
    assert!(
        !harness
            .stream()
            .await
            .iter()
            .any(|entry| entry.item.key == key),
        "the item is gone by construction, not by anybody deleting one"
    );
    assert_eq!(
        harness.history(&estate.asset).await,
        vec![
            ("user".to_owned(), "acked".to_owned()),
            ("sync:kuma".to_owned(), knobas_sync::alerts::VERB.to_owned()),
        ],
        "and the asset's history holds both lines: who saw it, and when it healed"
    );
}

// -- a failed sign-in, through the one writer of credential health (#1571) ---

/// The whole wire: `knobas_sync::config::set_health`, the writer every
/// credential verdict goes through, to the inbox's IPC read.
///
/// A rejected sign-in is an item with nothing to ask the source for; *done* on
/// it holds while the source goes on refusing, because a retry rejected again
/// is the same episode; a working sign-in takes it away; and the next failure
/// is a new episode that comes back. *Done* is answered at the item's own
/// date, when the episode began.
#[tokio::test]
async fn a_failed_sign_in_is_an_item_once_per_episode_through_the_health_writer() {
    use knobas_sync::config::AuthState;

    let h = harness().await;
    h.source("tracker", "tracker", ME).await;
    let key = "failed_sign_in:tracker";
    let on_stream = |entries: Vec<InboxEntry>| entries.iter().any(|e| e.item.key == key);

    config::set_health(
        h.pool(),
        "tracker",
        AuthState::Unauthorized,
        Some("401"),
        None,
    )
    .await
    .unwrap();
    let entry = h.entry(key).await;
    assert!(entry.actions.is_empty(), "nothing at a source can fix this");
    assert_eq!(entry.item.reason, "the tracker sign-in was rejected");

    complete_inbox_item_inner(h.pool(), h.registry.as_ref(), entry.item.occurred_at, key)
        .await
        .expect("the item is on the stream");
    config::set_health(
        h.pool(),
        "tracker",
        AuthState::Unauthorized,
        Some("401"),
        None,
    )
    .await
    .unwrap();
    assert!(
        !on_stream(h.stream().await),
        "a retry rejected again is the same episode, and done holds"
    );

    config::set_health(h.pool(), "tracker", AuthState::Ok, None, None)
        .await
        .unwrap();
    assert!(!on_stream(h.stream().await), "a working sign-in ends it");

    config::set_health(h.pool(), "tracker", AuthState::MissingSecret, None, None)
        .await
        .unwrap();
    let again = h.entry(key).await;
    assert_eq!(again.item.reason, "no credential is stored for tracker");
}
