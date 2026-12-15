//! The decisions the write queue's IPC surface makes: what an *amendment* is
//! allowed to change (issue #42, story 15), and what a **new** write has to be
//! before it is queued at all (issue #43).
//!
//! Everything else in `commands::sources`'s queue block is a three-line
//! forward to `knobas_core::write_queue` or `knobas_sync::write_queue`, which
//! have their own batteries. This does not forward, so it lives here where a
//! test can reach it -- a `#[tauri::command]` cannot be called from one.

use knobas_core::write_queue::{QueuedWrite, WriteState};
use knobas_source::WriteOp;
use knobas_sync::scheduler::Scheduler;

use crate::IpcError;

/// Queue an outbound write and try to deliver it (issue #43), **waiting for
/// the attempt**.
///
/// Since issue #752 the `submit_write` command does not come here: it calls
/// [`submit_in_background`], which answers once the row is queued. This stays
/// for the callers that go looking for what their write made right after it
/// -- the standup protocol's page, an action item's ticket, start-work's
/// branch and pull request -- and so need the attempt behind them first.
///
/// `payload` is a serialized `knobas_source::WriteOp` -- the same shape
/// `pending_writes` hands back and `amend` takes -- rather than a typed
/// argument, on #42's ratified reasoning: `WriteOp` grows per milestone
/// (ADR-0006), and typing the argument would drag the SPI's enum onto the IPC
/// surface and make every growth an IPC change.
///
/// **The source is the entity's namespace**, not a separate argument.
/// Interfaces §4.1 makes the instance id and the `EntityRef` namespace the same
/// string, so a second argument could only ever agree with the id or
/// contradict it -- and a contradiction would route a write at a source the
/// target does not belong to. There is one answer, so it is read rather than
/// asked for.
///
/// Refused before anything is queued:
///
/// * a payload that is not a write op -- so an unreadable one is `invalid` at
///   the button rather than an undecodable row discovered at flush time;
/// * a target that is not an entity id, which nothing could ever deliver;
/// * a **source that is not configured**. Without this the write would queue
///   and wait forever with `no source with id ...` as its reason, which reads
///   as a source that is down rather than one that does not exist;
/// * an op the source's adapter does not declare. The adapter would refuse it
///   anyway -- battery clause 5 -- but only after a row was queued, a flush
///   was attempted and a refusal was recorded. `write_ops` is what the UI
///   renders its action bar from, so an op absent from it is one that should
///   never have been offered (story 13), and saying so at the call is the
///   difference between an interface that lies and one that does not.
///   A keychain that will not open says nothing about what the instance
///   offers, so an op the kind's roles allow is queued then (#1944);
/// * a source action the adapter declares **direct only** (#2882), which a
///   form sends directly and nothing queues;
/// * a `CreateMonitor` whose name has a create on its way to the same source
///   (#1959, `assets::newest_create_on_its_way`), one held as unconfirmed
///   included (#1966): Uptime Kuma takes a second monitor of a name it has.
///
/// # Errors
///
/// [`IpcError`] with `invalid` for a payload that is not a write op or names
/// an op the source does not declare, `not_found` for a source that is not
/// configured, `conflict` for a `CreateMonitor` whose monitor is already on
/// its way (#1959), `internal` if the queue's own writes fail, and `not_ready` if
/// the quit's grace ran out while the write was at the source (#1932).
pub async fn submit(
    state: &crate::sources::SourcesState,
    payload: serde_json::Value,
) -> Result<QueuedWrite, IpcError> {
    let (queued, _) = queue(state, payload).await?;
    flush(state, queued.id).await?;
    Ok(queued)
}

/// Queue an outbound write and **answer at once**; the send happens in the
/// background (issue #752). What the `submit_write` command does.
///
/// Everything [`submit`] refuses is refused here too, before the answer: the
/// checks and the row are local, and they are the only things between the
/// reader pressing *Comment* and the dialog closing. The send -- the remote
/// call, a merge's bounded retry (#721) -- is [`flush`], spawned onto the
/// runtime with a copy of the state; the re-read of the mirror when it lands
/// is [`after_landing`]'s, as for every send.
///
/// **The queue's rules hold.** The spawned flush is `flush_entity_of`, the
/// scheduler's flush narrowed to this write's entity (#1797): one write of a source at a time (its per-source lock, re-read
/// under it, #1629), each entity's writes in the order they were queued, a
/// moved target held, a refusal recorded. Two writes queued back to back
/// spawn two flushes; they take turns at the lock, and neither sends a write
/// the other has already tried. The source's other writes are the flush
/// task's. A flush that fails here is logged, and the tick tries again within
/// seconds -- the row is the record, not this task.
///
/// The settle is announced as every queue transition is, on `activity:new`,
/// with the write's id in `detail.write_id`: that is what the shell waits for
/// to re-read the view.
///
/// # Errors
///
/// As [`submit`], all of them before anything is sent.
pub async fn submit_in_background(
    state: &crate::sources::SourcesState,
    payload: serde_json::Value,
) -> Result<QueuedWrite, IpcError> {
    let (queued, source_id) = queue(state, payload).await?;
    send_in_background(state, source_id, queued.id);
    Ok(queued)
}

/// [`submit_in_background`], and once the write has been sent and the source
/// re-read, a link from what it made to `ticket` (#984: *Link to <job>* on
/// *New branch…*, *Link the PR to <key>* on the compare page).
///
/// What a `CreateBranch` or `CreatePullRequest` makes has no id until the
/// source mints one and a sync brings it in (#707), so the link waits for
/// both. Since #1050 the wait is the row's, not this task's: the ticket is
/// held on the write ([`hold_arrival_link`]) and resolved by
/// [`link_arrivals`] after the send's own re-read and after every later sync
/// of the source ([`ArrivalLinks`]). So a write that waits (its source down,
/// a held write released later) is linked when it lands on a later tick, a
/// restart in between loses nothing, and a refused or discarded write links
/// nothing.
///
/// # Errors
///
/// As [`arrival_linkable`], then as [`submit`], all of them before anything
/// is sent.
pub async fn submit_linked_in_background(
    state: &crate::sources::SourcesState,
    payload: serde_json::Value,
    ticket: String,
) -> Result<QueuedWrite, IpcError> {
    arrival_linkable(&state.pool, &payload, &ticket).await?;
    let (queued, source_id) = queue(state, payload).await?;
    hold_arrival_link(&state.pool, queued.id, &ticket).await?;
    send_in_background_then(
        state,
        source_id.clone(),
        queued.id,
        source_id.clone(),
        move |state| async move {
            resolve_arrivals(&state.pool, state.registry.as_ref(), &source_id).await;
        },
    );
    Ok(queued)
}

/// Store `ticket` on write `write_id` as the job that what the write makes is
/// linked to once it arrives (#1050): `knobas.write_queue.link_to`, resolved
/// by [`link_arrivals`].
///
/// # Errors
///
/// `internal` if the write fails.
pub async fn hold_arrival_link(
    pool: &sqlx::PgPool,
    write_id: i64,
    ticket: &str,
) -> Result<(), IpcError> {
    sqlx::query("update knobas.write_queue set link_to = $2 where id = $1")
        .bind(write_id)
        .bind(ticket)
        .execute(pool)
        .await
        .map_err(IpcError::internal)?;
    Ok(())
}

/// How long after a write was sent its link is still looked for. A branch of
/// that name turning up later than this is not taken for what the write made.
pub(crate) const ARRIVAL_PATIENCE: &str = "7 days";

