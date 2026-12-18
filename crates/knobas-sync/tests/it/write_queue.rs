//! The write queue's flush loop, driven against a fake adapter (issue #42).
//!
//! The fake is told to succeed, to fail as unreachable, or to refuse -- the
//! same idiom `scheduler_run.rs` uses to drive the sync side. What is asserted
//! here is what a caller can observe: a write is kept when the source cannot
//! take it, a changed target produces a held write, and one entity's order is
//! preserved while another entity's queue keeps moving.
//!
//! No test here calls `flush_all`, by hand or through the real scheduler:
//! it flushes every source in the file's database, and its failed builds of
//! the other tests' sources would re-reason their rows `unauthorized` under
//! the tests asserting a wait reason (#609). The tests that need it live in
//! `write_queue_flush_all.rs`, among them story 16's "a held write never
//! flushes on its own". `flush_all_isolation.rs` fails if one comes back
//! (#620).

use std::sync::{Arc, Mutex};

use knobas_core::entity::EntityRef;
use knobas_core::write_queue::{self as store, WaitReason, WriteState};
use knobas_secrets::{MemoryStore, Secret, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::{
    AuthMethod, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    WriteOp,
};
use knobas_sync::config::{self, AuthKind, InsertConfig};
use knobas_sync::scheduler::{AdapterRegistry, RunConnections, SchedulerDeps, SyncEvents};
use knobas_sync::write_queue as flusher;

/// What the fake source does when it is asked to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// The write lands.
    Accept,
    /// The server did not answer -- a fault that will pass.
    Unreachable,
    /// The credential was refused -- a fault that will pass once a human acts.
    Unauthorized,
    /// The source said no to the operation itself -- a fault that will not
    /// pass, and must therefore never be retried.
    Refuse,
    /// The write lands, and then the answer never arrives: what a once-sent
    /// POST that timed out on the way back looks like from knobas (#1125).
    /// The fake records the write, then fails with
    /// [`SourceError::Unconfirmed`].
    LandsThenTimesOut,
    /// The server read the write's request whole and closed the connection
    /// without answering (#1821): a keep-alive timeout firing as the write
    /// went out, or a server that fell over on it. The fake records the
    /// write, since it may have landed, and makes a real once-sent
    /// `knobas_http` POST to a server that does exactly that.
    HungUpOn,
}

/// What settles a queue row while the write it belongs to is still in flight.
///
/// The window is one HTTP round trip wide and only these can open it, so the
/// fake opens it from inside its own `write` rather than racing a timer.
#[derive(Clone, Copy, Debug)]
enum Interrupt {
    /// The user withdrew it -- the only one a person can actually cause today.
    Withdraw(i64),
    /// A move landed and the refresh after it reached the mirror before the
    /// next write is tried (ADR-0054): the ticket's mirrored status becomes
    /// the move's own, or the one named, as a colleague's move would leave it.
    Lands(Option<&'static str>),
}

/// How long a wait for a state that correct code reaches in milliseconds may
/// take before the test fails instead of hanging: past any loaded gate, and
/// reached only by a mutant (#1926).
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(30);

/// A write parked here stays on the wire until the test opens the door (#1926).
/// A dwell said "the write is still out" only while the machine was fast
/// enough; on a loaded gate it landed before the test had acted, and correct
/// code went red. A door says it however slow the machine is.
///
/// A semaphore with no permits: [`open`](Door::open) closes it, which lets
/// every wait through at once, the ones parked and the ones to come.
struct Door(tokio::sync::Semaphore);

impl Door {
    fn shut() -> Arc<Door> {
        Arc::new(Door(tokio::sync::Semaphore::new(0)))
    }

    fn open(&self) {
        self.0.close();
    }

    async fn pass(&self) {
        // `Err` is the closed semaphore: the door is open.
        if let Ok(permit) = self.0.acquire().await {
            permit.forget();
        }
    }
}

/// A door for the writes to some targets only, and the order those writes
/// went on the wire (#1797, #1926): a lock-order test holds the flush task's
/// writes on the wire and lets the submit's own through.
#[derive(Default)]
struct Doors {
    /// The door a write to this entity id parks at.
    at: std::collections::HashMap<String, Arc<Door>>,
    /// The target of each write that reached its door, in order.
    reached: Vec<String>,
}

/// Look every 5 ms until `reached` answers, and fail with `what` after
/// [`HANG_GUARD`]: a state decides when this returns, not a clock.
async fn until<T>(what: &str, mut reached: impl FnMut() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + HANG_GUARD;
    loop {
        if let Some(found) = reached() {
            return found;
        }
        assert!(std::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

/// A `Source` that records every write it is handed and answers to order.
struct Fake {
    id: String,
    answer: Arc<Mutex<Answer>>,
    /// Every `write` call, whatever it answered: what a cadence is counted in.
    asked: Arc<Mutex<usize>>,
    written: Arc<Mutex<Vec<WriteOp>>>,
    /// How long the fake takes to answer. Zero everywhere but the refused
    /// credential test, where it is time a re-send would spend. A test that
    /// needs a write held on the wire uses a door instead ([`Doors`], #1926).
    dwell: Arc<Mutex<std::time::Duration>>,
    /// What the source says it made. `None` is `WriteReceipt::none()`, which
    /// is what an op that creates nothing addressable answers; a test that
    /// needs an id sets one.
    receipt: Arc<Mutex<Option<String>>>,
    /// What settles the row from *inside* the write, once.
    ///
    /// [`Interrupt::Withdraw`] is the race `knobas_core::write_queue::discard`
    /// names in its own doc comment -- the flush loop's per-source lock does
    /// not hold a discard back -- with the timing taken out of it: it lands
    /// while the call is outstanding by construction rather than by luck, so
    /// the settle that follows finds no open row every time this test runs.
    interrupt: Arc<Mutex<Option<Interrupt>>>,
    /// The version of a file the source holds, where a test says it holds
    /// one (#822): a `commit_file` made against any other comes back
    /// [`SourceError::Moved`] with this version and its text, as Gitea's
    /// `sha` check answers a stale base.
    file_at: Arc<Mutex<Option<String>>>,
    /// Whether the source built compares no save's values as read, though
    /// the registry's template says its adapter does (#2966): one built
    /// before its adapter was updated.
    compares_none: Arc<Mutex<bool>>,
    /// A door for some targets only, and which of their writes reached it;
    /// see [`Doors`].
    doors: Arc<Mutex<Doors>>,
    /// The pool the withdrawal above goes through. The fake reaches the store
    /// directly rather than the flusher, which would need the `SchedulerDeps`
    /// that holds this fake.
    pool: sqlx::PgPool,
}

#[async_trait::async_trait]
impl Source for Fake {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        let mut descriptor = fake_descriptor(&self.id);
        if *self.compares_none.lock().unwrap() {
            descriptor.compares_read.clear();
        }
        descriptor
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
        let held = self.file_at.lock().unwrap().clone();
        if let (Some(theirs), WriteOp::CommitFile { base_sha, .. }) = (held, &op)
            && theirs != *base_sha
        {
            return Err(SourceError::Moved {
                current: format!("theirs at {theirs}\n"),
                base: theirs,
            });
        }
        // A form's queued *Save* (#2935): its one field `speed` holds the
        // value of `file_at` on this source.
        let speed = self.file_at.lock().unwrap().clone();
        if let Some(moved) = speed.and_then(|now| {
            op.moved_since_read(|id| (id == "speed").then(|| ("Speed limit", now.clone())))
        }) {
            return Err(moved);
        }
        // A dialog's source action the source answers moved (#2935): it
        // carries no values as read, so the version is `file_at` alone.
        if let (Some(theirs), WriteOp::SourceAction { id, .. }) =
            (self.file_at.lock().unwrap().clone(), &op)
            && id == "add_label"
        {
            return Err(SourceError::Moved {
                current: format!("labels at {theirs}"),
                base: theirs,
            });
        }
        *self.asked.lock().unwrap() += 1;
        let answer = *self.answer.lock().unwrap();
        let door = {
            let mut doors = self.doors.lock().unwrap();
            let door = doors.at.get(op.target()).cloned();
            if door.is_some() {
                doors.reached.push(op.target().to_owned());
            }
            door
        };
        if let Some(door) = door {
            door.pass().await;
        }
        let dwell = *self.dwell.lock().unwrap();
        if !dwell.is_zero() {
            tokio::time::sleep(dwell).await;
        }
        if answer == Answer::HungUpOn {
            self.written.lock().unwrap().push(op);
            return Err(hung_up_on().await);
        }
        if answer == Answer::LandsThenTimesOut {
            self.written.lock().unwrap().push(op);
            return Err(SourceError::Unconfirmed {
                status: None,
                message: "operation timed out".to_owned(),
            });
        }
        if answer == Answer::Accept {
            let interrupt = self.interrupt.lock().unwrap().take();
            match interrupt {
                Some(Interrupt::Withdraw(id)) => {
                    store::discard(&self.pool, id).await.unwrap();
                }
                Some(Interrupt::Lands(status)) => {
                    let status = status.map(str::to_owned).or_else(|| match &op {
                        WriteOp::Transition { status, .. } => Some(status.clone()),
                        _ => None,
                    });
                    set_status(
                        &self.pool,
                        op.target(),
                        status.as_deref().unwrap_or_default(),
                    )
                    .await;
                }
                None => {}
            }
            // A form's *Save* stores its value: what the next one is compared
            // against (#2966).
            if let (Some(_), WriteOp::SourceAction { fields, .. }) = (op.values_as_read(), &op)
                && let Some(speed) = fields.get("speed")
            {
                *self.file_at.lock().unwrap() = Some(speed.clone());
            }
            self.written.lock().unwrap().push(op);
            let receipt = self.receipt.lock().unwrap().clone();
            return Ok(match receipt {
                Some(id) => knobas_source::WriteReceipt::id(id),
                None => knobas_source::WriteReceipt::none(),
            });
        }
        Err(match answer {
            Answer::Unreachable => SourceError::Unreachable("connection timed out".to_owned()),
            Answer::Unauthorized => SourceError::Unauthorized { status: Some(401) },
            _ => SourceError::Protocol {
                status: Some(400),
                message: "this issue type does not accept comments".to_owned(),
            },
        })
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

/// What an adapter's once-sent write answers when the server reads its
/// request whole and closes the connection without a byte of answer (#1821).
///
/// The server hangs up on every request, on a thread of its own with
/// blocking sockets: the request is read to the end of its body first, so
/// the close is a clean end of stream where the client waits for a status
/// line, which hyper reports as an incomplete message. `knobas-http`'s own
/// `hung_up` tests have the pooled-connection version of this server.
async fn hung_up_on() -> SourceError {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { return };
            let mut read = Vec::new();
            let mut buffer = [0u8; 4096];
            let whole = |read: &[u8]| {
                let end = read.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
                let head = String::from_utf8_lossy(&read[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                (read.len() >= end + length).then_some(())
            };
            while whole(&read).is_none() {
                match socket.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => read.extend_from_slice(&buffer[..n]),
                }
            }
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    });
    let client = knobas_http::HttpClient::new(knobas_http::HttpConfig {
        base_url: url,
        ..knobas_http::HttpConfig::default()
    })
    .unwrap();
    let error = client
        .send(
            client
                .request(knobas_http::Method::POST, "/rest/api/2/issue")
                .json(&serde_json::json!({ "fields": { "summary": "once" } }))
                .no_retry(),
        )
        .await
        .expect_err("the server hangs up on every request");
    match error {
        error @ SourceError::Unconfirmed { status: None, .. } => error,
        other => panic!("a once-sent write the server hung up on is Unconfirmed: {other:?}"),
    }
}

struct FakeRegistry {
    answer: Arc<Mutex<Answer>>,
    asked: Arc<Mutex<usize>>,
    written: Arc<Mutex<Vec<WriteOp>>>,
    dwell: Arc<Mutex<std::time::Duration>>,
    receipt: Arc<Mutex<Option<String>>>,
    interrupt: Arc<Mutex<Option<Interrupt>>>,
    file_at: Arc<Mutex<Option<String>>>,
    compares_none: Arc<Mutex<bool>>,
    doors: Arc<Mutex<Doors>>,
    pool: sqlx::PgPool,
}

impl AdapterRegistry for FakeRegistry {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        vec![fake_descriptor("mock")]
    }

    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Fake {
            id: instance.id,
            answer: Arc::clone(&self.answer),
            asked: Arc::clone(&self.asked),
            written: Arc::clone(&self.written),
            dwell: Arc::clone(&self.dwell),
            receipt: Arc::clone(&self.receipt),
            interrupt: Arc::clone(&self.interrupt),
            file_at: Arc::clone(&self.file_at),
            compares_none: Arc::clone(&self.compares_none),
            doors: Arc::clone(&self.doors),
            pool: self.pool.clone(),
        }))
    }
}

