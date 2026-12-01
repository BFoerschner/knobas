//! The `Source` implementation: what the sync engine and *Test connection*
//! hold.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::sync::{Mutex, OnceLock, PoisonError};

use knobas_source::instance::{SourceInstance, validate_instance_id};
use knobas_source::{
    ConnectionInfo, Cursor, RefreshAnswer, Sink, Source, SourceDescriptor, SourceError, WriteOp,
    WriteReceipt,
};

use crate::client::{self, GiteaClient};
use crate::config::GiteaConfig;
use crate::descriptor_template;
use crate::write;

/// One configured Gitea instance.
pub struct GiteaSource {
    /// The instance id: the `EntityRef` namespace of every item this source
    /// emits, immutable once chosen (P10).
    pub(crate) id: String,
    display_name: String,
    pub(crate) config: GiteaConfig,
    /// Shared with the keeping read a pull request's first *Files* read
    /// leaves behind it (`view::pr::diffs`), which outlives the read.
    pub(crate) client: std::sync::Arc<GiteaClient>,
    /// Which token on which server this is, for [`Self::viewer`]'s cache: a
    /// hash of the instance id, the base URL and the secret, never the secret.
    viewer_key: u64,
    /// Pull requests' diffs at what they stand at, for this built
    /// source's life (`view::pr::diffs`); shared the same way.
    pub(crate) pull_diffs: std::sync::Arc<crate::view::pr::diffs::PullDiffs>,
}

/// Who each token is, by [`GiteaSource::viewer_key`], for the life of the
/// process (issue #705).
///
/// The app builds a source for every view it reads, so a cache on the
/// instance would last one read; this one outlives them. A login is cached
/// only once Gitea answered it. A user renamed in Gitea leaves the old login
/// here until restart, which only leaves the review actions enabled on their
/// own pull requests, and Gitea's refusal then says why (ADR-0004).
fn viewers() -> &'static Mutex<HashMap<u64, String>> {
    static VIEWERS: OnceLock<Mutex<HashMap<u64, String>>> = OnceLock::new();
    VIEWERS.get_or_init(Default::default)
}

/// Whether each server resolves review threads, by
/// [`GiteaSource::viewer_key`], for the life of the process (#2277).
fn resolvers() -> &'static Mutex<HashMap<u64, bool>> {
    static RESOLVERS: OnceLock<Mutex<HashMap<u64, bool>>> = OnceLock::new();
    RESOLVERS.get_or_init(Default::default)
}

/// Whether the server answering `version` resolves review threads through
/// its API (#2277, the Gitea fact note of 2026-10-30): Gitea 1.27.3 does
/// (`POST …/pulls/comments/{id}/resolve`), Forgejo 17 has no such route and
/// answers 405. Forgejo says what it is in its version (`17.0.0+gitea-1.22.0`).
pub(crate) fn version_resolves(version: &str) -> bool {
    !version.contains("+gitea-")
}

/// Build an adapter for one configured source (ruling P6).
///
/// Everything that can be wrong with the configuration is wrong *here* -- an
/// unusable instance id, a missing secret, an auth method this adapter does not
/// speak, a base URL that is not one, a config blob its schema does not
/// describe -- so a scheduled run never discovers it mid-sync.
///
/// # Errors
///
/// [`SourceError::Unauthorized`] when the keychain holds no secret (interfaces
/// §3 `missing_secret`), and [`SourceError::Protocol`] for every configuration
/// failure.
pub fn build(instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
    // The id is baked into every entity id, link and activity row this source
    // ever writes (P10), so an unusable one is refused at add time rather than
    // on every run afterwards. The rule is `knobas_source`'s own, not a copy:
    // a second copy is how an adapter passes its own suite and is then refused
    // by the engine on every real sync.
    validate_instance_id(&instance.id).map_err(|error| {
        SourceError::protocol(format!(
            "gitea: instance id {:?} is unusable: {error}",
            instance.id
        ))
    })?;
    let config = GiteaConfig::from_json(&instance.config)?;
    let viewer_key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        (&instance.id, &instance.base_url, &instance.secret).hash(&mut hasher);
        hasher.finish()
    };
    let credential = client::credential(
        &client::CREDENTIAL_RULES,
        instance.auth,
        None,
        instance.secret.as_deref(),
    )?;
    let client = GiteaClient::new(&instance.base_url, &config, credential)?;
    Ok(Box::new(GiteaSource {
        id: instance.id,
        display_name: instance.display_name,
        config,
        client: std::sync::Arc::new(client),
        viewer_key,
        pull_diffs: Default::default(),
    }))
}