/// Resolve the links `source_id`'s sent writes still owe (#1050): each one
/// whose branch or pull request the mirror now holds is linked to its ticket
/// ([`link_on_arrival`]) and stops owing. Answers the entities linked.
///
/// A write that has not been sent keeps its intent: it may still land (a
/// refused one the reader edits and sends included, whose link then follows
/// the edited write). An intent is dropped, linking nothing, when the write is
/// discarded, when its ticket has left the mirror, or when it was sent more
/// than [`ARRIVAL_PATIENCE`] ago. Dropped once drawn, too, so a link the
/// reader removes is not drawn again by the next sync.
///
/// # Errors
///
/// `internal` if a read or a write fails.
pub async fn link_arrivals(
    pool: &sqlx::PgPool,
    declarations: &knobas_core::payload::Declarations,
    source_id: &str,
) -> Result<Vec<String>, IpcError> {
    sqlx::query(
        "update knobas.write_queue w set link_to = null
          where w.source_id = $1 and w.link_to is not null
            and (w.state = 'discarded'
                 or (w.state = 'sent' and w.settled_at < now() - $2::interval)
                 or not exists (select 1 from knobas.entity e where e.id = w.link_to))",
    )
    .bind(source_id)
    .bind(ARRIVAL_PATIENCE)
    .execute(pool)
    .await
    .map_err(IpcError::internal)?;
    let owed: Vec<(i64, String)> = sqlx::query_as(
        "select id, link_to from knobas.write_queue
          where source_id = $1 and link_to is not null and state = 'sent'
          order by id",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await
    .map_err(IpcError::internal)?;
    let mut linked = Vec::new();
    for (write_id, ticket) in owed {
        if let Some(made) = link_on_arrival(pool, declarations, write_id, &ticket).await? {
            sqlx::query("update knobas.write_queue set link_to = null where id = $1")
                .bind(write_id)
                .execute(pool)
                .await
                .map_err(IpcError::internal)?;
            linked.push(made);
        }
    }
    Ok(linked)
}

/// [`link_arrivals`] with the source's declarations read first, best effort:
/// logged, never raised, since nothing waits on it and the next sync tries
/// again.
pub(crate) async fn resolve_arrivals(
    pool: &sqlx::PgPool,
    registry: &dyn knobas_sync::scheduler::AdapterRegistry,
    source_id: &str,
) {
    let linked = async {
        let declarations = crate::sources::paths::declared_paths(pool, registry).await?;
        link_arrivals(pool, &declarations, source_id).await
    };
    match linked.await {
        Ok(made) if !made.is_empty() => {
            tracing::debug!(source = source_id, ?made, "linked on arrival");
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(source = source_id, %error, "a link on arrival failed"),
    }
}

/// The scheduler's events, and after every run of a source ends, that
/// source's owed links resolved ([`link_arrivals`], #1050). Wraps the events
/// `sources::start` hands the scheduler, so a write that lands on any later
/// tick is linked by the first sync that brings in what it made. Every event
/// is passed on unchanged.
pub struct ArrivalLinks<E> {
    inner: E,
    pool: sqlx::PgPool,
    registry: std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    /// The scheduler's background set, which a resolution goes into so the
    /// quit waits for it (#1633). Handed in rather than read off the
    /// scheduler, which is built after its events are.
    background: knobas_sync::background::Background,
}

impl<E> ArrivalLinks<E> {
    pub fn new(
        inner: E,
        pool: sqlx::PgPool,
        registry: std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
        background: knobas_sync::background::Background,
    ) -> ArrivalLinks<E> {
        ArrivalLinks {
            inner,
            pool,
            registry,
            background,
        }
    }
}

impl<E: knobas_sync::scheduler::SyncEvents> knobas_sync::scheduler::SyncEvents for ArrivalLinks<E> {
    fn sync_state(&self, status: knobas_sync::SourceSyncStatus) {
        if !status.running {
            let pool = self.pool.clone();
            let registry = std::sync::Arc::clone(&self.registry);
            let source_id = status.source_id.clone();
            // Refused once the quit has begun: the next sync resolves it.
            // After a run, for the run: any request it sends yields to a
            // person's, as the run's own did (the priority lane, 2026-11-13).
            self.background.spawn(knobas_http::on_lane(
                knobas_http::Lane::Background,
                async move {
                    resolve_arrivals(&pool, registry.as_ref(), &source_id).await;
                },
            ));
        }
        self.inner.sync_state(status);
    }
    fn source_health(&self, health: knobas_sync::CredentialHealth) {
        self.inner.source_health(health);
    }
    fn activity_new(&self, row: knobas_core::activity::ActivityRow) {
        self.inner.activity_new(row);
    }
    fn write_landed(&self, write: &QueuedWrite) {
        self.inner.write_landed(write);
    }
    fn refresh_ended(&self, ended: &knobas_sync::scheduler::RefreshEnded) {
        self.inner.refresh_ended(ended);
    }
    fn looking_again(&self, looking: &knobas_sync::scheduler::LookingAgain) {
        self.inner.looking_again(looking);
    }
    fn write_unread(&self, unread: &knobas_sync::scheduler::WriteUnread) {
        self.inner.write_unread(unread);
    }
    // The files pass's index and progress, passed on wherever this wrapper
    // sits in the stack (`tests/it/files_on_sync.rs`).
    fn files(&self) -> Option<knobas_sync::code_files::Files> {
        self.inner.files()
    }
    fn code_files(&self, progress: &knobas_sync::code_files::FilesProgress) {
        self.inner.code_files(progress);
    }
}

/// Whether `payload` may carry a link on arrival to `ticket` (#984): a
/// `CreateBranch`, a `CreatePullRequest` or a `CreatePage` (#1121), the
/// writes that make something a job reaches, or a `CreateTicket`, linked to
/// the failed run it was filed from (#1451); and an entity the mirror holds,
/// since `create_link` refuses an end it does not hold.
///
/// # Errors
///
/// `invalid` for a payload whose op draws no link on arrival, or a ticket that is
/// not an entity id; `not_found` for a ticket the mirror does not hold;
/// `internal` if the read fails.
pub async fn arrival_linkable(
    pool: &sqlx::PgPool,
    payload: &serde_json::Value,
    ticket: &str,
) -> Result<(), IpcError> {
    let op: WriteOp = serde_json::from_value(payload.clone())
        .map_err(|error| IpcError::invalid(format!("not a write operation: {error}")))?;
    if op.delivery().link.is_none() {
        return Err(IpcError::invalid(format!(
            "only a new branch, pull request, page or ticket is linked once it arrives, not {:?}",
            op.identifier()
        )));
    }
    knobas_core::entity::EntityRef::parse(ticket).map_err(IpcError::invalid)?;
    let held: Option<String> = sqlx::query_scalar("select id from knobas.entity where id = $1")
        .bind(ticket)
        .fetch_optional(pool)
        .await
        .map_err(IpcError::internal)?;
    if held.is_none() {
        return Err(IpcError::not_found(format!(
            "{ticket} is not in the mirror, so nothing can be linked to it"
        )));
    }
    Ok(())
}

/// Link what write `write_id` made to `ticket`, once it has: the branch a
/// sent `CreateBranch` named, or the pull request a sent `CreatePullRequest`'s
/// receipt named ([`entity_named`], #1949; the one open from its head into its
/// base where the source named none, #1952), as the mirror holds them (#984), or the page a
/// sent `CreatePage` made, by the id its settle stamped
/// (`docs::created_page`, #1121), or the ticket a sent `CreateTicket` filed
/// ([`ticket_filed`], #1451), drawn as the relation its op's `delivery()` states. Answers
/// the entity linked, or `None` where the write was not sent or what it made
/// is not mirrored yet.
///
/// The look-ups are start work's own (`start_work::queue`): the branch by its
/// name in the repository, the pull request open from the head into the base
/// (a merged or closed one there is not this write's). The link is the
/// `related` one the key in a branch's name proposes (`branch_name_key`), so a proposal already
/// raised is confirmed rather than doubled; one already drawn is drawn.
///
/// # Errors
///
/// `internal` if a read or the link write fails.
pub async fn link_on_arrival(
    pool: &sqlx::PgPool,
    declarations: &knobas_core::payload::Declarations,
    write_id: i64,
    ticket: &str,
) -> Result<Option<String>, IpcError> {
    let Some(write) = knobas_core::write_queue::get(pool, write_id).await? else {
        return Ok(None);
    };
    if write.state != WriteState::Sent {
        return Ok(None);
    }
    let op: WriteOp = serde_json::from_value(write.payload).map_err(IpcError::internal)?;
    let repo_of =
        |entity: &str| knobas_core::entity::EntityRef::parse(entity).map_err(IpcError::internal);
    // The relation is the op's own to state (`WriteOp::delivery`); an op that
    // draws no link on arrival has none to resolve.
    let Some(link) = op.delivery().link else {
        return Ok(None);
    };
    let made = match &op {
        WriteOp::CreateBranch { entity, name, .. } => {
            crate::start_work::queue::branch_named(pool, &repo_of(entity)?, name).await?
        }
        WriteOp::CreatePage { .. } => crate::docs::created_page(pool, write_id).await?,
        WriteOp::CreateTicket { title, .. } => {
            ticket_filed(pool, write_id, &write.source_id, title, write.queued_at).await?
        }
        WriteOp::CreatePullRequest {
            entity, head, base, ..
        } => match entity_named(pool, write_id, crate::start_work::queue::KIND_PR).await? {
            Named::Made(named) => named,
            Named::Nothing => match crate::start_work::queue::pull_request_on_head(
                pool,
                declarations,
                &repo_of(entity)?,
                head,
                base,
            )
            .await?
            {
                crate::start_work::PullRequestOnHead::Open(id) => Some(id),
                _ => None,
            },
        },
        _ => None,
    };
    let Some(made) = made else {
        return Ok(None);
    };
    crate::protocol::draw_link(pool, &made, ticket, link.relation()).await?;
    Ok(Some(made))
}

/// How long before a write was queued the source may have stamped the ticket
/// it made: the machine's clock and the source's do not agree to the second.
const CLOCK_SLACK: &str = "5 minutes";

/// The ticket a sent `CreateTicket` made (#1451): the one its receipt named
/// ([`ticket_named`], #1754), or, where the source named none, the newest
/// ticket in `source_id` titled `title` that the source changed after the
/// write was queued at `queued`, within [`CLOCK_SLACK`].
///
/// The title is the fallback only, for a write the source answered without a
/// key (one sent before Jira's receipt named it, or an adapter whose receipt
/// is empty). A ticket of the same title the source last changed before the
/// write was queued is somebody else's -- a title the reader made generic,
/// filed before -- never this one.
///
/// **What the title cannot do.** It matches free prose: two creates of one
/// title queued within the window, or somebody filing the same summary by hand
/// in it, can answer the other's ticket. That is why it is only the fallback.
///
/// **The one title rule** (#1958). A run's *Create ticket* is resolved here by
/// [`link_on_arrival`], and an action item's by
/// `commands::entity::action_item_ticket_inner`, and since #1951 both resolve
/// the same row: two rules would give two answers, and which one won would
/// depend on which reader asked first.
pub(crate) async fn ticket_filed(
    pool: &sqlx::PgPool,
    write_id: i64,
    source_id: &str,
    title: &str,
    queued: chrono::DateTime<chrono::Utc>,
) -> Result<Option<String>, IpcError> {
    if let Named::Made(named) = ticket_named(pool, write_id).await? {
        return Ok(named);
    }
    sqlx::query_scalar(
        "select entity_id from sync.live_item
          where source_id = $1 and kind = 'ticket' and title = $2
            and item_updated_at >= $3 - $4::interval
          order by item_updated_at desc, entity_id
          limit 1",
    )
    .bind(source_id)
    .bind(title)
    .bind(queued)
    .bind(CLOCK_SLACK)
    .fetch_optional(pool)
    .await
    .map_err(IpcError::internal)
}

/// What a sent create's receipt said about the entity it made.
#[derive(Debug, PartialEq, Eq)]
pub enum Named {
    /// The source named what it made: its entity id once the mirror holds it,
    /// `None` until a sync brings it in. A named entity is waited for, never
    /// looked for by a field another one may share (a title, a head).
    Made(Option<String>),
    /// The source named nothing, so only such a field can find it.
    Nothing,
}

/// The ticket write `write_id` made, by the key its receipt named (#1754):
/// [`entity_named`] for a `ticket`.
pub(crate) async fn ticket_named(pool: &sqlx::PgPool, write_id: i64) -> Result<Named, IpcError> {
    entity_named(pool, write_id, "ticket").await
}

/// The entity of kind `kind` write `write_id` made, by the id its receipt
/// named (#1754, #1949).
///
/// The settle stamps a receipt's id on `knobas.write_queue.remote_id`, and a
/// create's id is its entity's local part: Jira answers the key (`PAY-342`),
/// Gitea `owner/repo/issues/<n>` for an issue and `owner/repo#<n>` for a pull
/// request. So the entity is `<source_id>:<remote_id>` as `docs::created_page`
/// resolves a page, and it is taken only while the mirror holds it as a live
/// item of `kind`.
///
/// # Errors
///
/// `internal` if a read fails.
pub(crate) async fn entity_named(
    pool: &sqlx::PgPool,
    write_id: i64,
    kind: &str,
) -> Result<Named, IpcError> {
    let stamped: Option<(String, Option<String>)> =
        sqlx::query_as("select source_id, remote_id from knobas.write_queue where id = $1")
            .bind(write_id)
            .fetch_optional(pool)
            .await
            .map_err(IpcError::internal)?;
    let Some((source_id, Some(remote))) = stamped else {
        return Ok(Named::Nothing);
    };
    let mirrored = sqlx::query_scalar(
        "select entity_id from sync.live_item where entity_id = $1 and kind = $2",
    )
    .bind(format!("{source_id}:{remote}"))
    .bind(kind)
    .fetch_optional(pool)
    .await
    .map_err(IpcError::internal)?;
    Ok(Named::Made(mirrored))
}

/// [`deliver`] spawned onto the scheduler's background set with a copy of the
/// state: the send behind [`submit_in_background`]'s answer, and behind a
/// worklog's (#775).
///
/// **Not spawned once the quit has begun** (#1633, ruling B1): the row is
/// queued and stays pending, and the next start's tick sends it. A send
/// spawned before is awaited by the quit, under the scheduler's grace, before
/// the pool closes.
pub(crate) fn send_in_background(state: &crate::sources::SourcesState, source_id: String, id: i64) {
    spawn_send(state, source_id, id, |_| async {});
}

/// [`send_in_background`], and then, once the mirror has been re-read for the
/// write, `then` -- in the same spawned task (#779). The re-read is
/// [`sync_after_write`]'s: the landed write's own follow-up, waited out, so
/// its refresh is not queued behind a run this task started (#2115).
///
/// For the callers that go looking for what their write made: the standup
/// protocol's page and an action item's ticket have an address only once a
/// sync has seen them, so the link they owe is looked for after that read
/// rather than by the command, which has already answered. `then` is only
/// the first look: the page's link is reconciled on every read of the
/// protocol, and the ticket's is owed on the row (`link_to`), drawn by
/// [`link_arrivals`] or the protocol's read once the ticket is mirrored
/// (#1951).
///
/// Not spawned once the quit has begun, as [`send_in_background`] is not;
/// `then` is then not run either, as after a send that fails.
pub(crate) fn send_in_background_then<F, Fut>(
    state: &crate::sources::SourcesState,
    source_id: String,
    id: i64,
    reread: String,
    then: F,
) where
    F: FnOnce(crate::sources::SourcesState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    spawn_send(state, source_id, id, move |state| async move {
        sync_after_write(&state, &reread).await;
        then(state).await;
    });
}

/// The two above: [`deliver`] on the scheduler's background set, and once the
/// write went, `after`. Refused, and logged, once the quit has begun.
fn spawn_send<F, Fut>(state: &crate::sources::SourcesState, source_id: String, id: i64, after: F)
where
    F: FnOnce(crate::sources::SourcesState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let task = state.clone();
    let spawned = state.scheduler.background().spawn(async move {
        if let Err(error) = deliver(&task, id).await {
            tracing::warn!(
                source = %source_id,
                write_id = id,
                %error,
                "the background send of a queued write failed; the scheduler's tick retries it"
            );
            return;
        }
        // Refused: what the page was told the credential may write may be
        // wrong, so its kept grants go (`live::GRANTS_FRESH`).
        let refused: Option<String> =
            sqlx::query_scalar("select state from knobas.write_queue where id = $1")
                .bind(id)
                .fetch_optional(&task.pool)
                .await
                .ok()
                .flatten();
        if refused.as_deref() == Some("refused") {
            task.live.forget_grants(&source_id);
        }
        after(task).await;
    });
    if !spawned {
        tracing::info!(
            write_id = id,
            "knobas is quitting: the write waits for the next start"
        );
    }
}

/// [`submit`]'s first half: everything it decides, and the row, **without
/// trying to deliver it**.
///
/// Split out for one caller, `crate::time::worklog` (issue #280), and for one
/// reason: a worklog's local copy has to exist, carrying this row's id, before
/// the flush can settle the write -- because settling is what stamps Jira's
/// worklog id onto that copy, and it stamps by that id.
/// `knobas_sync::write_queue::queue` records the whole of the reasoning; the
/// pair is `queue`, then the copy, then [`flush`].
///
/// The source id comes back with the row because the caller needs it for
/// [`flush`] and it was already worked out here -- reading it out of the
/// entity id a second time would be a second answer to a settled question.
///
/// # Errors
///
/// As [`submit`].
pub(crate) async fn queue(
    state: &crate::sources::SourcesState,
    payload: serde_json::Value,
) -> Result<(QueuedWrite, String), IpcError> {
    let (op, source_id) =
        submittable(&state.pool, &state.secrets, &state.registry, payload).await?;
    let queued = knobas_sync::write_queue::queue(state.scheduler.deps(), &source_id, op)
        .await
        .map_err(IpcError::internal)?;
    Ok((queued, source_id))
}

/// Several writes queued **in one command** (#2797): what the `submit_writes`
/// command does, before the sends. A bulk action is one write for each item,
/// and a bulk of fifty is never half queued.
///
/// Every write is checked first, in the order given, as [`queue`] checks one
/// ([`submittable`], then `knobas_sync::write_queue::check`); then all are
/// queued in one transaction (`knobas_sync::write_queue::queue_checked`).
/// Each is its own row against its own target, so it is ordered, held,
/// withdrawn and sent as a write queued alone. Two writes to one target in
/// the same command are as two queued back to back: the second counts the
/// first as on its way, and a second create of one monitor is refused as
/// [`submittable`] refuses one already queued (#1959).
///
/// No writes is no rows.
///
/// # Errors
///
/// The first write that fails its check refuses the whole command, with its
/// own code and reason, the message led by its place in the list
/// (`write 2 of 3: …`), and nothing is queued. `internal` if the queue's own
/// writes fail, and then nothing is queued either.
pub async fn queue_all(
    state: &crate::sources::SourcesState,
    payloads: Vec<serde_json::Value>,
) -> Result<Vec<QueuedWrite>, IpcError> {
    let count = payloads.len();
    let deps = state.scheduler.deps();
    let mut checked = Vec::with_capacity(count);
    let mut creates: Vec<(String, String)> = Vec::new();
    for (at, payload) in payloads.into_iter().enumerate() {
        let placed = |error: IpcError| IpcError {
            message: format!("write {} of {count}: {}", at + 1, error.message),
            ..error
        };
        let (op, source_id) = submittable(&state.pool, &state.secrets, &state.registry, payload)
            .await
            .map_err(placed)?;
        if let WriteOp::CreateMonitor { name, .. } = &op {
            let create = (source_id.clone(), name.clone());
            if creates.contains(&create) {
                return Err(placed(IpcError::conflict(format!(
                    "a monitor named {name:?} is created earlier in the same command"
                ))));
            }
            creates.push(create);
        }
        let write = knobas_sync::write_queue::check(deps, &source_id, &op, &checked)
            .await
            .map_err(|error| placed(IpcError::internal(error)))?;
        checked.push(write);
    }
    knobas_sync::write_queue::queue_checked(deps, checked)
        .await
        .map_err(IpcError::internal)
}

/// [`queue_all`], then each write sent in the background as
/// [`submit_in_background`] sends one, answering once the rows exist: the
/// `submit_writes` command. Each send is its write's own, so each row echoes
/// on its own on `activity:new` (`detail.write_id`): *queued*, then *sent*,
/// *held*, *waiting* or *refused*.
///
/// # Errors
///
/// As [`queue_all`], all of them before anything is sent.
pub async fn submit_all_in_background(
    state: &crate::sources::SourcesState,
    payloads: Vec<serde_json::Value>,
) -> Result<Vec<QueuedWrite>, IpcError> {
    let queued = queue_all(state, payloads).await?;
    for write in &queued {
        send_in_background(state, write.source_id.clone(), write.id);
    }
    Ok(queued)
}

/// *Flush now* from the queue panel: what the `flush_writes` command does.
/// One source, or every source when `source_id` is `None`.
///
/// Sends each head write once whatever it waits on, a refused credential
/// included (#1628) -- the tick never re-sends one of those --
/// through [`knobas_sync::write_queue::flush_now`].
///
/// # Errors
///
/// `internal`, naming the source, if the queue's own reads or writes fail. A
/// source that still cannot take the write is not an error.
pub async fn flush_now(
    state: &crate::sources::SourcesState,
    source_id: Option<String>,
) -> Result<(), IpcError> {
    in_the_set(&state.scheduler, |scheduler| async move {
        knobas_sync::write_queue::flush_now(scheduler.deps(), source_id.as_deref())
            .await
            .map_err(|error| match source_id {
                Some(id) => IpcError::internal(error).with_source(id),
                None => IpcError::internal(error),
            })
    })
    .await
}

/// A flush a command waits on, run in the scheduler's background set and
/// awaited there (#1932): the quit waits for its write on the wire under the
/// same grace as a background send's, so the `sent` mark lands before the
/// pool closes, and a write still at the source when the grace ends is cut
/// and held as one the source may have. Outside the set the quit did not
/// wait, the pool closed under the write, and the next start sent it again.
/// `flush` is handed a copy of the scheduler to run on.
///
/// **Once the quit has begun** the set takes nothing, and `flush` runs here
/// instead, outside it. That is safe for a flush and nothing else: every
/// flush stops before its next write once the quit has begun (#1924), so it
/// sends nothing and only changes rows, a statement each. A command during
/// the quit therefore answers as it did before: the row changes as asked and
/// waits, pending, for the next start.
///
/// # Errors
///
/// What `flush` answers; `not_ready` if the quit's grace ran out while it was
/// still sending; `internal` if it ended without an answer otherwise (a
/// panic).
async fn in_the_set<F, Fut>(scheduler: &Scheduler, flush: F) -> Result<(), IpcError>
where
    F: FnOnce(Scheduler) -> Fut,
    Fut: std::future::Future<Output = Result<(), IpcError>> + Send + 'static,
{
    let (tell, answer) = tokio::sync::oneshot::channel();
    let flush = flush(scheduler.clone());
    let task = async move {
        let _ = tell.send(flush.await);
    };
    if let Err(task) = scheduler.background().try_spawn(task) {
        task.await;
    }
    answer.await.unwrap_or_else(|_| {
        Err(if scheduler.is_shutting_down() {
            IpcError::not_ready(
                "knobas quit while the write was at the source; it is held until \
                 you have checked the source",
            )
        } else {
            IpcError::internal("the write's send ended without an answer")
        })
    })
}

/// [`submit`]'s second half, and the worklog's awaited delivery's: [`deliver`]
/// in the scheduler's background set, waited for there ([`in_the_set`], #1932).
///
/// # Errors
///
/// As [`deliver`], or `not_ready` if the quit's grace ran out while the write
/// was at the source.
pub(crate) async fn flush(
    state: &crate::sources::SourcesState,
    write_id: i64,
) -> Result<(), IpcError> {
    let task = state.clone();
    in_the_set(&state.scheduler, move |_| async move {
        deliver(&task, write_id).await
    })
    .await
}

/// Send the write's entity in queue order
/// (`knobas_sync::write_queue::flush_entity_of`, #1797). Both callers run it in
/// the background set: [`flush`], which waits for it (and, once the quit has
/// begun, runs it where it is), and [`spawn_send`], which does not wait. What
/// follows a write that lands is [`after_landing`]'s, as on every send path.
///
/// # Errors
///
/// As [`submit`]. A source that cannot take the write is **not** an error --
/// that is what the queue is for.
async fn deliver(state: &crate::sources::SourcesState, write_id: i64) -> Result<(), IpcError> {
    knobas_sync::write_queue::flush_entity_of(state.scheduler.deps(), write_id)
        .await
        .map_err(IpcError::internal)
}

/// Everything [`submit`] decides before a row exists, as one function so a
/// test can reach it: a `#[tauri::command]` cannot be called from one, and
/// neither can a path that needs a running scheduler.
///
/// Answers the decoded op and the source that owes it.
///
/// # Errors
///
/// As [`submit`].
pub(crate) async fn submittable(
    pool: &sqlx::PgPool,
    secrets: &std::sync::Arc<dyn knobas_secrets::SecretStore>,
    registry: &std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry>,
    payload: serde_json::Value,
) -> Result<(WriteOp, String), IpcError> {
    let mut op: WriteOp = serde_json::from_value(payload)
        .map_err(|error| IpcError::invalid(format!("not a write operation: {error}")))?;
    let entity = knobas_core::entity::EntityRef::parse(op.target())
        .map_err(|error| IpcError::invalid(error.to_string()))?;

    let source = knobas_sync::config::get(pool, &entity.namespace)
        .await
        .map_err(IpcError::internal)?
        .ok_or_else(|| {
            IpcError::not_found(format!(
                "{} names source {:?}, which is not configured",
                entity, entity.namespace
            ))
        })?;

    // **What the adapter kind offers, plus what this instance offers.**
    //
    // The template is what `list_adapters` serves and what most action bars
    // are rendered from, and for every source but one it is the whole answer.
    // It is also the half that must stay: it needs no secret, and a write for
    // a source whose credential is gone is exactly one the queue should be
    // keeping rather than one this should refuse for want of a keychain entry.
    //
    // Since issue #452 it is no longer the whole answer. An Uptime Kuma's
    // `pause_monitor` is a property of the *instance* -- it exists only when
    // that source's keychain item carries an account -- so a check against the
    // template alone would refuse every pause the Monitors tab correctly
    // offered. The union is what keeps both readings: an op is refused here
    // only when **neither** the kind nor the instance has ever heard of it,
    // which is the case this refusal exists for (story 13: an op absent from
    // `write_ops` is one that should never have been offered).
    //
    // **A keychain that would not open is no answer about the instance**
    // (#1944). The instance half is then every write the kind's roles say a
    // source filling them may offer (`knobas_source::role`), which for a Kuma
    // is its pause, resume and create. The write is queued, and the flush
    // waits the keychain out on the sync's ladder (#1741). If the instance
    // turns out not to offer it, the flush refuses it there by name against
    // the built source's own descriptor, before any adapter sees it (battery
    // clause 5, held by the queue since #1950). An op no instance of the kind
    // could offer is still refused here.
    let template = registry
        .descriptors()
        .into_iter()
        .find(|d| d.adapter_kind == source.adapter_kind)
        .ok_or_else(|| {
            IpcError::internal(format!(
                "source {:?} is a {:?}, which no compiled-in adapter answers to",
                source.id, source.adapter_kind
            ))
        })?;
    // **A write pressed on a page's address** (#2749): the page must be one
    // the source's adapter brings, the address goes to the adapter as a read
    // of it is handed (only the keys its page names), and the target is the
    // address's own under the source, so the queue orders it by the place.
    // **A direct-only action is never queued** (spec #2879, #2882): a form
    // sends it directly, and a queued one would rest in the queue with every
    // value it carries.
    if let WriteOp::SourceAction { id, .. } = &op
        && template.direct_only(id)
    {
        return Err(IpcError::invalid(format!(
            "source {:?} declares the source action {id:?} direct only: it is sent directly, never \
             queued",
            source.id
        )));
    }
    let pressed_on = op.address();
    if let WriteOp::SourceAction {
        entity: target,
        fields,
        ..
    } = &mut op
        && fields.contains_key(knobas_source::ADDRESS_FIELD)
    {
        let address = pressed_on.ok_or_else(|| {
            IpcError::invalid(format!(
                "the field {:?} of a write to {target:?} holds no page address",
                knobas_source::ADDRESS_FIELD
            ))
        })?;
        let page = template
            .roles
            .iter()
            .find(|claim| claim.role == address.page)
            .and_then(|claim| claim.page.as_ref())
            .ok_or_else(|| {
                IpcError::invalid(format!(
                    "source {:?} has no page {:?} to write to",
                    source.id, address.page
                ))
            })?;
        let address = address.kept(&page.state_keys);
        let wanted = address.target(&source.id);
        if *target != wanted {
            return Err(IpcError::invalid(format!(
                "a write pressed on {:?} targets {wanted:?}, not {target:?}",
                address.path
            )));
        }
        fields.insert(
            knobas_source::ADDRESS_FIELD.to_owned(),
            knobas_source::address_field(&address),
        );
    }
    let (instance, reasons) =
        match crate::sources::crud::instance_offers(secrets, registry, &source).await {
            crate::sources::crud::InstanceOffers::Ops(ops, reasons) => (ops, reasons),
            crate::sources::crud::InstanceOffers::KeychainSilent => {
                (role_writes(&template), std::collections::BTreeMap::new())
            }
        };
    let mut declared = template.write_ops;
    for offered in instance {
        if !declared.contains(&offered) {
            declared.push(offered);
        }
    }
    if !declared.iter().any(|o| o == op.identifier()) {
        // In the instance's words where it gives a reason a person can act
        // on (#2663): the account to add, the permission to allow.
        if let Some(reason) = reasons.get(op.identifier()) {
            return Err(IpcError::invalid(format!(
                "source {:?} does not offer {:?}: {reason}",
                source.id,
                op.identifier()
            )));
        }
        return Err(IpcError::invalid(format!(
            "source {:?} does not offer {:?} -- it offers {declared:?}",
            source.id,
            op.identifier()
        )));
    }
    // **A monitor already on its way is not created twice** (#1959). Uptime
    // Kuma takes a second monitor of a name it has, and the row a create
    // leaves on *Assets nothing watches* stays until the poll mirrors the
    // monitor, so a second press, or the asset pane's retry, would make two.
    // A create held as unconfirmed may have landed, so it is on its way too
    // until the reader sends it again or discards it (#1966). Drift holds and
    // refused creates are not on their way: the reader's retry goes.
    if let WriteOp::CreateMonitor { name, .. } = &op
        && let Some(write) = crate::assets::newest_create_on_its_way(pool, &source.id, name).await?
    {
        let source_name = &source.display_name;
        let id = write.id;
        return Err(IpcError::conflict(if write.may_have_landed() {
            format!(
                "a monitor named {name:?} may already be in {source_name}: it was sent and \
                 got no answer (write {id}). Check {source_name}, then send it again or \
                 discard it in the write queue"
            )
        } else {
            format!(
                "a monitor named {name:?} is already on its way to {source_name} (write {id}); \
                 it attaches once the next poll mirrors it"
            )
        }));
    }
    Ok((op, source.id))
}

/// Every write the roles `descriptor` claims say a source filling them may
/// offer (`knobas_source::role`): what an instance of the kind can offer at
/// most, for when the instance itself could not be asked (#1944).
fn role_writes(descriptor: &knobas_source::SourceDescriptor) -> Vec<String> {
    descriptor
        .roles
        .iter()
        .filter_map(|claim| knobas_source::role::minimum(&claim.role))
        .flat_map(|minimum| minimum.writes.iter().map(|&op| op.to_owned()))
        .collect()
}

/// **What follows a write that reached `sent`** (#2094), whichever path sent
/// it: a submit and its background and linked variants, the scheduler's
/// flush tick, *Flush now*, *Apply anyway*, an amendment. This is the one
/// place that decides it; [`FollowLandings`] brings every landed write here.
///
/// First a **refresh** of the item the write made or wrote to
/// ([`read_back`], ADR-0031), so the mirror holds it as the source does
/// before any run starts, its links on arrival drawn and the shell told
/// ([`crate::sources::refresh::refresh`]). A source whose adapter does not
/// offer the read is not refreshed. Then a run of the write's source that
/// **began after the write**, waited for ([`Scheduler::sync_after_write`]),
/// for what the write changed elsewhere (story 15); a run already in flight,
/// which began before the write, does not stand in for it. Where the item
/// read back has not come to rest (a build the write queued), it is read on
/// until it rests beside that run ([`super::follow_run`], the read-back
/// follow).
///
/// A failure of either is logged and dropped: the write **landed**, and
/// reporting the follow-up read's failure as the write's would tell the user
/// their edit did not go when it did. A failed refresh still leaves the run,
/// and the next scheduled sync re-reads the source either way.
pub(crate) async fn after_landing(
    scheduler: &Scheduler,
    write: &QueuedWrite,
) -> Vec<super::effects::EffectRead> {
    // A write to a page's address (#2749) has no item to read back, follow
    // or look at again: its target is a place, which the mirror holds no
    // record of. The page that pressed it reads the address every 2 s for
    // 20 s once it landed (ADR-0066, the watch's follow); the run of its
    // source still follows, for what it moved among the source's items.
    if serde_json::from_value::<WriteOp>(write.payload.clone())
        .is_ok_and(|op| op.address().is_some())
    {
        if let Err(error) = scheduler.sync_after_write(&write.source_id).await {
            tracing::warn!(
                source = %write.source_id,
                write_id = write.id,
                %error,
                "a write to a page's address landed but the mirror could not be re-read for it"
            );
        }
        return Vec::new();
    }
    let entity = read_back(&scheduler.deps().pool, write).await;
    let refresh = crate::sources::refresh::refresh(
        scheduler,
        &entity,
        Some(write.id),
        knobas_sync::refresh::Lock::Wait,
    );
    tokio::pin!(refresh);
    // The read-back asks for the lock first; once it waits, a run that may
    // stand aside is stopped, so Postgres hands the lock to the read-back and
    // a run started in the gap queues behind it (ADR-0031 as amended
    // 2026-11-24). A read-back that never waits (nothing in flight, a kind the
    // adapter does not read) stops nothing.
    let refreshed = tokio::select! {
        biased;
        refreshed = &mut refresh => refreshed,
        () = stand_aside_once_waiting(scheduler, &write.source_id, write.id) => refresh.await,
    };
    if let Err(error) = &refreshed {
        tracing::warn!(
            source = %write.source_id,
            write_id = write.id,
            entity = %entity,
            %error,
            "a write landed but its item could not be refreshed"
        );
    }
    let item = super::effects::EffectAnswer::of(refreshed);
    // An item it was read back by that has not come to rest (a build it
    // started, a transfer still moving) is read on until it rests, beside
    // the run that follows the write (ADR-0031 as amended 2026-12-07,
    // #2804): that run catches the item where it stands then, and the next
    // scheduled one is minutes away.
    let followed =
        super::follow_run::follow_if_unrested(scheduler, &write.source_id, &entity).await;
    // What else the write moved, as its op declares it, each read at its own
    // source before the run (ADR-0064): the run reads only the write's own
    // source, takes minutes at size, and stands aside for a later write.
    let op = serde_json::from_value::<WriteOp>(write.payload.clone()).ok();
    let declared = op.as_ref().map_or(&[][..], WriteOp::effects);
    let effects = super::effects::read(scheduler, write, &entity, declared).await;
    // What it could not read back is said, not waited on in silence, before
    // the run that follows begins (ADR-0064 rule 3, #2596).
    let pool = &scheduler.deps().pool;
    let by_hand = knobas_sync::config::syncs_by_hand(pool, &write.source_id)
        .await
        .unwrap_or(false);
    let said = super::effects::Said {
        source: &write.source_id,
        by_hand,
        own_action: matches!(op, Some(WriteOp::SourceAction { .. })),
    };
    let unsaid = super::effects::unsaid(&entity, &item, &effects, said);
    if let Some(unread) = super::effects::tell(pool, write, &entity, unsaid).await {
        scheduler.deps().events.write_unread(&unread);
    }
    // What the source does after the write (CI queues a build, the forge
    // finishes the merge, a bot comments, automation transitions a ticket) is
    // looked for on a short, bounded schedule, beside the run: the item and
    // its linked tickets, and the repository of a write that moves a branch
    // (ADR-0064 rule 2, #2585, #2595).
    super::look_again::after_write(scheduler, write, &entity, declared, followed).await;
    if let Err(error) = scheduler.sync_after_write(&write.source_id).await {
        tracing::warn!(
            source = %write.source_id,
            write_id = write.id,
            %error,
            "a write landed but the mirror could not be re-read for it"
        );
    }
    effects
}

/// How long a landed write's read-back is watched for its wait on the run's
/// lock before nothing is stopped: building the source (its keychain read)
/// comes first.
const ASIDE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);

/// Stop the run of `write`'s source in flight, where one that may stand
/// aside goes and the read-back's ask for the lock is waiting on it
/// ([`Scheduler::stand_aside`]); answers once that is done or given up on.
pub(super) async fn stand_aside_once_waiting(
    scheduler: &Scheduler,
    source_id: &str,
    write_id: i64,
) {
    if !scheduler.may_stand_aside(source_id).await {
        return;
    }
    let pool = &scheduler.deps().pool;
    let started = std::time::Instant::now();
    while started.elapsed() < ASIDE_PATIENCE {
        let waiting: Result<bool, sqlx::Error> = sqlx::query_scalar(
            "select exists (select 1 from pg_locks where locktype = 'advisory' and not granted)",
        )
        .fetch_one(pool)
        .await;
        if matches!(waiting, Ok(true)) {
            if scheduler.stand_aside(source_id, write_id).await {
                tracing::info!(
                    source = %source_id,
                    write_id,
                    "a run stood aside so the landed write's read-back went first"
                );
            }
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// The item a landed write is read back by: the one it made, when its op's
/// receipt names an entity ([`WriteOp::receipt_names_an_entity`]) and the
/// settle stamped that id on the row, and otherwise the one it was made
/// against, the queue's target (a comment's ticket or page, a create's
/// parent).
async fn read_back(pool: &sqlx::PgPool, write: &QueuedWrite) -> String {
    let names_what_it_made = serde_json::from_value::<WriteOp>(write.payload.clone())
        .is_ok_and(|op| op.receipt_names_an_entity());
    if names_what_it_made {
        let stamped: Result<Option<Option<String>>, sqlx::Error> =
            sqlx::query_scalar("select remote_id from knobas.write_queue where id = $1")
                .bind(write.id)
                .fetch_optional(pool)
                .await;
        match stamped {
            Ok(Some(Some(remote))) => return format!("{}:{remote}", write.source_id),
            Ok(_) => {}
            Err(error) => tracing::warn!(
                write_id = write.id,
                %error,
                "the id the write made could not be read; its target is refreshed instead"
            ),
        }
    }
    write.entity_id.clone()
}

/// The scheduler's events, and for every write that lands,
/// [`after_landing`] in the scheduler's background set, so the quit waits for
/// it. Every event is passed on unchanged. Put on by
/// [`crate::sources::start_scheduler`], the one way the app starts a
/// scheduler.
pub(crate) struct FollowLandings {
    inner: std::sync::Arc<dyn knobas_sync::scheduler::SyncEvents>,
    /// The scheduler these events belong to, set once it has started. Weak,
    /// since the scheduler holds its events.
    scheduler_slot: SchedulerSlot,
    /// The landed writes whose [`after_landing`] has not ended, counted per
    /// source: what [`sync_after_write`] waits out (#2115).
    following: Following,
    /// The written items being read until they rest, of any kind that comes
    /// to rest ([`super::follow_run`], #2804). Not counted in `following`:
    /// the run after a write does not wait for an item to rest.
    follows: super::follow_run::ItemFollows,
    /// The scopes looked at again after a branch moved
    /// ([`super::look_again`], #2585).
    lookouts: super::look_again::Lookouts,
}

/// How many landed writes of each source are still being followed: counted up
/// by [`FollowLandings::write_landed`] **inside the flush that sent the
/// write**, before the flush returns, and down when that write's
/// [`after_landing`] ends (or never starts, once the quit has begun). So a
/// caller whose send has just returned finds its own write counted, with no
/// moment between the two in which it is not.
#[derive(Clone, Default)]
struct Following(
    std::sync::Arc<tokio::sync::watch::Sender<std::collections::HashMap<String, usize>>>,
);

impl Following {
    /// The counter of the scheduler's [`FollowLandings`], or `None` for a
    /// scheduler not started by [`crate::sources::start_scheduler`], which
    /// follows nothing.
    fn of(scheduler: &Scheduler) -> Option<Following> {
        scheduler
            .deps()
            .events
            .as_any()?
            .downcast_ref::<FollowLandings>()
            .map(|events| events.following.clone())
    }

    /// Count one landed write of `source` as followed until the answer drops.
    fn count(&self, source: &str) -> Followed {
        self.0
            .send_modify(|counts| *counts.entry(source.to_owned()).or_default() += 1);
        Followed {
            following: self.clone(),
            source: source.to_owned(),
        }
    }

    /// Wait until no landed write of `source` is being followed. Answers
    /// whether one was when this asked.
    ///
    /// Not this caller's write alone: a source that keeps landing writes
    /// keeps the count up, and the wait lasts as long as they do. A write
    /// another flusher was still sending when this caller's flush read the
    /// queue may not be counted yet; the caller then runs as before.
    async fn wait_out(&self, source: &str) -> bool {
        let mut counts = self.0.subscribe();
        let in_flight = |counts: &std::collections::HashMap<String, usize>| {
            counts.get(source).is_some_and(|&n| n > 0)
        };
        if !in_flight(&counts.borrow_and_update()) {
            return false;
        }
        // This holds a sender (`self`), so the wait ends only on the count.
        let _ = counts.wait_for(|counts| !in_flight(counts)).await;
        true
    }
}

/// One landed write being followed; counted down when dropped.
struct Followed {
    following: Following,
    source: String,
}

impl Drop for Followed {
    fn drop(&mut self) {
        self.following.0.send_modify(|counts| {
            if let Some(n) = counts.get_mut(&self.source) {
                *n -= 1;
                if *n == 0 {
                    counts.remove(&self.source);
                }
            }
        });
    }
}

/// Where [`FollowLandings`] finds its scheduler once it has started.
pub(crate) type SchedulerSlot =
    std::sync::Arc<std::sync::OnceLock<knobas_sync::scheduler::WeakScheduler>>;

impl FollowLandings {
    /// `inner`, followed, and the slot to put the scheduler in once it has
    /// started: until then a landed write is followed by nothing.
    pub(crate) fn wrap(
        inner: std::sync::Arc<dyn knobas_sync::scheduler::SyncEvents>,
    ) -> (FollowLandings, SchedulerSlot) {
        let scheduler_slot = SchedulerSlot::default();
        let slot = std::sync::Arc::clone(&scheduler_slot);
        (
            FollowLandings {
                inner,
                scheduler_slot,
                following: Following::default(),
                follows: super::follow_run::ItemFollows::default(),
                lookouts: super::look_again::Lookouts::default(),
            },
            slot,
        )
    }
}

impl FollowLandings {
    /// The items being followed ([`super::follow_run`]).
    pub(crate) fn follows(&self) -> super::follow_run::ItemFollows {
        self.follows.clone()
    }

    /// The scopes looked at again ([`super::look_again`]).
    pub(crate) fn lookouts(&self) -> super::look_again::Lookouts {
        self.lookouts.clone()
    }
}

impl knobas_sync::scheduler::SyncEvents for FollowLandings {
    fn sync_state(&self, status: knobas_sync::SourceSyncStatus) {
        // A run that ended `ok` and wrote something may have found a branch
        // moved by a push knobas did not make: its repository is looked at
        // again on the bounded schedule (ADR-0064 rule 2, #2585).
        if !status.running
            && status.last_outcome == Some(knobas_sync::SyncOutcome::Ok)
            && let Some(scheduler) = self.scheduler_slot.get().and_then(|weak| weak.upgrade())
        {
            let (task, source) = (scheduler.clone(), status.source_id.clone());
            let changed = status.last_changed != Some(false);
            scheduler.background().spawn(async move {
                super::look_again::after_run(&task, &source, changed).await;
            });
        }
        self.inner.sync_state(status);
    }
    fn source_health(&self, health: knobas_sync::CredentialHealth) {
        self.inner.source_health(health);
    }
    fn activity_new(&self, row: knobas_core::activity::ActivityRow) {
        self.inner.activity_new(row);
    }
    fn write_landed(&self, write: &QueuedWrite) {
        // The page that made it reads its echo back behind its views: as a
        // person's read for a while (`live::note_write`, the ux16 overs pass).
        crate::sources::live::note_write(&write.entity_id);
        if let Some(scheduler) = self.scheduler_slot.get().and_then(|weak| weak.upgrade()) {
            let (task, landed) = (scheduler.clone(), write.clone());
            // Counted before the flush that sent it returns, and until the
            // follow-up ends. Refused once the quit has begun, which drops
            // the task and the count with it: the next start's scheduled
            // sync reads the source.
            let followed = self.following.count(&write.source_id);
            let spawned = scheduler.background().spawn(async move {
                after_landing(&task, &landed).await;
                drop(followed);
            });
            if !spawned {
                tracing::info!(
                    write_id = write.id,
                    "knobas is quitting: the landed write is read back at the next start"
                );
            }
        }
        self.inner.write_landed(write);
    }
    fn refresh_ended(&self, ended: &knobas_sync::scheduler::RefreshEnded) {
        self.inner.refresh_ended(ended);
    }
    fn looking_again(&self, looking: &knobas_sync::scheduler::LookingAgain) {
        self.inner.looking_again(looking);
    }
    fn write_unread(&self, unread: &knobas_sync::scheduler::WriteUnread) {
        self.inner.write_unread(unread);
    }
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
    // The files pass's index and its progress (the everything-search
    // decisions, D7), from `FilesOnSync` inside. This wrapper is the
    // outermost the scheduler holds, and a method it leaves out answers the
    // trait's default: the pass never ran in the app until these two were
    // passed on (the ux26 boot check, `tests/it/files_on_sync.rs`).
    fn files(&self) -> Option<knobas_sync::code_files::Files> {
        self.inner.files()
    }
    fn code_files(&self, progress: &knobas_sync::code_files::FilesProgress) {
        self.inner.code_files(progress);
    }
}

/// Replace a held or refused write's payload with one the user has just
/// written, then try to send it.
///
/// # Errors
///
/// `invalid` if `payload` is not a write op, or names a different op or target
/// from the row it is amending; `not_found` if no write carries `id`;
/// `conflict` if the write has already settled; `not_ready` if the quit's
/// grace ran out while the write was at the source.
pub async fn amend(
    scheduler: &Scheduler,
    id: i64,
    payload: serde_json::Value,
) -> Result<(), IpcError> {
    let deps = scheduler.deps();
    // Decoded before it is stored, so a payload the SPI cannot read is a
    // refusal the user sees now rather than an undecodable row discovered at
    // flush time, against a source, with the edit already lost from the box.
    let op: WriteOp = serde_json::from_value(payload)
        .map_err(|error| IpcError::invalid(format!("not a write operation: {error}")))?;

    let existing = knobas_core::write_queue::get(&deps.pool, id)
        .await?
        .ok_or_else(|| IpcError::not_found(format!("no queued write with id {id}")))?;
    check(&existing, &op)?;

    // The amendment and its send, in the background set (#1932): the send is
    // one a person waits on, as *Send mine anyway*'s is.
    in_the_set(scheduler, |scheduler| async move {
        knobas_sync::write_queue::amend(scheduler.deps(), id, op)
            .await
            .map_err(IpcError::internal)?
            .map(|_| ())
            .ok_or_else(|| IpcError::conflict(format!("write {id} has already settled")))
    })
    .await
}

/// *Send mine anyway* (story 13): release held write `id` and send it, in
/// the scheduler's background set, waited for there ([`in_the_set`], #1932).
///
/// # Errors
///
/// `conflict` if the write is not held; `internal` if the queue's own reads
/// or writes fail; `not_ready` if the quit's grace ran out while the write
/// was at the source.
pub async fn apply_anyway(scheduler: &Scheduler, id: i64) -> Result<(), IpcError> {
    in_the_set(scheduler, |scheduler| async move {
        knobas_sync::write_queue::apply_anyway(scheduler.deps(), id)
            .await
            .map_err(IpcError::internal)?
            .map(|_| ())
            .ok_or_else(|| IpcError::conflict(format!("write {id} is no longer held")))
    })
    .await
}

/// What an amendment may not change: the operation, and the target.
///
/// Both refusals are structural rather than defensive. A queued write holds a
/// **place in its entity's queue** and a **snapshot of that entity** taken when
/// it was made; an amendment that changed either would inherit an ordering
/// guarantee and a hold comparison that were established for a different
/// write. Turning a comment into a transition, or repointing it at another
/// ticket, is a *new* write -- and queueing one is how to make it.
///
/// It is also the only guard between an edit box and `WriteOp`: the payload
/// arrives as a `serde_json::Value` the webview has been holding, so "the same
/// write, edited" has to be checked rather than assumed.
fn check(existing: &knobas_core::write_queue::QueuedWrite, op: &WriteOp) -> Result<(), IpcError> {
    if op.identifier() != existing.op {
        return Err(IpcError::invalid(format!(
            "write {} is a {:?}, not a {:?} -- queue a new write instead",
            existing.id,
            existing.op,
            op.identifier()
        )));
    }
    let target = op.target();
    if target != existing.entity_id {
        return Err(IpcError::invalid(format!(
            "write {} targets {:?}, not {:?} -- queue a new write instead",
            existing.id, existing.entity_id, target
        )));
    }
    Ok(())
}

/// **Wait until the mirror can hold what was just written** (issue #289): for
/// a caller about to *look for what its write created*, once its send has
/// returned.
///
/// **The landed write's own follow-up first** (#2115). Every write that lands
/// is followed by [`after_landing`]: a refresh of its item, then a run of its
/// source that began after it. Where a landed write of the source is still
/// being followed, this waits for that to end ([`Following`]) and starts
/// nothing: a run of its own beside the follow-up could take the run lock
/// first, and the refresh, which never overlaps a run (ADR-0031), would wait
/// that whole run out, its item and links on arrival with it. The write is
/// counted inside the flush that sent it, so a caller whose send landed it
/// always finds it here.
///
/// **Otherwise a run of its own**, waited for: the write's follow-up had
/// already ended, the write did not land, or the scheduler follows nothing.
/// [`Scheduler::sync_after_write`](knobas_sync::scheduler::Scheduler::sync_after_write)
/// is where that lives -- including the reason one wait is not enough (#358).
///
/// A failure to trigger, or to wait, is **not** an error: it leaves a mirror
/// that may be behind, which every caller of this already has to handle --
/// there is no link yet, and the next read draws it. Logged and dropped
/// rather than raised, exactly as [`after_landing`] does with its own: nothing here
/// reaches the caller, and a warning is what makes a source that could not be
/// re-read visible to whoever is reading the log.
pub(crate) async fn sync_after_write(state: &crate::sources::SourcesState, source_id: &str) {
    if let Some(following) = Following::of(&state.scheduler)
        && following.wait_out(source_id).await
    {
        return;
    }
    if let Err(error) = state.scheduler.sync_after_write(source_id).await {
        tracing::warn!(
            source = source_id,
            %error,
            "a write landed but the mirror could not be re-read for it"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IpcErrorCode;

    fn queued(op: &str, entity: &str) -> knobas_core::write_queue::QueuedWrite {
        knobas_core::write_queue::QueuedWrite {
            id: 7,
            source_id: "jira".to_owned(),
            entity_id: entity.to_owned(),
            op: op.to_owned(),
            payload: serde_json::json!({}),
            target_snapshot: serde_json::json!({}),
            state: knobas_core::write_queue::WriteState::Held,
            wait_reason: None,
            detail: None,
            queued_at: "2026-12-01T12:00:00Z"
                .parse::<chrono::DateTime<chrono::Utc>>()
                .unwrap(),
            attempted_at: None,
            attempts: 0,
            held_snapshot: None,
            settled_at: None,
            source_enabled: true,
        }
    }

    fn comment(entity: &str, body: &str) -> WriteOp {
        WriteOp::Comment {
            entity: entity.to_owned(),
            body: body.to_owned(),
        }
    }

    /// Editing the text is the whole point, and it is allowed.
    #[test]
    fn the_same_write_with_different_words_is_an_amendment() {
        let existing = queued("comment", "jira:PAY-231");
        assert!(check(&existing, &comment("jira:PAY-231", "merged")).is_ok());
    }

    /// Repointing it is not. The write would inherit another entity's place in
    /// the queue and a snapshot taken of the first one.
    #[test]
    fn an_amendment_may_not_move_the_write_to_another_target() {
        let existing = queued("comment", "jira:PAY-231");
        let error = check(&existing, &comment("jira:PAY-999", "merged")).unwrap_err();
        assert_eq!(error.code, IpcErrorCode::Invalid);
        assert!(error.message.contains("PAY-999"), "{}", error.message);
    }

    /// Nor may it change the operation. Written against a row whose `op` is
    /// one the SPI does not define yet, because that is the shape the check
    /// has to survive when `WriteOp` grows (ADR-0006): the comparison is
    /// against the *stored* identifier, not against a table of known ops.
    #[test]
    fn an_amendment_may_not_change_the_operation() {
        let existing = queued("transition", "jira:PAY-231");
        let error = check(&existing, &comment("jira:PAY-231", "merged")).unwrap_err();
        assert_eq!(error.code, IpcErrorCode::Invalid);
        assert!(error.message.contains("transition"), "{}", error.message);
    }

    // -- what a *new* write has to be (issue #43) --------------------------

    /// The shared test database, migrated.
    async fn pool() -> sqlx::PgPool {
        let pool = knobas_db::test_util::test_pool().await;
        knobas_db::migrate::run(&pool).await.expect("migrations");
        pool
    }

    /// A name nothing else in this binary uses: `knobas.source_config` is
    /// shared across every test here.
    fn unique(prefix: &str) -> String {
        format!("{prefix}-{}", std::process::id())
    }

    /// A source of `kind`, so `submittable` has something to find.
    async fn configured(pool: &sqlx::PgPool, id: &str, kind: &str) {
        configured_with(pool, id, kind, knobas_source::AuthMethod::Pat).await;
    }

    /// The same, with the auth method spelled out.
    ///
    /// It matters for exactly one adapter: `submittable` reads an *instance's*
    /// write ops by building it (issue #452), and Uptime Kuma refuses to build
    /// against any method but `ApiToken` -- so a Kuma row carrying `Pat` would
    /// answer "offers nothing" for a reason that has nothing to do with the
    /// account this test is about.
    async fn configured_with(
        pool: &sqlx::PgPool,
        id: &str,
        kind: &str,
        auth: knobas_source::AuthMethod,
    ) {
        sqlx::query("delete from knobas.source_config where id = $1")
            .bind(id)
            .execute(pool)
            .await
            .expect("a clean slate for this id");
        knobas_sync::config::insert(
            pool,
            &knobas_sync::config::InsertConfig {
                id: id.to_owned(),
                adapter_kind: kind.to_owned(),
                display_name: id.to_owned(),
                base_url: "http://127.0.0.1:1".to_owned(),
                auth_kind: knobas_sync::config::AuthKind::Method(auth),
                config: serde_json::json!({}),
                sync_interval_secs: 300,
                enabled: true,
                sync_by_hand: false,
            },
        )
        .await
        .expect("the source row is written");
    }

    fn registry() -> std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry> {
        std::sync::Arc::new(crate::sources::Registry::for_process())
    }

    /// The store `submittable` reads an instance's own write ops through
    /// (issue #452). Empty, which is the honest state for these fixtures: they
    /// configure a source row and no credential, and what that proves is that
    /// the *template* half of the union still carries every write these
    /// adapters have always taken.
    fn secrets() -> std::sync::Arc<dyn knobas_secrets::SecretStore> {
        std::sync::Arc::new(knobas_secrets::MemoryStore::new())
    }

    /// The happy path, and the reason there is no `source_id` argument: the
    /// target's namespace **is** the source, so one string decides both what is
    /// written and who is asked.
    #[tokio::test]
    async fn the_targets_namespace_is_the_source_that_owes_the_write() {
        let pool = pool().await;
        let id = unique("jira-submit");
        configured(&pool, &id, "jira").await;
        let (op, source) = submittable(
            &pool,
            &secrets(),
            &registry(),
            serde_json::json!({
                "Transition": { "entity": format!("{id}:PAY-231"), "status": "In Review" }
            }),
        )
        .await
        .expect("a declared op on a configured source");
        assert_eq!(op.identifier(), "transition");
        assert_eq!(source, id);
    }

    /// A payload the SPI cannot read is `invalid` at the button rather than an
    /// undecodable row discovered at flush time, with the edit already gone
    /// from the box.
    #[tokio::test]
    async fn a_payload_that_is_not_a_write_op_is_refused_before_anything_is_queued() {
        let pool = pool().await;
        let error = submittable(
            &pool,
            &secrets(),
            &registry(),
            serde_json::json!({ "Nonsense": {} }),
        )
        .await
        .expect_err("not a write op");
        assert_eq!(error.code, crate::IpcErrorCode::Invalid);
        assert!(
            error.message.contains("not a write operation"),
            "{}",
            error.message
        );
    }

    /// **The union, and why it has to be one** (issue #452).
    ///
    /// `pause_monitor` is on no adapter *kind*'s template -- an Uptime Kuma
    /// declares it only when its own keychain item carries an account -- so a
    /// check against `list_adapters` alone would refuse at the button every
    /// pause the Monitors tab correctly offered. Both directions are asserted
    /// here, against one source, with the credential as the only difference.
    #[tokio::test]
    async fn a_pause_is_queueable_exactly_when_the_source_has_an_account() {
        use knobas_secrets::SecretStore as _;
        let pool = pool().await;
        let id = unique("kuma-submit");
        configured_with(
            &pool,
            &id,
            knobas_source_kuma::ADAPTER_KIND,
            knobas_source::AuthMethod::ApiToken,
        )
        .await;
        let payload = serde_json::json!({ "PauseMonitor": { "entity": format!("{id}:8") } });

        // Key only: the instance declares nothing to write, the template
        // declares nothing to write, and the refusal names the op.
        let store = knobas_secrets::MemoryStore::new();
        store
            .put(
                &knobas_secrets::KeychainAccount::source(&id),
                &knobas_secrets::Secret::just(knobas_source::AuthMethod::ApiToken, "uk1_metrics"),
            )
            .unwrap();
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> = std::sync::Arc::new(store);
        let error = submittable(&pool, &secrets, &registry(), payload.clone())
            .await
            .expect_err("a Kuma with no account offers no pause");
        assert_eq!(error.code, crate::IpcErrorCode::Invalid);
        assert!(error.message.contains("pause_monitor"), "{}", error.message);

        // The same source with an account beside the key: queueable.
        let store = knobas_secrets::MemoryStore::new();
        store
            .put(
                &knobas_secrets::KeychainAccount::source(&id),
                &knobas_secrets::Secret {
                    kind: knobas_source::AuthMethod::ApiToken,
                    value: "uk1_metrics".to_owned(),
                    account: Some(knobas_source::instance::Account {
                        username: "knobas".to_owned(),
                        password: "knobas-dev".to_owned(),
                    }),
                    web: None,
                },
            )
            .unwrap();
        let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> = std::sync::Arc::new(store);
        let (op, source) = submittable(&pool, &secrets, &registry(), payload)
            .await
            .expect("a Kuma with an account offers pause_monitor");
        assert_eq!(op.identifier(), "pause_monitor");
        assert_eq!(source, id);
    }

    /// #2663: an external adapter that comments only with an account (the
    /// fixture) has its comment refused at the button in its own words
    /// without one, and queued with one.
    #[tokio::test]
    async fn a_write_an_instance_gives_a_reason_for_is_refused_in_those_words() {
        use knobas_secrets::SecretStore as _;
        let pool = pool().await;
        let id = unique("fixture-comment");
        configured(&pool, &id, "wasm-fixture").await;
        let registry: std::sync::Arc<dyn knobas_sync::scheduler::AdapterRegistry> =
            std::sync::Arc::new(crate::sources::Registry::with_external(vec![
                knobas_wasm_host::load_fixture(),
            ]));
        let payload = serde_json::json!({
            "Comment": { "entity": format!("{id}:page-rules"), "body": "Five knots, not six." }
        });
        let store = |account: Option<knobas_source::instance::Account>| {
            let store = knobas_secrets::MemoryStore::new();
            store
                .put(
                    &knobas_secrets::KeychainAccount::source(&id),
                    &knobas_secrets::Secret {
                        kind: knobas_source::AuthMethod::Pat,
                        value: "tok-2663".to_owned(),
                        account,
                        web: None,
                    },
                )
                .unwrap();
            let secrets: std::sync::Arc<dyn knobas_secrets::SecretStore> =
                std::sync::Arc::new(store);
            secrets
        };
        let error = submittable(&pool, &store(None), &registry, payload.clone())
            .await
            .expect_err("no account, no comment");
        assert_eq!(error.code, crate::IpcErrorCode::Invalid);
        assert!(
            error.message.ends_with(
                "does not offer \"comment\": Comments go in under an account: add one to this \
                 source's credential in Settings."
            ),
            "{}",
            error.message
        );
        let account = knobas_source::instance::Account {
            username: "harbourmaster".to_owned(),
            password: "pw-2663".to_owned(),
        };
        let (op, source) = submittable(&pool, &store(Some(account)), &registry, payload)
            .await
            .expect("with an account the fixture comments");
        assert_eq!(op.identifier(), "comment");
        assert_eq!(source, id);
    }

    /// A keychain that will not open, as a locked macOS keychain answers a
    /// read: `errSecInteractionNotAllowed`, arriving as `Backend`.
    struct Locked;

    impl knobas_secrets::SecretStore for Locked {
        fn get(
            &self,
            _account: &knobas_secrets::KeychainAccount,
        ) -> Result<Option<knobas_secrets::Secret>, knobas_secrets::SecretError> {
            Err(knobas_secrets::SecretError::Backend(
                "User interaction is not allowed.".to_owned(),
            ))
        }
        fn put(
            &self,
            _account: &knobas_secrets::KeychainAccount,
            _secret: &knobas_secrets::Secret,
        ) -> Result<(), knobas_secrets::SecretError> {
            unreachable!("submittable writes no credential")
        }
        fn delete(
            &self,
            _account: &knobas_secrets::KeychainAccount,
        ) -> Result<(), knobas_secrets::SecretError> {
            unreachable!("submittable deletes no credential")
        }
    }

    /// #1959: Uptime Kuma takes a second monitor of a name it already has,
    /// so a *Create monitor* for a name whose create is on its way to that
    /// source is refused before a row exists: the asset pane's retry and a
    /// second press anywhere send no duplicate. Another name goes, and so
    /// does the same name once the first create was refused.
    #[tokio::test]
    async fn a_second_create_of_a_monitor_on_its_way_is_refused_before_it_is_queued() {
        let pool = pool().await;
        let kuma = unique("kuma-twice-submit");
        configured_with(
            &pool,
            &kuma,
            knobas_source_kuma::ADAPTER_KIND,
            knobas_source::AuthMethod::ApiToken,
        )
        .await;
        let locked: std::sync::Arc<dyn knobas_secrets::SecretStore> = std::sync::Arc::new(Locked);
        let target = format!("{kuma}:monitors");
        // Serialized from the op, as the queue stores it, so the read's path
        // over `WriteOp`'s serde shape is pinned here too (ADR-0007).
        let payload = |name: &str| {
            serde_json::to_value(WriteOp::CreateMonitor {
                entity: target.clone(),
                name: name.to_owned(),
                url: "https://gitea.test/".to_owned(),
                kind: knobas_source::MonitorKind::Http,
            })
            .unwrap()
        };
        let first = knobas_core::write_queue::queue(
            &pool,
            &kuma,
            &knobas_core::entity::EntityRef::parse(&target).unwrap(),
            "create_monitor",
            payload("gitea"),
            serde_json::json!({}),
        )
        .await
        .expect("the first create, queued");

        let error = submittable(&pool, &locked, &registry(), payload("gitea"))
            .await
            .expect_err("the first is on its way");
        assert_eq!(error.code, crate::IpcErrorCode::Conflict);
        assert!(
            error.message.contains("\"gitea\"") && error.message.contains("on its way"),
            "{}",
            error.message
        );
        submittable(&pool, &locked, &registry(), payload("redis"))
            .await
            .expect("another name goes");

        knobas_core::write_queue::refuse(&pool, first.id, "no Docker host")
            .await
            .unwrap();
        submittable(&pool, &locked, &registry(), payload("gitea"))
            .await
            .expect("refused, the first waits on the reader: the retry goes");
    }

    /// #1966: a create held as unconfirmed reached Kuma and got no answer, so
    /// the monitor may exist. A second create of its name is refused, saying
    /// what to check, until the reader discards it; a drift hold never sent
    /// lets it through.
    #[tokio::test]
    async fn a_second_create_of_a_monitor_held_as_unconfirmed_is_refused_until_it_is_discarded() {
        let pool = pool().await;
        let kuma = unique("kuma-unconfirmed-submit");
        configured_with(
            &pool,
            &kuma,
            knobas_source_kuma::ADAPTER_KIND,
            knobas_source::AuthMethod::ApiToken,
        )
        .await;
        let locked: std::sync::Arc<dyn knobas_secrets::SecretStore> = std::sync::Arc::new(Locked);
        let target = format!("{kuma}:monitors");
        let payload = |name: &str| {
            serde_json::to_value(WriteOp::CreateMonitor {
                entity: target.clone(),
                name: name.to_owned(),
                url: "https://gitea.test/".to_owned(),
                kind: knobas_source::MonitorKind::Http,
            })
            .unwrap()
        };
        let queued = |name: &'static str| {
            let payload = payload(name);
            let pool = pool.clone();
            let kuma = kuma.clone();
            let target = target.clone();
            async move {
                knobas_core::write_queue::queue(
                    &pool,
                    &kuma,
                    &knobas_core::entity::EntityRef::parse(&target).unwrap(),
                    "create_monitor",
                    payload,
                    serde_json::json!({}),
                )
                .await
                .expect("a create, queued")
                .id
            }
        };
        let drift = queued("redis").await;
        knobas_core::write_queue::hold(&pool, drift, serde_json::json!({}))
            .await
            .unwrap();
        submittable(&pool, &locked, &registry(), payload("redis"))
            .await
            .expect("held on drift, the first was never sent: the retry goes");

        let unanswered = queued("gitea").await;
        knobas_core::write_queue::hold(
            &pool,
            unanswered,
            knobas_core::write_queue::unconfirmed(
                "create_monitor",
                serde_json::json!({}),
                "Uptime Kuma",
                "the connection closed before an answer",
            ),
        )
        .await
        .unwrap();
        let error = submittable(&pool, &locked, &registry(), payload("gitea"))
            .await
            .expect_err("the first may have landed");
        assert_eq!(error.code, crate::IpcErrorCode::Conflict);
        assert!(
            error.message.contains("\"gitea\"")
                && error.message.contains("may already be")
                && error.message.contains("send it again or discard it"),
            "{}",
            error.message
        );

        knobas_core::write_queue::discard(&pool, unanswered)
            .await
            .unwrap();
        submittable(&pool, &locked, &registry(), payload("gitea"))
            .await
            .expect("discarded, the reader found nothing there: the retry goes");
    }

    /// #1944: a locked keychain is this machine learning nothing about the
    /// instance, not the instance offering nothing. A pause pressed while it
    /// is locked is queued, and the flush waits the keychain out as the sync
    /// does, where it used to be refused at the button. The kind's roles say
    /// what an instance may offer, so an op no instance of the kind could
    /// offer is still refused.
    #[tokio::test]
    async fn a_pause_pressed_while_the_keychain_is_locked_is_queued_not_refused() {
        let pool = pool().await;
        let kuma = unique("kuma-locked-submit");
        configured_with(
            &pool,
            &kuma,
            knobas_source_kuma::ADAPTER_KIND,
            knobas_source::AuthMethod::ApiToken,
        )
        .await;
        let locked: std::sync::Arc<dyn knobas_secrets::SecretStore> = std::sync::Arc::new(Locked);

        let (op, source) = submittable(
            &pool,
            &locked,
            &registry(),
            serde_json::json!({ "PauseMonitor": { "entity": format!("{kuma}:8") } }),
        )
        .await
        .expect("a pause the keychain could not answer for is queued");
        assert_eq!(op.identifier(), "pause_monitor");
        assert_eq!(source, kuma);

        let teamcity = unique("teamcity-locked-submit");
        configured(&pool, &teamcity, "teamcity").await;
        let error = submittable(
            &pool,
            &locked,
            &registry(),
            serde_json::json!({
                "Comment": { "entity": format!("{teamcity}:build:1187"), "body": "hi" }
            }),
        )
        .await
        .expect_err("no CI source comments, keychain or not");
        assert_eq!(error.code, crate::IpcErrorCode::Invalid);
    }
}