/// The fake's descriptor. It declares one payload path, a pull request's
/// state in Gitea's shape (#666), which is what a queued close or reopen holds
/// on (#706), and the write ops and source action the flush holds a queued
/// write to (#1950).
fn fake_descriptor(id: &str) -> SourceDescriptor {
    use knobas_core::payload::{KindPaths, PayloadPath, StatePath, StateValue};
    use knobas_core::tone::Tone;
    SourceDescriptor {
        id: id.to_owned(),
        adapter_kind: "mock".to_owned(),
        name: "Fake".to_owned(),
        capabilities: vec![knobas_source::Capability::Write],
        adapter_version: "0".to_owned(),
        auth_methods: vec![AuthMethod::Pat],
        accepts_account: false,
        min_sync_interval_secs: 60,
        roles: Vec::new(),
        source_actions: ["add_label", "save_lane_settings", "save_berth"]
            .map(str::to_owned)
            .to_vec(),
        clone_from: Vec::new(),
        url_forms: Vec::new(),
        mirror_listings: Vec::new(),
        web_sign_in: None,
        web_links: None,
        tree_shape: None,
        tree_sections: None,
        held_shape: None,
        direct_actions: Vec::new(),
        // The lane's *Save*, and not the berth's, which the fake compares as
        // well and doesn't say so (#2966).
        compares_read: vec!["save_lane_settings".to_owned()],
        credential_spelling: None,
        undeclared_reasons: Default::default(),
        code_pages: None,
        by_hand_by_default: false,
        search_aliases: Vec::new(),
        passwords: None,
        // Every op these tests queue, and no other: the flush refuses one the
        // source does not declare before handing it over (#1950), and
        // `an_op_the_source_does_not_declare_is_refused_without_reaching_it`
        // queues a transition and an undeclared source action to see it.
        write_ops: [
            "comment",
            "commit_file",
            "create_monitor",
            "create_page",
            "create_pull_request",
            "create_ticket",
            "edit_pull_request",
            "source_action",
            "transition",
            "update_page",
        ]
        .map(str::to_owned)
        .to_vec(),
        entity_kinds: vec![KindInfo {
            id: "ticket".to_owned(),
            label: "Ticket".to_owned(),
            plural: "Tickets".to_owned(),
            monogram: "TI".to_owned(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        }],
        config_schema: serde_json::json!({"type": "object", "properties": {}}),
        payload_paths: vec![
            // A ticket's status where Jira keeps it: what a move holds on
            // (ADR-0054). A ticket mirrored with no status (`Harness::mirror`'s
            // `{}`) resolves nothing, and a move on it compares the whole record.
            KindPaths {
                kind: "ticket".to_owned(),
                status_name: vec![PayloadPath::of(["fields", "status", "name"])],
                ..KindPaths::default()
            },
            KindPaths {
                kind: "pr".to_owned(),
                state: vec![StatePath {
                    at: PayloadPath::of(["state"]),
                    open: false,
                    text_at: None,
                    values: vec![
                        StateValue::of("open", Tone::Info),
                        StateValue::of("closed", Tone::Muted),
                    ],
                }],
                ..KindPaths::default()
            },
        ],
    }
}

/// A newtype, because the orphan rule forbids implementing this crate's trait
/// for `knobas_db`'s `Connector` from a test binary that owns neither.
struct TestConnections(knobas_db::embedded::Connector);

#[async_trait::async_trait]
impl RunConnections for TestConnections {
    async fn open(&self) -> Result<sqlx::PgConnection, sqlx::Error> {
        self.0.connect().await
    }
}

#[derive(Default)]
struct Recorder {
    activity: Mutex<Vec<knobas_core::activity::ActivityRow>>,
}

impl SyncEvents for Recorder {
    fn sync_state(&self, _status: knobas_sync::SourceSyncStatus) {}
    fn source_health(&self, _health: knobas_sync::CredentialHealth) {}
    fn activity_new(&self, row: knobas_core::activity::ActivityRow) {
        self.activity.lock().unwrap().push(row);
    }
}

/// What a locked keychain answers a read with; `None` while it is open.
type LockedWith = Arc<Mutex<Option<fn() -> knobas_secrets::SecretError>>>;

/// A door on the next read of a locked keychain (#1944): the read says it has
/// begun, then waits to be let go before it fails. What a prompt waiting on
/// a person looks like to the flush.
struct KeychainDoor {
    reached: tokio::sync::oneshot::Sender<()>,
    open: std::sync::mpsc::Receiver<()>,
}

/// The door [`Lockable`] holds its next locked read at, if any.
type KeychainDoors = Arc<Mutex<Option<KeychainDoor>>>;

/// A keychain that can be locked (#1741). What a locked macOS keychain
/// answers a read with, `errSecInteractionNotAllowed`, arrives as
/// [`SecretError::Backend`](knobas_secrets::SecretError::Backend); a store
/// that refuses access as
/// [`Unavailable`](knobas_secrets::SecretError::Unavailable). Open, it is the
/// [`MemoryStore`] it wraps.
struct Lockable {
    inner: MemoryStore,
    locked_with: LockedWith,
    door: KeychainDoors,
}

impl SecretStore for Lockable {
    fn get(
        &self,
        account: &knobas_secrets::KeychainAccount,
    ) -> Result<Option<Secret>, knobas_secrets::SecretError> {
        let locked = *self.locked_with.lock().unwrap();
        if let Some(error) = locked {
            // On the store's own blocking thread, as a keychain prompt is.
            let door = self.door.lock().unwrap().take();
            if let Some(door) = door {
                let _ = door.reached.send(());
                let _ = door.open.recv();
            }
            return Err(error());
        }
        self.inner.get(account)
    }
    fn put(
        &self,
        account: &knobas_secrets::KeychainAccount,
        secret: &Secret,
    ) -> Result<(), knobas_secrets::SecretError> {
        self.inner.put(account, secret)
    }
    fn delete(
        &self,
        account: &knobas_secrets::KeychainAccount,
    ) -> Result<(), knobas_secrets::SecretError> {
        self.inner.delete(account)
    }
}

struct Harness {
    deps: SchedulerDeps,
    _locked_with: LockedWith,
    _keychain_door: KeychainDoors,
    events: Arc<Recorder>,
    answer: Arc<Mutex<Answer>>,
    asked: Arc<Mutex<usize>>,
    written: Arc<Mutex<Vec<WriteOp>>>,
    dwell: Arc<Mutex<std::time::Duration>>,
    receipt: Arc<Mutex<Option<String>>>,
    interrupt: Arc<Mutex<Option<Interrupt>>>,
    file_at: Arc<Mutex<Option<String>>>,
    compares_none: Arc<Mutex<bool>>,
    doors: Arc<Mutex<Doors>>,
    source: String,
}

impl Harness {
    fn pool(&self) -> &sqlx::PgPool {
        &self.deps.pool
    }

    fn answer(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }

    /// What the fake actually accepted, in order, each write read back by the
    /// thing a person would look for it at the source by.
    fn delivered(&self) -> Vec<String> {
        self.written
            .lock()
            .unwrap()
            .iter()
            .map(|op| match op {
                WriteOp::Comment { body, .. } => body.clone(),
                // The body a page edit carried, which is the thing worth
                // reading back: it is the *whole* re-assembled page, and a
                // queue that sent a fragment would show it here (#286).
                WriteOp::UpdatePage { body, .. } => body.clone(),
                // A create is read back by its title: that is what a person
                // would look for at the source to find what knobas made.
                WriteOp::CreateTicket { title, .. } | WriteOp::CreatePage { title, .. } => {
                    title.clone()
                }
                // A monitor by its name, which is what attaches it (#453).
                WriteOp::CreateMonitor { name, .. } => name.clone(),
                // Except this one, which is looked for by the head branch it
                // was opened from rather than by its title -- sync's `unclaimed`
                // argues why that difference matters (#353).
                WriteOp::CreatePullRequest { head, .. } => head.clone(),
                // A pull request edit by the title it gives, else the state
                // it sets (#706).
                WriteOp::EditPullRequest { title, state, .. } => title
                    .clone()
                    .or_else(|| state.map(|s| s.as_str().to_owned()))
                    .unwrap_or_default(),
                // A file commit by the version it was sent against and what it
                // says, so a re-based send reads differently from the first
                // (#822).
                WriteOp::CommitFile {
                    base_sha, content, ..
                } => format!("{base_sha}: {content}"),
                // A source action by its id and the label it carries (#1194):
                // what the adapter is handed back is what was queued.
                WriteOp::SourceAction { id, fields, .. } => {
                    format!("{id}: {}", fields.get("label").map_or("", String::as_str))
                }
                // A move by the status it sets (ADR-0054).
                WriteOp::Transition { status, .. } => format!("move: {status}"),
                other => panic!("this harness queues comments, edits and creates, got {other:?}"),
            })
            .collect()
    }

    fn verbs(&self) -> Vec<String> {
        self.events
            .activity
            .lock()
            .unwrap()
            .iter()
            .map(|row| row.verb.clone())
            .collect()
    }

    /// Mirror an entity of this harness's source, or move it if it is there.
    async fn mirror(&self, key: &str, body: &str) -> EntityRef {
        let entity = EntityRef::new(&self.source, key);
        sqlx::query(
            "insert into knobas.entity (id, kind, title) values ($1,'ticket','a ticket')
             on conflict (id) do nothing",
        )
        .bind(entity.to_string())
        .execute(self.pool())
        .await
        .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1,$2,'ticket','a ticket',$3,'{}'::jsonb)
             on conflict (entity_id) do update set body_text = excluded.body_text",
        )
        .bind(entity.to_string())
        .bind(&self.source)
        .bind(body)
        .execute(self.pool())
        .await
        .unwrap();
        entity
    }

    async fn comment(&self, entity: &EntityRef, body: &str) -> store::QueuedWrite {
        flusher::submit(
            &self.deps,
            &self.source,
            WriteOp::Comment {
                entity: entity.to_string(),
                body: body.to_owned(),
            },
        )
        .await
        .unwrap()
    }

    /// The activity line for one verb. Panics if there is not exactly one:
    /// story 20 is one line per state change, and two would be as wrong as
    /// none.
    fn line(&self, verb: &str) -> knobas_core::activity::ActivityRow {
        // Collected out of the lock before anything is asserted: the failure
        // message reads `verbs()`, which takes the same mutex.
        let found: Vec<_> = self
            .events
            .activity
            .lock()
            .unwrap()
            .iter()
            .filter(|row| row.verb == verb)
            .cloned()
            .collect();
        assert_eq!(
            found.len(),
            1,
            "expected exactly one {verb:?} line, got {:?}",
            self.verbs()
        );
        found.into_iter().next().unwrap()
    }

    /// What the fake answers with next: `None` is `WriteReceipt::none()`.
    fn receipt(&self, remote_id: Option<&str>) {
        *self.receipt.lock().unwrap() = remote_id.map(str::to_owned);
    }

    /// Settle this row from inside the next write the fake accepts.
    fn interrupt(&self, interrupt: Interrupt) {
        *self.interrupt.lock().unwrap() = Some(interrupt);
    }

    /// Shut a door on every write to `entity` (see [`Doors`]), and hand it
    /// back for the test to open.
    fn door(&self, entity: &EntityRef) -> Arc<Door> {
        let door = Door::shut();
        self.doors
            .lock()
            .unwrap()
            .at
            .insert(entity.to_string(), Arc::clone(&door));
        door
    }

    /// Wait for the `nth` write (from 1) to reach its door, and answer its
    /// target.
    async fn at_a_door(&self, nth: usize) -> String {
        until(&format!("write {nth} never reached its door"), || {
            self.doors.lock().unwrap().reached.get(nth - 1).cloned()
        })
        .await
    }

    /// Wait until `flushes` flushes are queued for the source's lock behind
    /// the write on the wire (#1926): from then on the lock serves them before
    /// any flush that asks after them, the flush task's next write included.
    async fn queued_for_the_source(&self, flushes: usize) {
        until(
            &format!("{flushes} flushes never queued for the source"),
            || (flusher::waiting_on_source(&self.source) >= flushes).then_some(()),
        )
        .await;
    }

    /// Queue a ticket under a project container -- the op ADR-0012 singles out
    /// as not naturally idempotent, and whose adapter names nothing back.
    async fn create_ticket(&self, project: &EntityRef, title: &str) -> store::QueuedWrite {
        flusher::submit(
            &self.deps,
            &self.source,
            WriteOp::CreateTicket {
                entity: project.to_string(),
                title: title.to_owned(),
                body: "why".to_owned(),
                ticket_type: "Task".to_owned(),
            },
        )
        .await
        .unwrap()
    }

    /// Queue a page under a parent -- the create whose adapter *does* name what
    /// it made (`WriteReceipt::id`), which is the other half of #336.
    async fn create_page(&self, parent: &EntityRef, title: &str) -> store::QueuedWrite {
        flusher::submit(
            &self.deps,
            &self.source,
            WriteOp::CreatePage {
                parent: parent.to_string(),
                space: "TIDE".to_owned(),
                title: title.to_owned(),
                body: "<p>body</p>".to_owned(),
            },
        )
        .await
        .unwrap()
    }

    /// A Confluence page in the mirror, at `version`, with `body` as its
    /// storage format -- the payload shape `update_page` holds against.
    ///
    /// `body_text` is the stripped body, the way the adapter builds it, so the
    /// two halves of the record move together the way a real edit moves them.
    async fn mirror_page(&self, id: &str, body: &str, version: i64) -> EntityRef {
        let entity = EntityRef::new(&self.source, id);
        sqlx::query(
            "insert into knobas.entity (id, kind, title) values ($1,'page','a page')
             on conflict (id) do nothing",
        )
        .bind(entity.to_string())
        .execute(self.pool())
        .await
        .unwrap();
        sqlx::query(
            "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
             values ($1,$2,'page','a page',$3,$4)
             on conflict (entity_id) do update
                set body_text = excluded.body_text, payload = excluded.payload",
        )
        .bind(entity.to_string())
        .bind(&self.source)
        .bind(body)
        .bind(serde_json::json!({
            "id": id,
            "body": { "storage": { "value": format!("<h2>H</h2><p>{body}</p>") } },
            "version": { "number": version },
        }))
        .execute(self.pool())
        .await
        .unwrap();
        entity
    }

    /// Queue a whole-body page edit made against `base_version`.
    async fn edit_page(
        &self,
        entity: &EntityRef,
        base_version: i64,
        body: &str,
    ) -> store::QueuedWrite {
        flusher::submit(
            &self.deps,
            &self.source,
            WriteOp::UpdatePage {
                entity: entity.to_string(),
                base_version,
                body: body.to_owned(),
            },
        )
        .await
        .unwrap()
    }

    /// Say which version of a file the source holds now (#822).
    fn file_at(&self, version: &str) {
        *self.file_at.lock().unwrap() = Some(version.to_owned());
    }

    /// Queue a commit of `content` to `docs/retry.md` in `repo`, made against
    /// the file at `base_sha`.
    async fn commit_file(
        &self,
        repo: &EntityRef,
        base_sha: &str,
        content: &str,
    ) -> store::QueuedWrite {
        flusher::submit(
            &self.deps,
            &self.source,
            WriteOp::CommitFile {
                repo: repo.to_string(),
                branch: "main".to_owned(),
                new_branch: None,
                path: "docs/retry.md".to_owned(),
                content: content.to_owned(),
                message: "PAY-231: say how often".to_owned(),
                base_sha: base_sha.to_owned(),
            },
        )
        .await
        .unwrap()
    }

    async fn reload(&self, id: i64) -> store::QueuedWrite {
        store::get(self.pool(), id).await.unwrap().unwrap()
    }

    /// How many times the fake has been asked to write, whatever it answered.
    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }

    /// The fake clock the ladder is read against (#1628): this source's last
    /// attempts moved `secs` into the past. `attempted_at` is the database's
    /// `now()`, so it is the past that moves rather than the present.
    async fn rewind(&self, secs: i64) {
        sqlx::query(
            "update knobas.write_queue
                set attempted_at = attempted_at - make_interval(secs => $2)
              where source_id = $1 and attempted_at is not null",
        )
        .bind(&self.source)
        .bind(secs as f64)
        .execute(self.pool())
        .await
        .unwrap();
    }

    /// The tick's flush, once every rung of the ladder has passed: what "the
    /// source came back and the queue drained on its own" looks like now that
    /// an unreachable write is not tried again every tick.
    async fn flush_later(&self) {
        self.rewind(86_400).await;
        flusher::flush_source(&self.deps, &self.source)
            .await
            .unwrap();
    }
}