impl GiteaSource {
    /// Which token on which server this is (a hash, never the secret): what a
    /// cache that outlives the built source keys its reads by, so one token's
    /// answers are never handed to another's reads (`view::files`' whole trees).
    pub(crate) fn viewer_key(&self) -> u64 {
        self.viewer_key
    }

    /// The login the token belongs to, or `None` where Gitea would not say.
    ///
    /// Asked once per token and server for the life of the process
    /// ([`viewers`]): every whole pull request view wants it (#705), and one
    /// `GET /user` per view, read-ahead included, would be a request spent on
    /// an answer that does not change. A failed read is not cached, and is not
    /// the view's failure: the review actions stay enabled and Gitea's
    /// refusal, should it come, is the write queue's to show (ADR-0004).
    pub(crate) async fn viewer(&self) -> Option<String> {
        if let Some(login) = viewers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.viewer_key)
        {
            return Some(login.clone());
        }
        let user = self.client.current_user().await.ok()?;
        let login = user.login.filter(|l| !l.trim().is_empty())?;
        viewers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(self.viewer_key, login.clone());
        Some(login)
    }

    /// Whether this server resolves review threads through its API (#2277):
    /// not Forgejo ([`version_resolves`]). Read once per token and server
    /// for the life of the process, as [`viewer`](Self::viewer) is. A failed
    /// read is not cached and offers no resolve: a source that cannot is
    /// never offered it, and one that can is offered it on the next read.
    pub(crate) async fn resolves(&self) -> bool {
        if let Some(known) = resolvers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.viewer_key)
        {
            return *known;
        }
        let Ok(Some(version)) = self.client.version().await else {
            return false;
        };
        let resolves = version_resolves(&version);
        resolvers()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(self.viewer_key, resolves);
        resolves
    }

    /// The key half of an entity id this source owns, parsed into Gitea's own
    /// key grammar.
    ///
    /// The namespace check is not defensive noise: two Giteas are `gitea` and
    /// `gitea-eu` (§4.1), and `tidewater/payout-service#142` is a plausible key
    /// on both -- so a write that trusted the routing would approve a pull
    /// request on the wrong server. The queue routes by namespace; reaching
    /// here with a foreign one is knobas' own bug and is refused rather than
    /// performed.
    ///
    /// # Errors
    ///
    /// [`SourceError::Protocol`] -- a refusal, which the queue does not retry,
    /// because nothing about waiting makes a wrong id right.
    pub(crate) fn key_of(&self, entity: &str) -> Result<crate::keys::GiteaKey, SourceError> {
        let parsed = knobas_core::entity::EntityRef::parse(entity)
            .map_err(|error| SourceError::protocol(format!("gitea: {error}")))?;
        if parsed.namespace != self.id {
            return Err(SourceError::protocol(format!(
                "gitea: {entity:?} belongs to source {:?}, not to {:?}",
                parsed.namespace, self.id
            )));
        }
        crate::keys::parse_key(&parsed.key).ok_or_else(|| {
            SourceError::protocol(format!(
                "gitea: {entity:?} is not an id this adapter issued"
            ))
        })
    }

    /// The repository a write acts in.
    ///
    /// # Errors
    ///
    /// As [`Self::key_of`], plus an id that names a branch, a commit or a pull
    /// request rather than a repository.
    fn repo_of(&self, entity: &str) -> Result<(String, String), SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Repo { owner, repo } => Ok((owner, repo)),
            _ => Err(SourceError::protocol(format!(
                "gitea: {entity:?} is not a repository -- this operation is performed in one, so \
                 the target is an id like \"{}:owner/repo\"",
                self.id
            ))),
        }
    }

    /// The branch a write acts on: its repository and its name.
    ///
    /// # Errors
    ///
    /// As [`Self::key_of`], plus an id that names anything but a branch.
    fn branch_of(&self, entity: &str) -> Result<(String, String, String), SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Branch {
                owner,
                repo,
                branch,
            } => Ok((owner, repo, branch)),
            _ => Err(SourceError::protocol(format!(
                "gitea: {entity:?} is not a branch -- this operation is performed on one, so the \
                 target is an id like \"{}:owner/repo@refs/heads/feature/x\"",
                self.id
            ))),
        }
    }

    /// The pull request a write acts on.
    ///
    /// # Errors
    ///
    /// As [`Self::key_of`], plus an id that names anything but a pull request.
    fn pull_of(&self, entity: &str) -> Result<(String, String, u64), SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Pr {
                owner,
                repo,
                number,
            } => Ok((owner, repo, number)),
            _ => Err(SourceError::protocol(format!(
                "gitea: {entity:?} is not a pull request -- this operation is performed on one, \
                 so the target is an id like \"{}:owner/repo#142\"",
                self.id
            ))),
        }
    }

    /// What a person calls this instance (*Tidewater Gitea*), for a sentence
    /// that tells them where to go (ADR-0054).
    pub(crate) fn display_name(&self) -> &str {
        &self.display_name
    }

    /// The issue a write or a read acts on (#1206).
    ///
    /// # Errors
    ///
    /// As [`Self::key_of`], plus an id that names anything but an issue.
    fn issue_of(&self, entity: &str) -> Result<(String, String, u64), SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Issue {
                owner,
                repo,
                number,
            } => Ok((owner, repo, number)),
            _ => Err(SourceError::protocol(format!(
                "gitea: {entity:?} is not an issue -- this operation is performed on one, so the \
                 target is an id like \"{}:owner/repo/issues/7\"",
                self.id
            ))),
        }
    }

    /// What a comment is written on: a pull request or an issue, whose
    /// discussions Gitea keeps on one endpoint.
    ///
    /// # Errors
    ///
    /// As [`Self::key_of`], plus an id that names neither.
    fn discussion_of(&self, entity: &str) -> Result<(String, String, u64), SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Pr {
                owner,
                repo,
                number,
            }
            | crate::keys::GiteaKey::Issue {
                owner,
                repo,
                number,
            } => Ok((owner, repo, number)),
            _ => Err(SourceError::protocol(format!(
                "gitea: {entity:?} is not a pull request or an issue -- a comment is written on \
                 one, so the target is an id like \"{}:owner/repo#142\"",
                self.id
            ))),
        }
    }
}