/// A migrated database, a configured source whose adapter is the fake, and a
/// source id unique to this test -- the database is shared by the file.
async fn harness() -> Harness {
    let connector = knobas_db::test_util::test_connector().await;
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();

    let source = format!("wq{}", uuid::Uuid::new_v4().simple());
    config::insert(
        &pool,
        &InsertConfig {
            id: source.clone(),
            adapter_kind: "mock".to_owned(),
            display_name: "Fake".to_owned(),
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
    let secrets = MemoryStore::new();
    secrets
        .put(
            &knobas_secrets::KeychainAccount::source(&source),
            &Secret::just(AuthMethod::Pat, "tok"),
        )
        .unwrap();

    let answer = Arc::new(Mutex::new(Answer::Accept));
    let asked = Arc::new(Mutex::new(0));
    let written = Arc::new(Mutex::new(Vec::new()));
    let dwell = Arc::new(Mutex::new(std::time::Duration::ZERO));
    let receipt = Arc::new(Mutex::new(None));
    let interrupt = Arc::new(Mutex::new(None));
    let file_at = Arc::new(Mutex::new(None));
    let compares_none = Arc::new(Mutex::new(false));
    let doors = Arc::new(Mutex::new(Doors::default()));
    let events = Arc::new(Recorder::default());
    let locked_with: LockedWith = Arc::new(Mutex::new(None));
    let keychain_door: KeychainDoors = Arc::new(Mutex::new(None));
    Harness {
        deps: SchedulerDeps {
            pool: pool.clone(),
            connections: Arc::new(TestConnections(connector)),
            registry: Arc::new(FakeRegistry {
                answer: Arc::clone(&answer),
                asked: Arc::clone(&asked),
                written: Arc::clone(&written),
                dwell: Arc::clone(&dwell),
                receipt: Arc::clone(&receipt),
                interrupt: Arc::clone(&interrupt),
                file_at: Arc::clone(&file_at),
                compares_none: Arc::clone(&compares_none),
                doors: Arc::clone(&doors),
                pool,
            }),
            secrets: Arc::new(Lockable {
                inner: secrets,
                locked_with: Arc::clone(&locked_with),
                door: Arc::clone(&keychain_door),
            }),
            events: Arc::clone(&events) as Arc<dyn SyncEvents>,
            timing: knobas_sync::scheduler::SchedulerTiming::default(),
            quit: knobas_sync::scheduler::Quit::default(),
        },
        _locked_with: locked_with,
        _keychain_door: keychain_door,
        events,
        answer,
        asked,
        written,
        dwell,
        receipt,
        interrupt,
        file_at,
        compares_none,
        doors,
        source,
    }
}

/// The happy path, and story 20's first two lines: a write that can go, goes,
/// and both the queueing and the delivery are in the activity stream.
#[tokio::test]
async fn a_write_a_source_can_take_goes_at_once() {
    let h = harness().await;
    let ticket = h.mirror("PAY-1", "a payout fails").await;

    let write = h.comment(&ticket, "on it").await;

    assert_eq!(h.delivered(), vec!["on it".to_owned()]);
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
    assert_eq!(h.verbs(), vec!["queued".to_owned(), "sent".to_owned()]);
}

/// A comment the source named is stamped with that id as it settles (#2074),
/// the way a created page's is (#1949): Confluence answers the comment's id,
/// and Docs matches its queued comment by it once the page read holds it.
#[tokio::test]
async fn a_sent_comment_keeps_the_id_its_source_gave_it() {
    let h = harness().await;
    let page = h.mirror_page("360548", "the runbook", 3).await;

    h.receipt(Some("360600"));
    let write = h.comment(&page, "X").await;

    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
    let stamped: Option<String> =
        sqlx::query_scalar("select remote_id from knobas.write_queue where id = $1")
            .bind(write.id)
            .fetch_one(h.pool())
            .await
            .unwrap();
    assert_eq!(stamped.as_deref(), Some("360600"));
}

/// Stories 1, 2, 5 and 9: an edit made while the source cannot take it is
/// kept, says which fault it is waiting on, and goes on its own once the
/// source can take it -- no ceremony from the user.
#[tokio::test]
async fn an_undeliverable_write_is_kept_and_flushes_when_the_source_returns() {
    let h = harness().await;
    let ticket = h.mirror("PAY-2", "a payout fails").await;

    h.answer(Answer::Unreachable);
    let write = h.comment(&ticket, "typed on a train").await;
    let waiting = h.reload(write.id).await;
    assert_eq!(waiting.state, WriteState::Pending, "the edit is not lost");
    assert_eq!(waiting.wait_reason, Some(WaitReason::Unreachable));
    assert!(h.delivered().is_empty());

    // A rejected credential is a different sentence from a silent server.
    h.answer(Answer::Unauthorized);
    h.flush_later().await;
    assert_eq!(
        h.reload(write.id).await.wait_reason,
        Some(WaitReason::Unauthorized)
    );

    // And it waits for a new credential rather than a clock (#1628).
    h.answer(Answer::Accept);
    h.flush_later().await;
    assert!(
        h.delivered().is_empty(),
        "a rejected credential is not re-sent"
    );
    flusher::release_credential_waits(h.pool(), &h.source)
        .await
        .unwrap();
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    assert_eq!(h.delivered(), vec!["typed on a train".to_owned()]);
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
}

/// Story 19: a source that refuses the operation is not retried, and what it
/// said is kept. The proof it is not retried is that a later flush against a
/// source that would now accept anything still delivers nothing.
#[tokio::test]
async fn a_refused_write_is_reported_and_never_retried() {
    let h = harness().await;
    let ticket = h.mirror("PAY-3", "a payout fails").await;

    h.answer(Answer::Refuse);
    let write = h.comment(&ticket, "no room for this").await;
    let refused = h.reload(write.id).await;
    assert_eq!(refused.state, WriteState::Refused);
    assert_eq!(
        refused.detail.as_deref(),
        Some("protocol: this issue type does not accept comments")
    );

    h.answer(Answer::Accept);
    for _ in 0..3 {
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
    }
    assert!(
        h.delivered().is_empty(),
        "a refusal is a decision, not a blip"
    );
    assert!(h.verbs().contains(&"refused".to_owned()));
}

/// Battery clause 5, held by the flush itself (#1950): an op the built
/// source does not declare is refused by name and never handed to it, and so
/// is a source action whose id it does not declare. This fake performs every
/// op it is handed, as a guest that declares fewer than it implements does,
/// so the refusal can only be the queue's.
#[tokio::test]
async fn an_op_the_source_does_not_declare_is_refused_without_reaching_it() {
    let h = harness().await;
    let ticket = h.mirror("PAY-1950", "a payout fails").await;
    let pull = mirror_pull(&h, "o/r#1950", "Bound the retry jitter", "open").await;

    h.answer(Answer::Accept);
    let transition = flusher::submit(
        &h.deps,
        &h.source,
        WriteOp::Approve {
            entity: ticket.to_string(),
            body: "looks right".to_owned(),
        },
    )
    .await
    .unwrap();
    let action = flusher::submit(
        &h.deps,
        &h.source,
        WriteOp::SourceAction {
            entity: pull.to_string(),
            id: "close_forever".to_owned(),
            fields: std::collections::BTreeMap::new(),
        },
    )
    .await
    .unwrap();

    let transition = h.reload(transition.id).await;
    assert_eq!(transition.state, WriteState::Refused);
    assert_eq!(
        transition.detail.as_deref(),
        Some(
            format!(
                "protocol: source {:?} does not declare the write \"approve\", so it was not \
                 sent",
                h.source
            )
            .as_str()
        )
    );
    let action = h.reload(action.id).await;
    assert_eq!(action.state, WriteState::Refused);
    assert_eq!(
        action.detail.as_deref(),
        Some(
            format!(
                "protocol: source {:?} does not declare the source action \"close_forever\", so \
                 it was not sent",
                h.source
            )
            .as_str()
        )
    );
    assert_eq!(h.asked(), 0, "nothing reached the source");

    // The control: an op it declares, on the same source, goes. On another
    // ticket, since a refusal stays open and stops its own entity's queue.
    let other = h.mirror("PAY-1951", "a payout fails").await;
    h.comment(&other, "on it").await;
    assert_eq!(h.delivered(), vec!["on it".to_owned()]);
}

/// #1950, the ordering: an undeclared op on a target that has also moved is
/// refused, not held. No change to the target makes it declared, and a held
/// row's *Send again* would only be refused, so the reader is not asked to
/// resolve it. A merge holds on the whole target, so a change it does not
/// survive is one that would hold a declared op.
#[tokio::test]
async fn an_undeclared_op_on_a_moved_target_is_refused_rather_than_held() {
    let h = harness().await;
    let pull = mirror_pull(&h, "o/r#1952", "Bound the retry jitter", "open").await;
    let queued = flusher::queue(
        &h.deps,
        &h.source,
        WriteOp::MergePullRequest {
            entity: pull.to_string(),
            style: knobas_source::MergeStyle::Merge,
            delete_branch: false,
            message: None,
        },
    )
    .await
    .unwrap();

    // Somebody retitles the pull request before the flush.
    mirror_pull(&h, "o/r#1952", "Bound the retry jitter twice", "open").await;
    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    let row = h.reload(queued.id).await;
    assert_eq!(row.state, WriteState::Refused);
    assert_eq!(
        row.detail.as_deref(),
        Some(
            format!(
                "protocol: source {:?} does not declare the write \"merge_pull_request\", so it \
                 was not sent",
                h.source
            )
            .as_str()
        )
    );
    assert_eq!(row.held_snapshot, None, "nothing was held");
    assert!(!h.verbs().contains(&"held".to_owned()));
    assert_eq!(h.asked(), 0, "nothing reached the source");
}

/// Story 11, and the property the whole feature rests on: a target that moved
/// on produces a held write rather than a silent overwrite. The control is the
/// same flush against a target that did *not* move.
///
/// Since the deputy's ruling on #752 a comment adds rather than overwrites,
/// so what it holds on is the state its source declares (#666): a pull
/// request closed while the comment was queued holds it, one that was only
/// replied to does not -- and on a ticket, whose kind declares no state, a
/// reply holds nothing either.
#[tokio::test]
async fn a_target_that_changed_holds_the_write_and_one_that_did_not_does_not() {
    let h = harness().await;
    let replied_ticket = h.mirror("PAY-5", "a payout fails").await;
    let replied_pull = mirror_pull(&h, "o/r#5", "Bound the retry jitter", "open").await;
    let closed_pull = mirror_pull(&h, "o/r#6", "Bound the retry jitter", "open").await;

    h.answer(Answer::Unreachable);
    let on_ticket = h.comment(&replied_ticket, "mine").await;
    let on_pull = h.comment(&replied_pull, "also mine").await;
    let conflicted = h.comment(&closed_pull, "too late").await;
    assert_eq!(conflicted.target_snapshot["text"], "open");

    // Somebody replies to the ticket and to one pull request, and closes the
    // other. Contract §4.1 puts a reply's text into `body_text`.
    h.mirror("PAY-5", "a payout fails\n\njonas: already on it")
        .await;
    reply_on_pull(&h, &replied_pull, "jonas: already on it").await;
    mirror_pull(&h, "o/r#6", "Bound the retry jitter", "closed").await;

    h.answer(Answer::Accept);
    h.flush_later().await;

    assert_eq!(
        h.delivered(),
        vec!["mine".to_owned(), "also mine".to_owned()],
        "a reply is not what a comment holds on"
    );
    assert_eq!(h.reload(on_ticket.id).await.state, WriteState::Sent);
    assert_eq!(h.reload(on_pull.id).await.state, WriteState::Sent);

    let held = h.reload(conflicted.id).await;
    assert_eq!(held.state, WriteState::Held);
    // Story 12: both versions, side by side.
    assert_eq!(held.target_snapshot["text"], "open");
    assert_eq!(held.held_snapshot.as_ref().unwrap()["text"], "closed");
    assert!(h.verbs().contains(&"held".to_owned()));
}

/// The deputy's ruling on #752, the case it was made for: two comments typed
/// back to back on one pull request are both sent, in order, with no hold --
/// though the first one's re-sync moves the item's text (and its payload)
/// between the second being queued and being sent.
#[tokio::test]
async fn two_comments_back_to_back_on_one_pull_request_both_go_in_order() {
    let h = harness().await;
    let pull = mirror_pull(&h, "o/r#9", "Bound the retry jitter", "open").await;

    h.answer(Answer::Accept);
    let first = flusher::queue(
        &h.deps,
        &h.source,
        WriteOp::Comment {
            entity: pull.to_string(),
            body: "first".to_owned(),
        },
    )
    .await
    .unwrap();
    let second = flusher::queue(
        &h.deps,
        &h.source,
        WriteOp::Comment {
            entity: pull.to_string(),
            body: "second".to_owned(),
        },
    )
    .await
    .unwrap();

    // The first comment's re-sync lands before the second is sent.
    reply_on_pull(&h, &pull, "first").await;

    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    assert_eq!(
        h.delivered(),
        vec!["first".to_owned(), "second".to_owned()],
        "both comments go, in the order they were typed"
    );
    assert_eq!(h.reload(first.id).await.state, WriteState::Sent);
    assert_eq!(h.reload(second.id).await.state, WriteState::Sent);
    assert!(!h.verbs().contains(&"held".to_owned()), "nothing was held");
}

/// A reply on a mirrored pull request, as a sync writes it: the text into
/// `body_text` and a payload that moved (a new `updated_at`), the state left
/// as it was.
async fn reply_on_pull(h: &Harness, pull: &EntityRef, reply: &str) {
    sqlx::query(
        "update sync.item
            set body_text = body_text || E'\n\n' || $2,
                payload = payload || jsonb_build_object('updated_at', now()::text)
          where entity_id = $1",
    )
    .bind(pull.to_string())
    .bind(reply)
    .execute(h.pool())
    .await
    .unwrap();
}

/// M3.2's version hold (#286): a page whose version moved past the one the
/// edit was made against is held, with both versions in the record.
///
/// No separate version check does this. `update_page` takes the whole-record
/// projection, which carries the mirrored payload verbatim, and a Confluence
/// page keeps `version.number` in that payload -- so the ordinary "snapshot at
/// queue time, snapshot at flush time" comparison *is* the version comparison.
/// `base_version` is the same number by construction: the detail reads it off
/// the mirror the reader is looking at.
///
/// The control is the page that did not move. Without it this test would pass
/// against a queue that held every `update_page`, which would be a feature
/// nobody could use.
#[tokio::test]
async fn a_page_whose_version_moved_past_the_edit_holds_it_with_both_versions() {
    let h = harness().await;
    let untouched = h.mirror_page("98307", "base 30 s.", 3).await;
    let overtaken = h.mirror_page("98311", "base 30 s.", 3).await;

    h.answer(Answer::Unreachable);
    let control = h
        .edit_page(&untouched, 3, "<h2>H</h2><p>base 45 s.</p>")
        .await;
    let conflicted = h
        .edit_page(&overtaken, 3, "<h2>H</h2><p>base 45 s.</p>")
        .await;

    // Somebody edits the page in Confluence and a sync mirrors it: version 4.
    h.mirror_page("98311", "base 60 s.", 4).await;

    h.answer(Answer::Accept);
    h.flush_later().await;

    assert_eq!(
        h.delivered(),
        vec!["<h2>H</h2><p>base 45 s.</p>".to_owned()],
        "only the page nobody touched was written"
    );
    assert_eq!(h.reload(control.id).await.state, WriteState::Sent);

    let held = h.reload(conflicted.id).await;
    assert_eq!(held.state, WriteState::Held);
    // The two versions, side by side -- and they are versions, not merely two
    // texts: the number the edit was made against is on one side and the one
    // the mirror now holds is on the other.
    assert_eq!(held.target_snapshot["payload"]["version"]["number"], 3);
    assert_eq!(
        held.held_snapshot.as_ref().unwrap()["payload"]["version"]["number"],
        4
    );
    assert_eq!(held.target_snapshot["text"], "base 30 s.");
    assert_eq!(held.held_snapshot.as_ref().unwrap()["text"], "base 60 s.");
    // The held reason is the target's, and it is not the disabled-source one:
    // the source is on, and #204 forbids collapsing the two explanations.
    assert!(
        held.source_enabled,
        "the source is on; this is a target hold"
    );
    assert!(h.verbs().contains(&"held".to_owned()));
}

/// A pull request in the mirror with `title` and Gitea's `state`, the record
/// an `edit_pull_request` holds against (#706).
async fn mirror_pull(h: &Harness, key: &str, title: &str, state: &str) -> EntityRef {
    let entity = EntityRef::new(&h.source, key);
    sqlx::query(
        "insert into knobas.entity (id, kind, title) values ($1,'pr',$2)
         on conflict (id) do nothing",
    )
    .bind(entity.to_string())
    .bind(title)
    .execute(h.pool())
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,'pr',$3,$3,$4)
         on conflict (entity_id) do update
            set title = excluded.title, body_text = excluded.body_text,
                payload = excluded.payload",
    )
    .bind(entity.to_string())
    .bind(&h.source)
    .bind(title)
    .bind(serde_json::json!({ "title": title, "state": state }))
    .execute(h.pool())
    .await
    .unwrap();
    entity
}

/// Queue `add_label` with `label` on `pull`, as the shell's payload table
/// builds it from a declared dialog (#1194).
async fn add_label(h: &Harness, pull: &EntityRef, label: &str) -> store::QueuedWrite {
    flusher::submit(
        &h.deps,
        &h.source,
        WriteOp::SourceAction {
            entity: pull.to_string(),
            id: "add_label".to_owned(),
            fields: [("label".to_owned(), label.to_owned())].into(),
        },
    )
    .await
    .unwrap()
}

/// A source action is as conservative as knobas can be (#1194), on the two
/// counts a send can leave in doubt: one that reached the source and got no
/// answer is held for the reader rather than sent again, and one that landed
/// after the reader withdrew it is disclosed, since what it made is the
/// adapter's to know.
#[tokio::test]
async fn a_source_action_left_in_doubt_is_held_or_disclosed() {
    let h = harness().await;
    let pull = mirror_pull(&h, "o/r#9", "Bound the retry jitter", "open").await;
    // A second target, since the held write stops the first one's queue.
    let other = mirror_pull(&h, "o/r#10", "Bound the retry jitter", "open").await;

    h.answer(Answer::LandsThenTimesOut);
    let unanswered = add_label(&h, &pull, "1").await;
    h.answer(Answer::Accept);
    h.flush_later().await;
    assert_eq!(h.delivered(), ["add_label: 1"], "not sent a second time");
    assert_eq!(h.reload(unanswered.id).await.state, WriteState::Held);

    h.answer(Answer::Unreachable);
    let withdrawn = add_label(&h, &other, "2").await;
    h.answer(Answer::Accept);
    h.interrupt(Interrupt::Withdraw(withdrawn.id));
    h.flush_later().await;
    assert_eq!(h.delivered(), ["add_label: 1", "add_label: 2"]);
    assert_eq!(h.reload(withdrawn.id).await.state, WriteState::Discarded);
    let line = h.line("unclaimed");
    assert_eq!(line.detail["op"], "source_action");
    assert_eq!(line.detail["write_id"], withdrawn.id);
}