#[async_trait::async_trait]
impl Source for GiteaSource {
    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: self.id.clone(),
            name: self.display_name.clone(),
            ..descriptor_template()
        }
    }

    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        // `/user` first: it is the call that fails with 401 on a bad
        // credential, and it is what the Add-source flow shows as
        // "connected as".
        let user = self.client.current_user().await?;
        // Best effort: `/version` says nothing about the credential, and an
        // instance that hides it is still perfectly usable.
        let server_version = self.client.version().await.ok().flatten();
        Ok(ConnectionInfo {
            account: user.login.filter(|l| !l.trim().is_empty()),
            // No connection note: the version is `server_version`'s to say,
            // and a note is for what nothing else on the report says (#326).
            detail: None,
            server_version,
            // Gitea's personal access tokens do not expire, and the endpoint
            // that lists them needs basic auth, which this adapter does not
            // use -- so there is no countdown to report (spec §3).
            secret_expires_at: None,
            // Nothing per-instance for the dialog to fill: every Gitea config key
            // is one the reader chooses, not one the server owns.
            discovered: std::collections::BTreeMap::new(),
        })
    }

    async fn sync(
        &self,
        cursor: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        crate::sync::run(self, cursor, sink).await
    }

    /// A pull request or an issue read by number, as a run emits it;
    /// `NotOffered` for the other kinds (`crate::refresh`, #2098).
    async fn refresh(&self, entity: &str) -> Result<RefreshAnswer, SourceError> {
        crate::refresh::refresh(self, entity).await
    }

    /// A repository, a branch or a commit: its repository walked as a run
    /// walks it, from where the position says it stood (`crate::sync::walk_one`,
    /// ADR-0047). `NotOffered` for the kinds `refresh` reads by number.
    async fn refresh_under(
        &self,
        entity: &str,
        cursor: Option<&str>,
    ) -> Result<knobas_source::UnderAnswer, SourceError> {
        match self.key_of(entity)? {
            crate::keys::GiteaKey::Repo { owner, repo }
            | crate::keys::GiteaKey::Branch { owner, repo, .. }
            | crate::keys::GiteaKey::Commit { owner, repo, .. } => {
                crate::sync::walk_one(self, &owner, &repo, cursor).await
            }
            crate::keys::GiteaKey::Pr { .. } | crate::keys::GiteaKey::Issue { .. } => {
                Ok(knobas_source::UnderAnswer::NotOffered)
            }
        }
    }

    /// Perform one of the four writes M2 ratified for Gitea, the merge the
    /// source views added (#667), the review the pull request's toolbar
    /// writes (#705), its edit, close and reopen (#706), the branch delete
    /// (#707), the branch update (#708) or a file commit (#822), or refuse.
    ///
    /// The match unpacks and hands values to [`crate::write`], which never
    /// names `WriteOp`: knobas has one outbound write path and
    /// `write_choke_point.rs` reads the tree to keep it that way.
    ///
    /// **Each op is checked against the shape of id it acts on**, not merely
    /// against the id parsing. A branch is created *in a repository* and an
    /// approval is given *on a pull request*; letting `gitea:owner/repo#142`
    /// through to `create_branch` would build the path
    /// `/repos/owner/repo#142/branches`, which is a 404 on a good day and a
    /// different repository on a bad one.
    async fn write(&self, op: WriteOp) -> Result<WriteReceipt, SourceError> {
        match &op {
            WriteOp::CreateBranch {
                entity,
                name,
                from_ref,
            } => {
                let (owner, repo) = self.repo_of(entity)?;
                write::create_branch(&self.client, &owner, &repo, name, from_ref).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::CreatePullRequest {
                entity,
                title,
                body,
                head,
                base,
            } => {
                let (owner, repo) = self.repo_of(entity)?;
                let made = write::create_pull_request(
                    &self.client,
                    &owner,
                    &repo,
                    title,
                    body,
                    head,
                    base,
                )
                .await?;
                // The pull request's key (#1949): the app takes `gitea:<key>`
                // as this write's, where the head it opened from may carry
                // another open one into a different base.
                Ok(made.map_or_else(WriteReceipt::none, |number| {
                    WriteReceipt::id(crate::keys::pr_key(&owner, &repo, number))
                }))
            }
            WriteOp::Comment { entity, body } => {
                let (owner, repo, index) = self.discussion_of(entity)?;
                write::comment(&self.client, &owner, &repo, index, body).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::Approve { entity, body } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::approve(&self.client, &owner, &repo, index, body).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::MergePullRequest {
                entity,
                style,
                delete_branch,
                message,
            } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                let how = write::Merge {
                    style: *style,
                    delete_branch: *delete_branch,
                    message: message.as_deref(),
                };
                write::merge(&self.client, &owner, &repo, index, &how).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::UpdatePullRequestBranch { entity, style } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::update_branch(&self.client, &owner, &repo, index, *style).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::SubmitReview {
                entity,
                verdict,
                body,
                comments,
            } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::submit_review(&self.client, &owner, &repo, index, *verdict, body, comments)
                    .await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::ReplyToThread {
                entity, comment, ..
            } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::reply_to_thread(&self.client, &owner, &repo, index, comment).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::ResolveThread {
                entity,
                thread,
                resolved,
            } => {
                let (owner, repo, _) = self.pull_of(entity)?;
                write::resolve_thread(&self.client, &owner, &repo, thread, *resolved).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::RequestReviewers { entity, reviewers } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::request_reviewers(&self.client, &owner, &repo, index, reviewers).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::DeleteBranch { entity } => {
                let (owner, repo, branch) = self.branch_of(entity)?;
                write::delete_branch(&self.client, &owner, &repo, &branch).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::EditPullRequest {
                entity,
                title,
                body,
                state,
            } => {
                let (owner, repo, index) = self.pull_of(entity)?;
                write::edit_pull_request(
                    &self.client,
                    &owner,
                    &repo,
                    index,
                    title.as_deref(),
                    body.as_deref(),
                    *state,
                )
                .await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::CommitFile {
                repo: target,
                branch,
                new_branch,
                path,
                content,
                message,
                base_sha,
            } => {
                let (owner, repo) = self.repo_of(target)?;
                let commit = write::Commit {
                    branch,
                    new_branch: new_branch.as_deref(),
                    path,
                    content,
                    message,
                    base_sha,
                };
                let made = write::commit_file(&self.client, &owner, &repo, &commit).await?;
                // The commit's key, not its bare object id (#1949), so
                // `gitea:<key>` is the commit as the mirror holds it.
                Ok(made.map_or_else(WriteReceipt::none, |oid| {
                    WriteReceipt::id(crate::keys::commit_key(&owner, &repo, &oid))
                }))
            }
            WriteOp::SourceAction {
                entity, id, fields, ..
            } => {
                // The id first: one this adapter does not declare is refused
                // whatever it targets (battery clause 11).
                if id != crate::SOURCE_ACTION_ADD_LABEL {
                    return Err(SourceError::protocol(format!(
                        "gitea: {id:?} is not a source action this adapter declares"
                    )));
                }
                let (owner, repo, index) = self.pull_of(entity)?;
                let given = fields.get(crate::ADD_LABEL_FIELD);
                let label = given
                    .and_then(|label| label.parse::<u64>().ok())
                    .ok_or_else(|| {
                        SourceError::protocol(format!(
                            "gitea: {id} needs a label id, got {given:?}"
                        ))
                    })?;
                write::add_label(&self.client, &owner, &repo, index, label).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::EditTicket {
                entity,
                title,
                assignee,
                priority,
                labels,
                fields,
            } => {
                let (owner, repo, index) = self.issue_of(entity)?;
                let edit = crate::tickets::Edit {
                    title: title.as_deref(),
                    assignee: assignee.as_ref(),
                    priority: priority.as_deref(),
                    labels: labels.as_ref(),
                    fields,
                };
                crate::tickets::edit(self, &owner, &repo, index, &edit).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::Transition { entity, status } => {
                let (owner, repo, index) = self.issue_of(entity)?;
                write::transition(&self.client, &owner, &repo, index, status).await?;
                Ok(WriteReceipt::none())
            }
            WriteOp::CreateTicket {
                entity,
                title,
                body,
                ticket_type: _,
            } => {
                let (owner, repo) = self.repo_of(entity)?;
                let made = write::create_ticket(&self.client, &owner, &repo, title, body).await?;
                // The issue's **key**, not its bare number (#1754): a create's
                // receipt is the local part of what it made, so the app takes
                // `gitea:<key>` as this write's ticket, as it takes Jira's.
                Ok(made.map_or_else(WriteReceipt::none, |number| {
                    WriteReceipt::id(crate::keys::issue_key(&owner, &repo, number))
                }))
            }
            WriteOp::TriggerBuild { .. }
            | WriteOp::RerunBuild { .. }
            | WriteOp::LogWork { .. }
            | WriteOp::CreatePage { .. }
            | WriteOp::UpdatePage { .. }
            | WriteOp::PauseMonitor { .. }
            | WriteOp::ResumeMonitor { .. }
            | WriteOp::CreateMonitor { .. }
            | WriteOp::SetParameter { .. }
            | WriteOp::RunBuild { .. } => Err(SourceError::protocol(format!(
                "gitea: {:?} is not an operation this adapter supports",
                op.identifier()
            ))),
        }
    }

    /// An issue's workflow (#1206): its two states, so from where it stands
    /// the one move is to the other. Read live, as Jira's is, so a select is
    /// never built from a state the mirror has not caught up with.
    ///
    /// Refused for anything but an issue: a pull request is closed and
    /// reopened by `edit_pull_request`, and has a third state, merged, that
    /// no move reaches.
    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        let (owner, repo, number) = self.issue_of(entity)?;
        let issue = self.client.issue(&owner, &repo, number).await?;
        let state = issue["state"]
            .as_str()
            .and_then(crate::model::issue_state)
            .ok_or_else(|| {
                SourceError::protocol(format!(
                    "gitea: {entity:?} answered no state an issue has: {}",
                    issue["state"]
                ))
            })?;
        Ok(crate::model::ISSUE_STATES
            .into_iter()
            .filter(|other| *other != state)
            .map(str::to_owned)
            .collect())
    }

    /// An issue's title, assignee and labels (ADR-0054), from the read
    /// `reachable_transitions` makes; `None` for anything but an issue of
    /// this source (a pull request is not a ticket).
    async fn ticket_fields(
        &self,
        entity: &str,
    ) -> Result<Option<knobas_source::ticket::TicketFields>, SourceError> {
        let Ok(crate::keys::GiteaKey::Issue {
            owner,
            repo,
            number,
        }) = self.key_of(entity)
        else {
            return Ok(None);
        };
        crate::tickets::fields(self, &owner, &repo, number)
            .await
            .map(Some)
    }

    /// The repository's assignees, or the labels it may use (ADR-0054).
    async fn field_options(
        &self,
        entity: &str,
        field: &str,
        typed: &str,
    ) -> Result<Option<knobas_source::ticket::FieldOptions>, SourceError> {
        let Ok(crate::keys::GiteaKey::Issue { owner, repo, .. }) = self.key_of(entity) else {
            return Ok(None);
        };
        crate::tickets::options(self, &owner, &repo, field, typed).await
    }

    /// The asks the token cannot make (#2054), from the empty-bodied probes a
    /// view sends (#2030), one per repository and scope category asked
    /// about: see [`crate::grants`]. An entity of another source is not
    /// answered. A probe without a verdict, or a failed record or branch
    /// read, is the error (#2306), never "nothing refused".
    async fn refused_writes(
        &self,
        asks: &[knobas_source::grants::WriteAsk],
    ) -> Result<Vec<knobas_source::grants::RefusedWrite>, SourceError> {
        crate::grants::refused(self, asks).await
    }

    /// A commit's overview and diff; `None` for the kinds whose views are
    /// later tickets' (ADR-0020, #661). See [`crate::view`].
    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        crate::view::draw(self, entity, section).await
    }

    /// A file's bytes, whole or refused over the cap (#2256); see
    /// [`crate::view::file_bytes`].
    async fn file_bytes(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<Option<knobas_source::view::FileBytes>, SourceError> {
        crate::view::file_bytes(self, entity, path, commit, cap)
            .await
            .map(Some)
    }

    /// A byte read at a full sha is fixed (#2256); see
    /// [`crate::view::bytes_standing`].
    fn bytes_standing(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
    ) -> knobas_source::view::Standing {
        let _ = path;
        crate::view::bytes_standing(self, entity, commit)
    }

    /// Every write's grants move (#2241): the account may be given or lose
    /// a push, the repository turned from a mirror, the branch protected.
    /// Kept by the app and asked again behind, so a repository's probe is
    /// sent once and not beside every file opened.
    fn refusal_standing(
        &self,
        ask: &knobas_source::grants::WriteAsk,
    ) -> knobas_source::view::Standing {
        let _ = ask;
        knobas_source::view::Standing::Moving
    }

    /// A commit's diff and its tree at a full sha are fixed (#2239); see
    /// [`crate::view::standing`].
    fn view_standing(&self, entity: &str, section: Option<&str>) -> knobas_source::view::Standing {
        crate::view::standing(self, entity, section)
    }

    /// A pull request's whole view from the record the mirror holds (ADR-0042):
    /// see [`crate::view::pr::from_record`].
    fn mirror_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<knobas_source::view::SourceView> {
        match (self.key_of(entity).ok()?, section) {
            (crate::keys::GiteaKey::Pr { .. }, None) => crate::view::pr::from_record(payload),
            _ => None,
        }
    }

    /// A repository's branches and its last commit are drawn from the branch
    /// records the sync wrote (the inner-pages pass, 2026-11-12): see
    /// [`crate::view::from_branch_records`].
    fn mirror_listing_kind(&self, entity: &str, section: Option<&str>) -> Option<&'static str> {
        match self.key_of(entity).ok()? {
            crate::keys::GiteaKey::Repo { .. } => {
                crate::view::listed_from_branches(section).then_some(crate::KIND_BRANCH)
            }
            _ => None,
        }
    }

    /// Every branch's tree is stored (the stored-trees pass of PR #2479):
    /// where the records keep the default branch, a branch's head and a
    /// pull request's head branch.
    /// Each open pull request's *Files* (the held-files pass, 2026-11-15):
    /// the `.diff` is the head's tree against the merge base's, so those two
    /// say when a held copy no longer stands, and the record's count of line
    /// comments when its threads no longer do.
    fn held_shape(&self) -> Option<knobas_source::held::HeldShape> {
        Some(knobas_source::held::HeldShape {
            kind: crate::KIND_PR,
            section: "files",
            state: &["state"],
            open: "open",
            base: &["merge_base"],
            head: &["head", "sha"],
            count: Some(&["review_comments"]),
        })
    }

    fn tree_shape(&self) -> Option<knobas_source::tree::TreeShape> {
        Some(knobas_source::tree::TreeShape {
            repository: crate::KIND_REPO,
            default_branch: &["default_branch"],
            branch: crate::KIND_BRANCH,
            branch_name: &["name"],
            branch_commit: &["commit", "id"],
            pull: Some(knobas_source::tree::PullShape {
                kind: crate::KIND_PR,
                head: &["head", "ref"],
                state: &["state"],
                open: "open",
            }),
        })
    }

    async fn read_tree(
        &self,
        repository: &str,
        commit: &str,
        held: &dyn knobas_source::tree::HeldTrees,
        cap: u64,
    ) -> Result<Option<knobas_source::tree::TreeRead>, SourceError> {
        crate::view::read_tree(self, repository, commit, held, cap)
            .await
            .map(Some)
    }

    fn tree_ask(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<knobas_source::tree::TreeAsk> {
        crate::view::tree_ask(self, entity, section, payload)
    }

    fn tree_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tree: &knobas_source::tree::StoredTree,
    ) -> Option<knobas_source::view::SourceView> {
        crate::view::tree_view(self, entity, section, payload, tree)
    }

    async fn read_blob(
        &self,
        repository: &str,
        commit: &str,
        path: &str,
        cap: u64,
    ) -> Result<Option<Vec<u8>>, SourceError> {
        crate::view::read_blob(self, repository, commit, path, cap).await
    }

    async fn read_archive(
        &self,
        repository: &str,
        commit: &str,
        wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
        each: &mut (dyn FnMut(String, Vec<u8>) + Send),
    ) -> Result<Option<u32>, SourceError> {
        crate::view::read_archive(self, repository, commit, wanted, each)
            .await
            .map(Some)
    }

    fn tip_branch(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<String> {
        crate::view::tip_branch(self, entity, section, payload)
    }

    async fn view_at_tip(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tip: &str,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        crate::view::at_tip(self, entity, section, payload, tip).await
    }

    fn mirror_listing(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<knobas_source::view::SourceView> {
        match self.key_of(entity).ok()? {
            crate::keys::GiteaKey::Repo { owner, repo } => {
                crate::view::from_branch_records(self, &owner, &repo, section, payload, under)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knobas_source::AuthMethod;

    fn instance() -> SourceInstance {
        SourceInstance {
            id: "gitea".to_owned(),
            kind: "gitea".to_owned(),
            display_name: "Tidewater Git".to_owned(),
            base_url: "https://gitea.tidewater.example".to_owned(),
            auth: Some(AuthMethod::Pat),
            secret: Some("tidewater-pat".to_owned()),
            account: None,
            config: serde_json::json!({}),
        }
    }

    /// The descriptor an instance reports is the *instance's*, not the
    /// template's: the id is the `EntityRef` namespace of everything it emits,
    /// and the name is what the sources view lists.
    #[test]
    fn an_instance_describes_itself_and_not_the_template() {
        let source = build(SourceInstance {
            id: "gitea-eu".to_owned(),
            ..instance()
        })
        .unwrap();
        let d = source.descriptor();
        assert_eq!(d.id, "gitea-eu");
        assert_eq!(d.adapter_kind, "gitea");
        assert_eq!(d.name, "Tidewater Git");
        // Everything else is still the template's.
        assert_eq!(d.entity_kinds.len(), 5);
        assert_eq!(d.write_ops, crate::descriptor_template().write_ops);
        // Including the 2026-08-25 budget ruling -- an instance cannot quietly
        // re-grant the sweep the template refuses it.
        assert_eq!(
            d.entity_kinds
                .iter()
                .map(|k| (k.id.as_str(), k.full_sync_exhaustive))
                .collect::<Vec<_>>(),
            vec![
                (crate::KIND_REPO, true),
                (crate::KIND_BRANCH, true),
                (crate::KIND_PR, false),
                (crate::KIND_COMMIT, false),
                (crate::KIND_TICKET, false),
            ]
        );
    }

    /// An id that cannot be an `EntityRef` namespace fails when the source is
    /// added, not on every run afterwards -- and the rule is the SPI's, so an
    /// id the engine refuses is refused here too.
    #[test]
    fn an_unusable_instance_id_is_refused_at_build_time() {
        for bad in ["", "gitea:eu", "monitor", "Gitea", "gitea_eu"] {
            let error = build(SourceInstance {
                id: bad.to_owned(),
                ..instance()
            })
            .err()
            .unwrap_or_else(|| panic!("{bad:?} must be refused"));
            assert!(
                matches!(error, SourceError::Protocol { message: ref m, .. } if m.contains(bad)),
                "{bad:?} -> {error:?}"
            );
        }
        // And the two shapes the contract names are accepted.
        for good in ["gitea", "gitea-eu"] {
            build(SourceInstance {
                id: good.to_owned(),
                ..instance()
            })
            .unwrap_or_else(|_| panic!("{good:?} is a valid instance id"));
        }
    }

    #[test]
    fn a_missing_secret_cannot_authenticate() {
        assert!(matches!(
            build(SourceInstance {
                secret: None,
                ..instance()
            }),
            Err(SourceError::Unauthorized { .. })
        ));
    }

    #[test]
    fn an_unsupported_auth_method_is_refused_at_build_time() {
        for auth in [
            None,
            Some(AuthMethod::UserPassword),
            Some(AuthMethod::OAuth),
        ] {
            let error = build(SourceInstance { auth, ..instance() }).err().unwrap();
            assert!(
                matches!(error, SourceError::Protocol { message: ref m, .. } if m.contains("token")),
                "{auth:?} -> {error:?}"
            );
        }
    }

    /// A config blob the schema does not describe is refused at add time, with
    /// the offending key named.
    #[test]
    fn a_config_the_schema_does_not_describe_is_refused_at_build_time() {
        let error = build(SourceInstance {
            config: serde_json::json!({ "owner": "tidewater" }),
            ..instance()
        })
        .err()
        .unwrap();
        assert!(
            matches!(error, SourceError::Protocol { message: ref m, .. } if m.contains("owner")),
            "{error:?}"
        );
    }

    /// Battery clause 5 from this adapter's side: an op the descriptor does not
    /// declare is refused **by name**, so a descriptor that drifted from its
    /// dispatch is diagnosable rather than merely broken.
    ///
    /// The base URL here is a real hostname nothing resolves to, so a refusal
    /// that leaked through to the network would surface as `Unreachable` and
    /// fail this rather than pass.
    #[tokio::test]
    async fn an_op_this_adapter_does_not_declare_is_refused_by_name() {
        let source = build(instance()).unwrap();
        for (op, name) in [
            (
                WriteOp::LogWork {
                    entity: "gitea:tidewater/payout-service/issues/7".to_owned(),
                    seconds: 60,
                    started: chrono::Utc::now(),
                    comment: String::new(),
                },
                "log_work",
            ),
            (
                WriteOp::TriggerBuild {
                    entity: "gitea:tidewater/payout-service".to_owned(),
                },
                "trigger_build",
            ),
            (
                WriteOp::RerunBuild {
                    entity: "gitea:tidewater/payout-service".to_owned(),
                },
                "rerun_build",
            ),
        ] {
            let refused = source.write(op).await.unwrap_err();
            assert!(
                matches!(refused, SourceError::Protocol { message: ref m, .. } if m.contains(name)),
                "{name}: {refused:?}"
            );
        }
    }

    /// A write aimed at another instance is refused rather than performed here
    /// with its key half: `tidewater/payout-service#142` is a plausible key on
    /// every Gitea, so believing the routing is how an approval lands on the
    /// wrong server.
    #[tokio::test]
    async fn a_write_for_another_source_is_refused_rather_than_performed_here() {
        let source = build(instance()).unwrap();
        let refused = source
            .write(WriteOp::Approve {
                entity: "gitea-eu:tidewater/payout-service#142".to_owned(),
                body: String::new(),
            })
            .await
            .unwrap_err();
        assert!(
            matches!(refused, SourceError::Protocol { message: ref m, .. } if m.contains("gitea-eu")),
            "{refused:?}"
        );
    }

    /// Each op is checked against the **shape** of id it acts on, before any
    /// path is built. A pull-request id handed to `create_branch` would compose
    /// `/repos/tidewater/payout-service#142/branches`; a repository id handed
    /// to `approve` would compose a review path with no index at all.
    #[tokio::test]
    async fn an_id_of_the_wrong_shape_is_refused_before_a_path_is_built() {
        let source = build(instance()).unwrap();
        let repo = "gitea:tidewater/payout-service";
        let pull = "gitea:tidewater/payout-service#142";
        let branch = "gitea:tidewater/payout-service@refs/heads/main";
        let issue = "gitea:tidewater/payout-service/issues/7";

        for (op, expected) in [
            (
                WriteOp::CreateBranch {
                    entity: pull.to_owned(),
                    name: "feature/x".to_owned(),
                    from_ref: "main".to_owned(),
                },
                "not a repository",
            ),
            (
                WriteOp::CreatePullRequest {
                    entity: branch.to_owned(),
                    title: "t".to_owned(),
                    body: String::new(),
                    head: "feature/x".to_owned(),
                    base: "main".to_owned(),
                },
                "not a repository",
            ),
            (
                WriteOp::Comment {
                    entity: repo.to_owned(),
                    body: "on what?".to_owned(),
                },
                "not a pull request",
            ),
            (
                WriteOp::Approve {
                    entity: repo.to_owned(),
                    body: String::new(),
                },
                "not a pull request",
            ),
            (
                WriteOp::Approve {
                    entity: issue.to_owned(),
                    body: String::new(),
                },
                "not a pull request",
            ),
            (
                WriteOp::Transition {
                    entity: pull.to_owned(),
                    status: "closed".to_owned(),
                },
                "not an issue",
            ),
            (
                WriteOp::Transition {
                    entity: issue.to_owned(),
                    status: "Done".to_owned(),
                },
                "open or closed",
            ),
            (
                WriteOp::CreateTicket {
                    entity: issue.to_owned(),
                    title: "t".to_owned(),
                    body: String::new(),
                    ticket_type: "Task".to_owned(),
                },
                "not a repository",
            ),
        ] {
            let refused = source.write(op).await.unwrap_err();
            assert!(
                matches!(refused, SourceError::Protocol { message: ref m, .. } if m.contains(expected)),
                "{expected}: {refused:?}"
            );
        }
    }
}