/// #2749: a source action pressed on a page's address is ordered by the
/// address's target and handed to the adapter with the address. The mirror
/// holds no record of an address, so it is never held for a changed target,
/// not even when an item turns up under the same id after it was queued; it
/// is still held when it reached the source and got no answer, as every
/// source action is.
#[tokio::test]
async fn a_source_action_on_an_address_is_never_held_for_its_target_but_held_unanswered() {
    let h = harness().await;
    let mut address = knobas_source::page::PageAddress::new("mock:desk", "");
    address.state.insert("tab".into(), vec!["lanes".into()]);
    let target = address.target(&h.source);
    let to = |label: &str| {
        WriteOp::source_action_at(
            &h.source,
            &address,
            "add_label",
            [("label".to_owned(), label.to_owned())].into(),
        )
    };

    h.answer(Answer::Unreachable);
    let waits = flusher::submit(&h.deps, &h.source, to("1")).await.unwrap();
    assert_eq!(waits.entity_id, target, "ordered by the address's target");
    assert_eq!(waits.target_snapshot["address"]["page"], "mock:desk");
    assert_eq!(waits.target_snapshot["address"]["path"], "");
    // Something now answers to the same id in the mirror: no record of the
    // address it was queued against, so nothing to compare.
    mirror_pull(&h, "mock:desk/", "A desk", "open").await;
    h.answer(Answer::Accept);
    h.flush_later().await;
    assert_eq!(h.delivered(), ["add_label: 1"]);
    assert_eq!(h.reload(waits.id).await.state, WriteState::Sent);
    let handed = h.written.lock().unwrap()[0].clone();
    assert_eq!(
        handed.address(),
        Some(address.clone()),
        "the adapter is handed the address"
    );

    h.answer(Answer::LandsThenTimesOut);
    let unanswered = flusher::submit(&h.deps, &h.source, to("2")).await.unwrap();
    h.answer(Answer::Accept);
    h.flush_later().await;
    assert_eq!(
        h.delivered(),
        ["add_label: 1", "add_label: 2"],
        "not sent a second time"
    );
    assert_eq!(h.reload(unanswered.id).await.state, WriteState::Held);
}

/// The deputy's ruling on #706 through the queue itself, not only through
/// `project`: a title edit holds on a retitle and goes over a close. The
/// payload has to reach the projection at the queue *and* at the flush --
/// were either side to project without it, the two snapshots would differ in
/// shape and the closed pull request's edit would hold too.
#[tokio::test]
async fn a_title_edit_holds_on_a_retitle_and_not_on_a_close() {
    let h = harness().await;
    let closed = mirror_pull(&h, "o/r#1", "Bound the retry jitter", "open").await;
    let retitled = mirror_pull(&h, "o/r#2", "Bound the retry jitter", "open").await;

    h.answer(Answer::Unreachable);
    let edit = |entity: &EntityRef, title: &str| WriteOp::EditPullRequest {
        entity: entity.to_string(),
        title: Some(title.to_owned()),
        body: None,
        state: None,
    };
    let control = flusher::submit(&h.deps, &h.source, edit(&closed, "mine"))
        .await
        .unwrap();
    let conflicted = flusher::submit(&h.deps, &h.source, edit(&retitled, "also mine"))
        .await
        .unwrap();

    // Somebody closes one and retitles the other, and a sync mirrors both.
    mirror_pull(&h, "o/r#1", "Bound the retry jitter", "closed").await;
    mirror_pull(&h, "o/r#2", "Bound the jitter", "open").await;

    h.answer(Answer::Accept);
    h.flush_later().await;

    assert_eq!(
        h.delivered(),
        vec!["mine".to_owned()],
        "a close is not what a title edit overwrites"
    );
    assert_eq!(h.reload(control.id).await.state, WriteState::Sent);
    let held = h.reload(conflicted.id).await;
    assert_eq!(held.state, WriteState::Held);
    // The two titles, side by side.
    assert_eq!(held.target_snapshot["text"], "Bound the retry jitter");
    assert_eq!(
        held.held_snapshot.as_ref().unwrap()["text"],
        "Bound the jitter"
    );
}

/// Story 22, at the flush loop rather than at the store: a stalled write
/// blocks its own successors and nothing else. The second comment on one
/// ticket may not overtake the first, and a second ticket's write must not
/// wait behind either.
#[tokio::test]
async fn one_entitys_writes_keep_their_order_without_blocking_another() {
    let h = harness().await;
    let blocked = mirror_pull(&h, "o/r#7", "Bound the retry jitter", "open").await;
    let sibling = h.mirror("PAY-8", "another").await;

    h.answer(Answer::Unreachable);
    let first = h.comment(&blocked, "first").await;
    let second = h.comment(&blocked, "second").await;
    h.comment(&sibling, "unrelated").await;

    // The first write is now held: its target moved while the source was down
    // (somebody closed the pull request; a comment holds on its declared
    // state, #752). Its successor must not overtake it.
    mirror_pull(&h, "o/r#7", "Bound the retry jitter", "closed").await;
    h.answer(Answer::Accept);
    h.flush_later().await;

    assert_eq!(h.reload(first.id).await.state, WriteState::Held);
    assert_eq!(
        h.reload(second.id).await.state,
        WriteState::Pending,
        "a comment written second may not land first"
    );
    assert_eq!(
        h.delivered(),
        vec!["unrelated".to_owned()],
        "the sibling entity kept moving while the first ticket was stuck"
    );

    // Once the user releases the first, it goes -- and the second is then
    // judged on its own account. Its target moved too, so it holds rather than
    // riding out on its predecessor's decision: consent to overwrite is per
    // write, never inherited.
    flusher::apply_anyway(&h.deps, first.id).await.unwrap();
    assert_eq!(
        h.delivered(),
        vec!["unrelated".to_owned(), "first".to_owned()]
    );
    assert_eq!(h.reload(second.id).await.state, WriteState::Held);

    flusher::apply_anyway(&h.deps, second.id).await.unwrap();
    assert_eq!(
        h.delivered(),
        vec![
            "unrelated".to_owned(),
            "first".to_owned(),
            "second".to_owned()
        ],
        "and the order the user wrote them in is what landed"
    );
}

/// Stories 7, 14 and 20: withdrawing a write is one action, it is terminal,
/// and it is in the activity stream.
#[tokio::test]
async fn a_withdrawn_write_is_terminal_and_recorded() {
    let h = harness().await;
    let ticket = h.mirror("PAY-11", "a payout fails").await;

    h.answer(Answer::Unreachable);
    let write = h.comment(&ticket, "never mind").await;
    assert!(flusher::discard(&h.deps, write.id).await.unwrap().is_some());
    assert!(
        flusher::discard(&h.deps, write.id).await.unwrap().is_none(),
        "withdrawing twice changes nothing, and says so"
    );

    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    assert!(h.delivered().is_empty());
    assert_eq!(h.reload(write.id).await.state, WriteState::Discarded);
    assert!(h.verbs().contains(&"discarded".to_owned()));
}

/// Story 15: the user merges the two intentions themselves, and what is sent
/// is the edited text.
#[tokio::test]
async fn an_edited_held_write_sends_what_the_user_wrote() {
    let h = harness().await;
    let pull = mirror_pull(&h, "o/r#12", "Bound the retry jitter", "open").await;

    h.answer(Answer::Unreachable);
    let write = h.comment(&pull, "on it").await;
    mirror_pull(&h, "o/r#12", "Bound the retry jitter", "closed").await;
    h.answer(Answer::Accept);
    h.flush_later().await;
    assert_eq!(h.reload(write.id).await.state, WriteState::Held);

    flusher::amend(
        &h.deps,
        write.id,
        WriteOp::Comment {
            entity: pull.to_string(),
            body: "thanks jonas -- adding the trace".to_owned(),
        },
    )
    .await
    .unwrap()
    .unwrap();

    assert_eq!(
        h.delivered(),
        vec!["thanks jonas -- adding the trace".to_owned()]
    );
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
}

/// Story 93 of spec #808 (issue #822): a commit that lost a race -- the file
/// changed at the source since it was read -- is a **held** write carrying
/// both versions, never a refusal and never an overwrite. The reader's is the
/// payload, theirs the held snapshot, with the version the source holds now.
/// Nothing sends it until the reader acts; *Apply anyway* sends it again
/// against **their** version, which the source then takes; and a file that
/// moved again after the reader looked holds it again.
#[tokio::test]
async fn a_commit_over_a_file_that_moved_is_held_with_both_versions() {
    let h = harness().await;
    let repo = EntityRef::new(&h.source, "tidewater/payout-service");
    h.file_at("b2");

    let write = h.commit_file(&repo, "b1", "mine\n").await;
    let held = h.reload(write.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    let theirs = held.held_snapshot.clone().expect("the held side");
    assert_eq!(theirs["text"], "theirs at b2\n");
    assert_eq!(theirs["base"], "b2");
    assert_eq!(held.payload["CommitFile"]["content"], "mine\n");
    assert_eq!(held.payload["CommitFile"]["base_sha"], "b1");
    assert!(h.verbs().contains(&"held".to_owned()));
    assert!(!h.verbs().contains(&"refused".to_owned()));

    for _ in 0..2 {
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
    }
    assert_eq!(h.reload(write.id).await.state, WriteState::Held);
    assert!(
        h.delivered().is_empty(),
        "a held write waits for the reader"
    );

    // Somebody commits again before the reader decides: what they consent to
    // overwrite is what they saw, so the send against b2 is held on b3.
    h.file_at("b3");
    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .unwrap();
    let again = h.reload(write.id).await;
    assert_eq!(again.state, WriteState::Held);
    assert_eq!(again.payload["CommitFile"]["base_sha"], "b2");
    assert_eq!(again.held_snapshot.as_ref().unwrap()["base"], "b3");

    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
    assert_eq!(h.delivered(), vec!["b3: mine\n".to_owned()]);
}

/// #2935: a form's queued *Save* whose changed field moved on the source
/// since the form was read is held, the source's side naming the field with
/// its value now; *Apply anyway* sends it again with that value as read, so
/// the source takes it, and one that moved again after the reader looked is
/// held again.
#[tokio::test]
async fn a_queued_save_over_a_field_that_moved_is_held_and_sent_against_what_was_seen() {
    let h = harness().await;
    let lane = h.mirror("lane-feeder", "Feeder lane").await;
    h.file_at("35");
    let write = flusher::submit(
        &h.deps,
        &h.source,
        WriteOp::SourceAction {
            entity: lane.to_string(),
            id: "save_lane_settings".to_owned(),
            fields: [
                ("speed".to_owned(), "30".to_owned()),
                (
                    knobas_source::READ_FIELD.to_owned(),
                    r#"{"speed":"25"}"#.to_owned(),
                ),
            ]
            .into(),
        },
    )
    .await
    .unwrap();
    let held = h.reload(write.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    let theirs = held.held_snapshot.clone().expect("the held side");
    assert_eq!(theirs["text"], "Speed limit: 35");
    assert_eq!(theirs["base"], r#"{"speed":"35"}"#);

    h.file_at("40");
    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .unwrap();
    let again = h.reload(write.id).await;
    assert_eq!(
        again.state,
        WriteState::Held,
        "moved again after the reader looked"
    );
    assert_eq!(
        again.payload["SourceAction"]["fields"][knobas_source::READ_FIELD],
        r#"{"speed":"35"}"#
    );

    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .unwrap();
    let sent = h.reload(write.id).await;
    assert_eq!(sent.state, WriteState::Sent, "{sent:?}");
    assert_eq!(
        sent.payload["SourceAction"]["fields"],
        serde_json::json!({ "speed": "30", "knobas:read": r#"{"speed":"40"}"# })
    );
    assert_eq!(h.delivered(), ["save_lane_settings: "]);
}

/// The lane's *Save* with its speed limit changed from `read` to `speed`,
/// as the form queues it.
fn save_speed(lane: &EntityRef, read: &str, speed: &str) -> WriteOp {
    WriteOp::SourceAction {
        entity: lane.to_string(),
        id: "save_lane_settings".to_owned(),
        fields: [
            ("speed".to_owned(), speed.to_owned()),
            (
                knobas_source::READ_FIELD.to_owned(),
                format!(r#"{{"speed":"{read}"}}"#),
            ),
            (
                knobas_source::LABELS_FIELD.to_owned(),
                r#"{"speed":"Speed limit"}"#.to_owned(),
            ),
        ]
        .into(),
    }
}

/// #2966: a second *Save* of a field, queued behind the reader's own first,
/// is made against what the first stores. The form read 25 for both; the
/// first stores 30, so the second says it read 30 and lands.
#[tokio::test]
async fn a_second_save_queued_behind_the_first_lands_once_the_first_has() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-a", "Feeder lane").await;
    h.file_at("25");
    let mut saves = Vec::new();
    for speed in ["30", "35"] {
        let op = save_speed(&lane, "25", speed);
        saves.push(flusher::queue(&h.deps, &h.source, op).await.unwrap().id);
    }
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    assert_eq!(h.reload(saves[0]).await.state, WriteState::Sent);
    let second = h.reload(saves[1]).await;
    assert_eq!(second.state, WriteState::Sent, "{second:?}");
    let handed = h.written.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        handed.values_as_read(),
        Some([("speed".to_owned(), "30".to_owned())].into()),
        "the adapter is told the first's value was read"
    );
}

/// #2966: the first *Save* withdrawn, the second was made against a value
/// the source never took, so it is held with both sides.
#[tokio::test]
async fn a_second_save_whose_first_was_discarded_is_held_with_both_sides() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-b", "Feeder lane").await;
    h.file_at("25");
    let first = flusher::queue(&h.deps, &h.source, save_speed(&lane, "25", "30"))
        .await
        .unwrap();
    let second = flusher::queue(&h.deps, &h.source, save_speed(&lane, "25", "35"))
        .await
        .unwrap();
    flusher::discard(&h.deps, first.id).await.unwrap().unwrap();
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    let held = h.reload(second.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    assert_eq!(held.payload["SourceAction"]["fields"]["speed"], "35");
    let theirs = held.held_snapshot.expect("the held side");
    assert_eq!(theirs["text"], "Speed limit: 25");
    assert!(h.delivered().is_empty());
}

/// #2966, the rewrite's one fail-open, ruled: the first *Save* is withdrawn
/// and somebody else sets its very value at the source. The second was made
/// against that value, so it is sent. The source would end the same had the
/// first stood.
#[tokio::test]
async fn a_withdrawn_save_s_value_set_by_another_hand_is_taken_as_the_reader_s_own() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-e", "Feeder lane").await;
    h.file_at("25");
    let mut saves = Vec::new();
    for speed in ["30", "35"] {
        let op = save_speed(&lane, "25", speed);
        saves.push(flusher::queue(&h.deps, &h.source, op).await.unwrap().id);
    }
    h.file_at("30");
    flusher::discard(&h.deps, saves[0]).await.unwrap().unwrap();
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    let second = h.reload(saves[1]).await;
    assert_eq!(second.state, WriteState::Sent, "{second:?}");
}

/// #2966: a form that stands on a page address rather than an item. Its
/// second *Save* there is made against the first. One on the same path with
/// another view state may be another object's, so it keeps the form's value.
/// The address is the app's own spelling of it, so a renamed key fails here.
#[tokio::test]
async fn a_save_on_an_address_is_made_against_the_same_address_alone() {
    let h = harness().await;
    let save = async |pick: &str, speed: &str| {
        let mut address = knobas_source::page::PageAddress::new("mock:desk", "lanes");
        address.state.insert("pick".into(), vec![pick.into()]);
        let fields = [
            ("speed".to_owned(), speed.to_owned()),
            (
                knobas_source::READ_FIELD.to_owned(),
                r#"{"speed":"25"}"#.to_owned(),
            ),
        ];
        let op =
            WriteOp::source_action_at(&h.source, &address, "save_lane_settings", fields.into());
        let queued = flusher::queue(&h.deps, &h.source, op).await.unwrap();
        let op: WriteOp = serde_json::from_value(queued.payload).unwrap();
        op.values_as_read().unwrap()["speed"].clone()
    };
    assert_eq!(save("feeder", "30").await, "25");
    assert_eq!(save("feeder", "35").await, "30");
    assert_eq!(save("reefer", "40").await, "25", "another view state");
}

/// #2966: two *Save*s of one field queued in one command, in one
/// transaction: the second is made against the first as well.
#[tokio::test]
async fn a_bulk_s_second_save_is_made_against_its_first() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-f", "Feeder lane").await;
    h.file_at("25");
    let mut checked = Vec::new();
    for speed in ["30", "35"] {
        let op = save_speed(&lane, "25", speed);
        let one = flusher::check(&h.deps, &h.source, &op, &checked)
            .await
            .unwrap();
        checked.push(one);
    }
    let queued = flusher::queue_checked(&h.deps, checked).await.unwrap();
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    for write in queued {
        assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
    }
}

/// #2966: a change the mirror sees to the record doesn't hold a *Save* whose
/// adapter compares the values as read.
#[tokio::test]
async fn a_declared_save_is_sent_though_the_mirrored_record_changed() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-c", "Feeder lane").await;
    h.file_at("25");
    let save = flusher::queue(&h.deps, &h.source, save_speed(&lane, "25", "30"))
        .await
        .unwrap();
    h.mirror("lane-2966-c", "Feeder lane, resurfaced").await;
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    let sent = h.reload(save.id).await;
    assert_eq!(sent.state, WriteState::Sent, "{sent:?}");
}

/// #2966: a *Save* the source held as moved, sent again with *Send mine
/// anyway* after the mirror caught up with the source's change, is sent: the
/// reader already agreed to overwrite it.
#[tokio::test]
async fn a_declared_save_sent_anyway_is_not_held_again_by_the_mirror_catching_up() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-d", "Feeder lane").await;
    h.file_at("35");
    let save = flusher::submit(&h.deps, &h.source, save_speed(&lane, "25", "30"))
        .await
        .unwrap();
    assert_eq!(h.reload(save.id).await.state, WriteState::Held);
    h.mirror("lane-2966-d", "Feeder lane at 35").await;
    flusher::apply_anyway(&h.deps, save.id)
        .await
        .unwrap()
        .unwrap();
    let sent = h.reload(save.id).await;
    assert_eq!(sent.state, WriteState::Sent, "{sent:?}");
}

/// #2966: a declared save's queue holds on one thing still, its target
/// leaving the mirror.
#[tokio::test]
async fn a_declared_save_whose_target_left_the_mirror_is_held() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-g", "Feeder lane").await;
    h.file_at("25");
    let save = flusher::queue(&h.deps, &h.source, save_speed(&lane, "25", "30"))
        .await
        .unwrap();
    sqlx::query("delete from sync.item where entity_id = $1")
        .bind(lane.to_string())
        .execute(h.pool())
        .await
        .unwrap();
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    let held = h.reload(save.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    assert_eq!(held.held_snapshot.unwrap()["live"], false);
    assert!(h.delivered().is_empty());
}

/// #2966: the flush asks the source it is about to send to. One built
/// before its adapter was updated compares nothing, whatever the updated
/// adapter's descriptor says, so a save queued by that descriptor is held
/// rather than stored over the change.
#[tokio::test]
async fn a_save_is_held_by_what_the_source_it_is_sent_to_declares() {
    let h = harness().await;
    let lane = h.mirror("lane-2966-i", "Feeder lane").await;
    let save = flusher::queue(&h.deps, &h.source, save_speed(&lane, "25", "30"))
        .await
        .unwrap();
    assert_eq!(
        save.target_snapshot,
        serde_json::json!({ "op": "source_action", "live": true }),
        "queued by the template, which compares it"
    );
    *h.compares_none.lock().unwrap() = true;
    h.mirror("lane-2966-i", "Feeder lane, resurfaced").await;
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    assert_eq!(h.reload(save.id).await.state, WriteState::Held);
    assert!(h.delivered().is_empty());
}

/// #2966: what isn't a declared save with every value as read holds on the
/// whole record as before: an action its adapter doesn't declare, a save
/// without its values as read, and one whose values as read leave a field
/// out. Each is held over a change the mirror saw, and nothing is sent.
#[tokio::test]
async fn every_other_save_is_held_where_the_mirrored_record_changed() {
    let h = harness().await;
    h.file_at("25");
    let berth = |op: &mut String, _: &mut std::collections::BTreeMap<String, String>| {
        "save_berth".clone_into(op);
    };
    type Change = fn(&mut String, &mut std::collections::BTreeMap<String, String>);
    let cases: [(&str, Change); 3] = [
        ("an undeclared action", berth),
        ("no values as read", |_, fields| {
            fields.remove(knobas_source::READ_FIELD);
        }),
        ("a field left out of them", |_, fields| {
            fields.insert("note".to_owned(), "Resurfaced".to_owned());
        }),
    ];
    for (n, (why, change)) in cases.into_iter().enumerate() {
        let key = format!("lane-2966-h{n}");
        let lane = h.mirror(&key, "Feeder lane").await;
        let mut op = save_speed(&lane, "25", "30");
        let WriteOp::SourceAction { id, fields, .. } = &mut op else {
            unreachable!()
        };
        change(id, fields);
        let save = flusher::queue(&h.deps, &h.source, op).await.unwrap();
        h.mirror(&key, "Feeder lane, resurfaced").await;
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
        assert_eq!(h.reload(save.id).await.state, WriteState::Held, "{why}");
    }
    assert!(h.delivered().is_empty());
}

/// #2935: *Apply anyway* writes the source's `base` into a source action's
/// values as read, and only where the payload carries them: a dialog's
/// action the source held as moved is sent again with the fields it had,
/// never handed a `knobas:read` it did not carry.
#[tokio::test]
async fn a_dialog_s_action_held_as_moved_is_sent_again_as_it_was() {
    let h = harness().await;
    let pull = mirror_pull(&h, "o/r#21", "Bound the retry jitter", "open").await;
    h.file_at("b2");
    let write = add_label(&h, &pull, "bug").await;
    let held = h.reload(write.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    assert_eq!(held.held_snapshot.as_ref().unwrap()["base"], "b2");

    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        h.reload(write.id).await.payload["SourceAction"]["fields"],
        serde_json::json!({ "label": "bug" })
    );
}

/// A row no `WriteOp` decodes is refused at its first flush, even over a
/// target that moved: the hold compares the shape the decoded op states, so
/// the decode comes first, and a row that can never be sent is not offered
/// for review as a hold (#1307).
#[tokio::test]
async fn an_undecodable_write_is_refused_rather_than_held() {
    let h = harness().await;
    let ticket = h.mirror("PAY-1307", "a payout fails").await;
    let write = store::queue(
        h.pool(),
        &h.source,
        &ticket,
        "comment",
        serde_json::json!({ "NoSuchOp": { "entity": ticket.to_string() } }),
        serde_json::json!({ "op": "comment", "live": false }),
    )
    .await
    .unwrap();

    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    let refused = h.reload(write.id).await;
    assert_eq!(refused.state, WriteState::Refused);
    assert!(
        refused
            .detail
            .as_deref()
            .is_some_and(|d| d.starts_with("undecodable write")),
        "{:?}",
        refused.detail
    );
    assert!(h.delivered().is_empty());
}

/// Two flushers, one write, one delivery.
///
/// `submit` flushes at once and the scheduler's tick flushes every five
/// seconds, so the two overlapping is ordinary rather than exotic. Both would
/// read the same head write and both would call `Source::write`; the store's
/// state guard stops the second from *settling* the row, but nothing in the
/// store can un-post a comment. A queue that must not lose an edit must not
/// post it twice either.
///
/// The first flusher's write is held on the wire at a door until the second
/// is queued for the source's lock behind it (#1926), so the second has read
/// the write while it was out: the window it would fall into is open by
/// construction rather than for a dwell.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_flushes_of_one_source_deliver_a_write_once() {
    let h = harness().await;
    let ticket = h.mirror("PAY-15", "a payout fails").await;

    h.answer(Answer::Unreachable);
    let write = h.comment(&ticket, "exactly once").await;
    assert_eq!(h.reload(write.id).await.state, WriteState::Pending);

    h.answer(Answer::Accept);
    h.rewind(86_400).await;
    let out = h.door(&ticket);
    let lands = async {
        h.at_a_door(1).await;
        h.queued_for_the_source(1).await;
        out.open();
    };
    let (a, b, ()) = tokio::join!(
        flusher::flush_source(&h.deps, &h.source),
        flusher::flush_source(&h.deps, &h.source),
        lands,
    );
    a.unwrap();
    b.unwrap();

    assert_eq!(
        h.delivered(),
        vec!["exactly once".to_owned()],
        "the second flusher must not repost what the first was already sending"
    );
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
    assert_eq!(
        flusher::waiting_on_source(&h.source),
        0,
        "a flusher that got the lock is no longer counted as waiting for it"
    );
}

/// Issue #336: a create that landed after the user withdrew it is recorded,
/// and the record carries what the source called what it made.
///
/// This is the one moment knobas can know any of it. At discard time the queue
/// cannot tell a write in flight from one never tried -- `discard`'s own doc
/// comment says so, and `attempts` is bumped after the call, never before --
/// so nothing at that end could have said this truthfully. Here the receipt is
/// in hand and the settle has just come back empty, which together mean
/// exactly one thing: the write landed, and the row it belonged to is gone.
///
/// `create_page` is the half where the source names what it made, so the line
/// can point at the page: Confluence answers `WriteReceipt::id`.
#[tokio::test]
async fn a_page_created_after_the_user_withdrew_it_is_recorded_with_its_id() {
    let h = harness().await;
    let parent = h.mirror_page("HOME", "the space home", 4).await;

    h.answer(Answer::Unreachable);
    let write = h.create_page(&parent, "Payout runbook").await;
    assert_eq!(h.reload(write.id).await.state, WriteState::Pending);

    h.answer(Answer::Accept);
    h.receipt(Some("9007"));
    h.interrupt(Interrupt::Withdraw(write.id));
    h.flush_later().await;

    assert_eq!(
        h.delivered(),
        vec!["Payout runbook".to_owned()],
        "the withdrawal must not have stopped the write -- there is no residue \
         to record unless the page was really made"
    );
    assert_eq!(h.reload(write.id).await.state, WriteState::Discarded);

    let line = h.line("unclaimed");
    assert_eq!(line.detail["write_id"], write.id);
    assert_eq!(line.detail["op"], "create_page");
    assert_eq!(line.detail["state"], "discarded");
    assert_eq!(
        line.detail["remote_id"], "9007",
        "the page Confluence made is the one thing knobas can still point at"
    );
    assert_eq!(line.entity_id.as_deref(), Some(parent.to_string().as_str()));
}

/// Issue #1125: a create that reached the source and then timed out is **not
/// sent again by the next tick**. The source made the ticket; nothing said
/// so. The queue holds the write, says it may have been sent and names the
/// source to check, and only *Send again* sends it a second time.
///
/// The control is the same create answered `Unreachable` (the connection
/// never opened): that one waits and goes on its own, which
/// `an_undeliverable_write_is_kept_and_flushes_when_the_source_returns` pins.
#[tokio::test]
async fn a_create_that_landed_and_timed_out_is_held_and_not_sent_again() {
    let h = harness().await;
    let project = EntityRef::new(&h.source, "PAY");

    h.answer(Answer::LandsThenTimesOut);
    let write = h.create_ticket(&project, "SEPA retries double-book").await;
    assert_eq!(h.delivered(), vec!["SEPA retries double-book".to_owned()]);

    let held = h.reload(write.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    let unconfirmed = &held.held_snapshot.as_ref().expect("a held side")["unconfirmed"];
    assert_eq!(unconfirmed["source"], "Fake", "{unconfirmed}");
    assert_eq!(
        unconfirmed["detail"], "unconfirmed: operation timed out",
        "{unconfirmed}"
    );
    assert_eq!(h.line("held").detail["state"], "held");

    // The source is back and would take anything: the queue still sends
    // nothing, on any number of ticks.
    h.answer(Answer::Accept);
    for _ in 0..3 {
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
    }
    assert_eq!(
        h.delivered(),
        vec!["SEPA retries double-book".to_owned()],
        "a write that may have landed must not be sent again on its own"
    );
    assert_eq!(h.reload(write.id).await.state, WriteState::Held);

    // The person checked Jira, found no ticket, and sends it again.
    flusher::apply_anyway(&h.deps, write.id)
        .await
        .unwrap()
        .expect("held");
    assert_eq!(h.delivered().len(), 2, "{:?}", h.delivered());
    assert_eq!(h.reload(write.id).await.state, WriteState::Sent);
}

/// **#1821.** A create the server hung up on before answering is held, not
/// refused: the server read it whole, so the ticket may stand at the source.
/// Before, the transport's status-less `Protocol` read as the source refusing
/// the write, and a ticket that landed showed as one that never would.
#[tokio::test]
async fn a_create_the_server_hung_up_on_is_held_not_refused() {
    let h = harness().await;
    let project = EntityRef::new(&h.source, "PAY");

    h.answer(Answer::HungUpOn);
    let write = h.create_ticket(&project, "SEPA retries double-book").await;

    let held = h.reload(write.id).await;
    assert_eq!(held.state, WriteState::Held, "{held:?}");
    assert_eq!(held.wait_reason, None, "{held:?}");
    let unconfirmed = &held.held_snapshot.as_ref().expect("a held side")["unconfirmed"];
    assert_eq!(unconfirmed["source"], "Fake", "{unconfirmed}");

    h.answer(Answer::Accept);
    for _ in 0..3 {
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
    }
    assert_eq!(
        h.delivered(),
        vec!["SEPA retries double-book".to_owned()],
        "a create that may have landed is not sent again on its own"
    );
}

/// #1628, SYNC-1: a write whose credential was refused is not sent again by
/// the flushes after it, however long ago the refusal was. Re-sending a dead
/// credential on a timer is how an instance with a login-failure lockout
/// locks the account the user is about to re-enter.
///
/// The fake dwells, as a real source does, so each flush that sends spends
/// time the count would show.
#[tokio::test]
async fn a_write_whose_credential_was_rejected_is_not_sent_again_by_the_next_flushes() {
    let h = harness().await;
    let ticket = h.mirror("PAY-40", "a payout fails").await;
    *h.dwell.lock().unwrap() = std::time::Duration::from_millis(20);

    h.answer(Answer::Unauthorized);
    let write = h.comment(&ticket, "after the password expired").await;
    assert_eq!(
        h.reload(write.id).await.wait_reason,
        Some(WaitReason::Unauthorized)
    );
    assert_eq!(h.asked(), 1, "submit tries the write once");

    h.answer(Answer::Accept);
    for _ in 0..2 {
        // Not a matter of the ladder: a day later it is still not owed.
        h.rewind(86_400).await;
        flusher::flush_source(&h.deps, &h.source).await.unwrap();
    }
    assert_eq!(h.asked(), 1, "no flush re-sends a rejected credential");
    assert_eq!(h.reload(write.id).await.state, WriteState::Pending);
}

// -- moves (ADR-0054): a move compares the ticket's status ---------------------

/// A ticket in the mirror as a Jira sync writes it: its status at
/// `fields.status.name`, its comments in `body_text`.
async fn mirror_ticket(h: &Harness, key: &str, status: &str, body: &str) -> EntityRef {
    let entity = EntityRef::new(&h.source, key);
    sqlx::query(
        "insert into knobas.entity (id, kind, title) values ($1,'ticket','a ticket')
         on conflict (id) do nothing",
    )
    .bind(entity.to_string())
    .execute(h.pool())
    .await
    .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload)
         values ($1,$2,'ticket','a ticket',$3,$4)
         on conflict (entity_id) do update
            set body_text = excluded.body_text, payload = excluded.payload",
    )
    .bind(entity.to_string())
    .bind(&h.source)
    .bind(body)
    .bind(serde_json::json!({ "fields": { "status": { "name": status }, "comment": body } }))
    .execute(h.pool())
    .await
    .unwrap();
    entity
}

/// The mirrored ticket's status, as a refresh after a move writes it.
async fn set_status(pool: &sqlx::PgPool, entity: &str, status: &str) {
    sqlx::query(
        "update sync.item
            set payload = jsonb_set(payload, '{fields,status,name}', to_jsonb($2::text))
          where entity_id = $1",
    )
    .bind(entity)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

async fn move_to(h: &Harness, ticket: &EntityRef, status: &str) -> store::QueuedWrite {
    flusher::queue(
        &h.deps,
        &h.source,
        WriteOp::Transition {
            entity: ticket.to_string(),
            status: status.to_owned(),
        },
    )
    .await
    .unwrap()
}

/// A colleague's comment synced between the queue and the flush does not
/// hold a move: it compares the status alone (ADR-0054). Under the whole
/// record (#43) it held.
#[tokio::test]
async fn a_comment_synced_before_the_flush_does_not_hold_a_move() {
    let h = harness().await;
    let ticket = mirror_ticket(&h, "PAY-60", "To Do", "it fails").await;
    let queued = move_to(&h, &ticket, "In Progress").await;
    assert_eq!(queued.target_snapshot["text"], "To Do");

    mirror_ticket(&h, "PAY-60", "To Do", "it fails\n\njonas: me too").await;
    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    assert_eq!(h.delivered(), vec!["move: In Progress".to_owned()]);
    assert_eq!(h.reload(queued.id).await.state, WriteState::Sent);
}

/// Two moves of one ticket queued while the source is away both go when it
/// is back, though the first one's refresh reaches the mirror before the
/// second is sent: the second carries the first's status as `after`.
#[tokio::test]
async fn two_moves_queued_while_the_source_is_away_both_go() {
    let h = harness().await;
    let ticket = mirror_ticket(&h, "PAY-62", "To Do", "").await;
    h.answer(Answer::Unreachable);
    let first = move_to(&h, &ticket, "In Progress").await;
    let second = move_to(&h, &ticket, "In Review").await;
    assert_eq!(first.target_snapshot.get("after"), None);
    assert_eq!(
        second.target_snapshot["after"],
        serde_json::json!(["In Progress"])
    );

    h.answer(Answer::Accept);
    *h.interrupt.lock().unwrap() = Some(Interrupt::Lands(None));
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    assert_eq!(
        h.delivered(),
        vec!["move: In Progress".to_owned(), "move: In Review".to_owned()],
        "both moves go, in order"
    );
    assert_eq!(h.reload(first.id).await.state, WriteState::Sent);
    assert_eq!(h.reload(second.id).await.state, WriteState::Sent);
}

/// Two moves of one ticket queued **in one command** (#2797) are as two
/// queued back to back: the second carries the first's status as `after`,
/// though the first was not a row when the second was checked, and both go
/// in order.
#[tokio::test]
async fn two_moves_of_one_ticket_queued_in_one_command_both_go() {
    let h = harness().await;
    let ticket = mirror_ticket(&h, "PAY-63", "To Do", "").await;
    h.answer(Answer::Unreachable);
    let mut checked = Vec::new();
    for status in ["In Progress", "In Review"] {
        let op = WriteOp::Transition {
            entity: ticket.to_string(),
            status: status.to_owned(),
        };
        let write = flusher::check(&h.deps, &h.source, &op, &checked)
            .await
            .unwrap();
        checked.push(write);
    }
    let queued = flusher::queue_checked(&h.deps, checked).await.unwrap();
    assert_eq!(queued[0].target_snapshot.get("after"), None);
    assert_eq!(
        queued[1].target_snapshot["after"],
        serde_json::json!(["In Progress"])
    );

    h.answer(Answer::Accept);
    *h.interrupt.lock().unwrap() = Some(Interrupt::Lands(None));
    flusher::flush_source(&h.deps, &h.source).await.unwrap();

    assert_eq!(
        h.delivered(),
        vec!["move: In Progress".to_owned(), "move: In Review".to_owned()],
        "both moves go, in order"
    );
}

/// Writes queued in one command are **all queued or none** (#2797): an
/// insert that fails part-way leaves no row of the ones before it. The
/// second write's source id carries a NUL, which a PostgreSQL `text` column
/// refuses, so its insert fails after the first one's.
#[tokio::test]
async fn writes_queued_in_one_command_are_all_queued_or_none() {
    let h = harness().await;
    let ticket = mirror_ticket(&h, "PAY-64", "To Do", "").await;
    let mut checked = Vec::new();
    for source in [h.source.clone(), format!("{}\u{0}", h.source)] {
        let op = WriteOp::Comment {
            entity: ticket.to_string(),
            body: "a comment".to_owned(),
        };
        let write = flusher::check(&h.deps, &source, &op, &checked)
            .await
            .unwrap();
        checked.push(write);
    }
    flusher::queue_checked(&h.deps, checked)
        .await
        .expect_err("the second insert fails");
    let rows: i64 =
        sqlx::query_scalar("select count(*) from knobas.write_queue where entity_id = $1")
            .bind(ticket.to_string())
            .fetch_one(h.pool())
            .await
            .unwrap();
    assert_eq!(rows, 0, "the first write is not left queued alone");
}

/// **No writes in one command is no rows** (#2797): the empty list answers
/// nothing and queues nothing.
#[tokio::test]
async fn no_writes_queued_in_one_command_are_no_rows() {
    let h = harness().await;
    let queued = flusher::queue_checked(&h.deps, Vec::new()).await.unwrap();
    assert!(queued.is_empty(), "{queued:?}");
    let rows: i64 =
        sqlx::query_scalar("select count(*) from knobas.write_queue where source_id = $1")
            .bind(&h.source)
            .fetch_one(h.pool())
            .await
            .unwrap();
    assert_eq!(rows, 0);
}

/// A ticket whose declared status resolves nothing: the move compares the
/// whole record (ADR-0007), so a comment holds it, as before ADR-0054.
#[tokio::test]
async fn a_move_on_a_ticket_with_no_status_holds_on_the_whole_record() {
    let h = harness().await;
    let ticket = h.mirror("PAY-65", "it fails").await;
    let queued = move_to(&h, &ticket, "Done").await;
    assert!(
        queued.target_snapshot.get("payload").is_some(),
        "the whole record"
    );

    h.mirror("PAY-65", "it fails\n\njonas: me too").await;
    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    assert_eq!(h.reload(queued.id).await.state, WriteState::Held);
}

/// A move queued before ADR-0054 carries the whole record as its snapshot.
/// Its status is read from that record: unchanged, it is sent though the
/// ticket took a comment; changed, it is held.
#[tokio::test]
async fn a_move_queued_on_the_whole_record_is_compared_on_its_status() {
    let h = harness().await;
    let whole = |status: &str| {
        serde_json::json!({
            "op": "transition", "live": true, "title": "a ticket", "text": "",
            "item_updated_at": null,
            "payload": { "fields": { "status": { "name": status }, "comment": "" } },
        })
    };
    let calm = mirror_ticket(&h, "PAY-66", "To Do", "").await;
    let moved = mirror_ticket(&h, "PAY-67", "To Do", "").await;
    let mut rows = Vec::new();
    for ticket in [&calm, &moved] {
        let op = WriteOp::Transition {
            entity: ticket.to_string(),
            status: "Done".to_owned(),
        };
        rows.push(
            store::queue(
                h.pool(),
                &h.source,
                ticket,
                "transition",
                serde_json::to_value(&op).unwrap(),
                whole("To Do"),
            )
            .await
            .unwrap(),
        );
    }
    mirror_ticket(&h, "PAY-66", "To Do", "a comment later").await;
    set_status(h.pool(), &moved.to_string(), "In Review").await;

    h.answer(Answer::Accept);
    flusher::flush_source(&h.deps, &h.source).await.unwrap();
    assert_eq!(h.reload(rows[0].id).await.state, WriteState::Sent);
    assert_eq!(h.reload(rows[1].id).await.state, WriteState::Held);
}
