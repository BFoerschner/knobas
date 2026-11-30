//! The source views this adapter draws (ADR-0020, issue #661).
//!
//! A **commit** opens on its overview (who, when, its parents, its whole
//! message) and has its diff as a second, deferred tab; its toolbar offers *New
//! branch…* from it ([`act`], #707). A **pull request** is
//! [`pr`]'s, a **branch** is [`branch`]'s and a **repository** is
//! [`repo`]'s (#663).
//!
//! Every read here is live and nothing is stored (rule 1); what stands at a
//! whole commit sha the app may keep in memory ([`standing`], ADR-0032). A refusal is the
//! error it maps to, so the detail says *Showing the mirror* and why. A few
//! parts of a view are drawn without what they could not read, saying so: a
//! pull request's checks (#710) and labels (#1194) on any failure, and its
//! comments where Gitea refuses the token's scope for them, naming it
//! ([`grants::unread`], #2042).

use knobas_source::SourceError;
pub(super) use knobas_source::view::ago;
use knobas_source::view::{Block, Fact, SourceView, ViewRow, ViewSection};

use crate::keys::{self, GiteaKey};
use crate::model::{CommitDetail, Signature, UserRef};
use crate::source::GiteaSource;

mod act;
pub(crate) use act::{EMPTY, MIRRORED};
mod branch;
mod checks;
pub(crate) mod compare;
mod files;
mod grants;
pub(crate) mod pr;
mod repo;
mod rows;

/// The commit view's first tab.
const OVERVIEW: &str = "overview";
/// The commit view's diff tab.
const DIFF: &str = "diff";

/// How many characters of an object id a reader is shown where the whole one
/// would be noise.
const SHORT_SHA: usize = 10;

/// The view of `entity`, or `None` for a kind this adapter draws nothing for.
///
/// # Errors
///
/// [`SourceError::Protocol`] for an id that is not this source's, or a
/// section the kind's view does not have; otherwise whatever Gitea's answer
/// maps to.
pub(crate) async fn draw(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
) -> Result<Option<SourceView>, SourceError> {
    let key = source.key_of(entity)?;
    let mut view = match &key {
        GiteaKey::Commit { owner, repo, sha } => {
            commit(source, entity, owner, repo, sha, section).await?
        }
        GiteaKey::Pr {
            owner,
            repo,
            number,
        } => pr::draw(source, entity, owner, repo, *number, section).await?,
        GiteaKey::Branch {
            owner,
            repo,
            branch,
        } => branch::draw(source, entity, owner, repo, branch, section).await?,
        // Any two commits' diff (#2271): the compare alone, no record read.
        GiteaKey::Repo { owner, repo } if section.is_some_and(compare::owns) => {
            let section = section.unwrap_or_default();
            SourceView::new(vec![
                compare::read(source, entity, owner, repo, section).await?,
            ])
        }
        GiteaKey::Repo { owner, repo } => repo::draw(source, entity, owner, repo, section).await?,
        // An issue's detail is the ticket's, drawn from the mirror (#1206).
        GiteaKey::Issue { .. } => return Ok(None),
    };
    // What the view offers is the entity's answer; what the token may make
    // of it is Gitea's, asked once the view knows which writes it offers
    // (#2030).
    let (owner, repo) = key.repository();
    grants::narrow(source, owner, repo, &mut view).await;
    Ok(Some(view))
}

/// What the view of `entity` at `section` stands at (ADR-0032, #2239):
/// [`Standing::Fixed`] for a commit's diff and its tree's sections at a full
/// sha, for a branch's or repository's tree sections that name the sha
/// they are read at (#2241), and for a repository's compare between two full
/// shas ([`compare`]), which no push can change and which offer no write.
/// [`Standing::Moving`] for what is read by a moving reference and offers no
/// write: a repository's branch list, and a branch's or repository's tree
/// sections that read the tip first (#2242). A compare by branch names stays
/// live: the Compare tab is not told of a moved one (`view:fresh`), so a kept
/// diff would stand until the next ask. Everything else is live. A commit's
/// overview is not fixed (its checks move), and neither is its whole view
/// (its toolbar reads the repository).
///
/// [`Standing::Fixed`]: knobas_source::view::Standing::Fixed
/// [`Standing::Moving`]: knobas_source::view::Standing::Moving
pub(crate) fn standing(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
) -> knobas_source::view::Standing {
    use knobas_source::view::Standing;
    match (source.key_of(entity), section) {
        (Ok(GiteaKey::Commit { sha, .. }), Some(id))
            if is_full_sha(&sha) && (id == DIFF || files::owns(id)) =>
        {
            Standing::Fixed
        }
        (Ok(GiteaKey::Repo { .. }), Some(id)) if compare::fixed(id) => Standing::Fixed,
        (Ok(GiteaKey::Branch { .. } | GiteaKey::Repo { .. }), Some(id)) if files::names_sha(id) => {
            Standing::Fixed
        }
        (Ok(GiteaKey::Branch { .. } | GiteaKey::Repo { .. }), Some(id)) if files::owns(id) => {
            Standing::Moving
        }
        (Ok(GiteaKey::Repo { .. }), Some(repo::BRANCHES)) => Standing::Moving,
        // The latest commits of a branch, or of a repository's default
        // branch, move with every push and carry no action: kept, and read
        // again behind (the smoothness pass of PR #2479).
        (Ok(GiteaKey::Branch { .. } | GiteaKey::Repo { .. }), Some(repo::COMMITS)) => {
            Standing::Moving
        }
        _ => Standing::Live,
    }
}

/// What a branch's or repository's tree section draws from a stored tree
/// (the stored-trees pass of PR #2479): see [`files::stored_ask`].
pub(crate) fn tree_ask(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<knobas_source::tree::TreeAsk> {
    let id = section.filter(|id| files::owns(id))?;
    match source.key_of(entity).ok()? {
        GiteaKey::Branch {
            owner,
            repo,
            branch,
        } => files::stored_ask(
            source,
            &owner,
            &repo,
            files::Of::Branch(&branch),
            id,
            payload,
        ),
        GiteaKey::Repo { owner, repo } if !compare::owns(id) => {
            files::stored_ask(source, &owner, &repo, files::Of::Repository, id, payload)
        }
        _ => None,
    }
}

/// The bytes of `path` in `repository`'s tree at `commit`, read whole as the
/// file's own read reads them (`raw/{path}?ref={commit}`), or `None` past
/// `cap` (the forge-rounds pass, 2026-11-15: a default branch's README, for
/// the store).
///
/// # Errors
///
/// What Gitea's answer maps to.
pub(crate) async fn read_blob(
    source: &GiteaSource,
    repository: &str,
    commit: &str,
    path: &str,
    cap: u64,
) -> Result<Option<Vec<u8>>, SourceError> {
    let GiteaKey::Repo { owner, repo } = source.key_of(repository)? else {
        return Err(SourceError::protocol(format!(
            "gitea: {repository:?} is not a repository"
        )));
    };
    if !is_full_sha(commit) {
        return Err(SourceError::protocol(format!(
            "gitea: {commit:?} is not a whole commit id"
        )));
    }
    let cap = usize::try_from(cap).unwrap_or(usize::MAX);
    let raw = source
        .client
        .raw_whole(&owner, &repo, path, commit, cap)
        .await?;
    Ok((!raw.cut).then_some(raw.bytes))
}

/// Every file of `repository`'s tree at `commit` that `wanted` names, from
/// one archive (the everything-search decisions, 2026-11-20, D3): spooled to
/// an anonymous temporary file, then read entry by entry. An entry's path
/// loses its first component, the archive's folder; one larger than
/// `code_text::SIZE_CAP`, not a regular file, or whose path was already
/// handed, is skipped unread, and an archive that unpacks past
/// [`knobas_core::code_archive::UNPACKED_CAP`] fails (#2700). Answers the
/// requests sent: one.
///
/// # Errors
///
/// What Gitea's answer maps to; a protocol error for an archive that cannot
/// be read.
pub(crate) async fn read_archive(
    source: &GiteaSource,
    repository: &str,
    commit: &str,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> Result<u32, SourceError> {
    let GiteaKey::Repo { owner, repo } = source.key_of(repository)? else {
        return Err(SourceError::protocol(format!(
            "gitea: {repository:?} is not a repository"
        )));
    };
    if !is_full_sha(commit) {
        return Err(SourceError::protocol(format!(
            "gitea: {commit:?} is not a whole commit id"
        )));
    }
    let mut spool = tempfile::tempfile().map_err(|error| {
        SourceError::protocol(format!("gitea: no spool for an archive: {error}"))
    })?;
    source
        .client
        .archive_to(&owner, &repo, commit, &mut spool)
        .await?;
    let unpack =
        move || unpack_archive(spool, knobas_core::code_archive::UNPACKED_CAP, wanted, each);
    match tokio::runtime::Handle::try_current().map(|handle| handle.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(unpack)?,
        _ => unpack()?,
    }
    Ok(1)
}

/// [`read_archive`]'s reading of the spooled `.tar.gz`: the code hosts'
/// one unpack ([`knobas_core::code_archive::unpack`]), held to `cap`
/// unpacked bytes.
pub(crate) fn unpack_archive(
    spool: std::fs::File,
    cap: u64,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> Result<(), SourceError> {
    knobas_core::code_archive::unpack(spool, cap, wanted, each)
        .map_err(|error| SourceError::protocol(format!("gitea: an unreadable archive: {error}")))
}

/// The branch whose head a branch's or repository's tree section that names
/// no commit reads (the forge-rounds pass, 2026-11-15): see
/// [`files::tip_branch`].
pub(crate) fn tip_branch(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<String> {
    let id = section.filter(|id| files::owns(id))?;
    match source.key_of(entity).ok()? {
        GiteaKey::Branch {
            owner,
            repo,
            branch,
        } => files::tip_branch(
            source,
            &owner,
            &repo,
            files::Of::Branch(&branch),
            id,
            payload,
        ),
        GiteaKey::Repo { owner, repo } if !compare::owns(id) => {
            files::tip_branch(source, &owner, &repo, files::Of::Repository, id, payload)
        }
        _ => None,
    }
}

/// A branch's or repository's tree section that names no commit, read at
/// `tip`, the commit the mirror holds at the head of the branch
/// [`tip_branch`] names: see [`files::read_at_tip`]. `None` for a section
/// [`tip_branch`] names no branch for. Tree sections offer no write, so
/// nothing is narrowed (`grants`).
///
/// # Errors
///
/// What Gitea's answer maps to.
pub(crate) async fn at_tip(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    tip: &str,
) -> Result<Option<SourceView>, SourceError> {
    let Some(id) = section.filter(|id| files::owns(id)) else {
        return Ok(None);
    };
    let section = match source.key_of(entity)? {
        GiteaKey::Branch {
            owner,
            repo,
            branch,
        } if !files::names_sha(id) => {
            files::read_at_tip(
                source,
                &owner,
                &repo,
                files::Of::Branch(&branch),
                id,
                &branch,
                tip,
            )
            .await?
        }
        GiteaKey::Repo { owner, repo } if !compare::owns(id) && !files::names_sha(id) => {
            let Ok(record) = serde_json::from_value::<rows::RepoRecord>(payload.clone()) else {
                return Ok(None);
            };
            let branch = record.default_branch().to_owned();
            files::read_at_tip(
                source,
                &owner,
                &repo,
                files::Of::Repository,
                id,
                &branch,
                tip,
            )
            .await?
        }
        _ => return Ok(None),
    };
    Ok(Some(SourceView::new(vec![section])))
}

/// A branch's or repository's tree section drawn from a stored tree, as
/// Gitea's read at the same commit draws it: see [`files::stored_view`].
pub(crate) fn tree_view(
    source: &GiteaSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    tree: &knobas_source::tree::StoredTree,
) -> Option<SourceView> {
    let id = section.filter(|id| files::owns(id))?;
    let section = match source.key_of(entity).ok()? {
        GiteaKey::Branch { branch, .. } => {
            files::stored_view(files::Of::Branch(&branch), id, tree, payload)?
        }
        GiteaKey::Repo { .. } if !compare::owns(id) => {
            files::stored_view(files::Of::Repository, id, tree, payload)?
        }
        _ => return None,
    };
    Some(SourceView::new(vec![section]))
}

/// The levels of a repository's tree at `commit` the store lacks: see
/// [`files::read_tree`].
pub(crate) async fn read_tree(
    source: &GiteaSource,
    repository: &str,
    commit: &str,
    held: &dyn knobas_source::tree::HeldTrees,
    cap: u64,
) -> Result<knobas_source::tree::TreeRead, SourceError> {
    let GiteaKey::Repo { owner, repo } = source.key_of(repository)? else {
        return Err(SourceError::protocol(format!(
            "gitea: {repository:?} is not a repository"
        )));
    };
    if !is_full_sha(commit) {
        return Err(SourceError::protocol(format!(
            "gitea: {commit:?} is not a whole commit sha"
        )));
    }
    files::read_tree(source, &owner, &repo, commit, held, cap).await
}

/// Whether a repository's `section` is drawn from its branch records
/// ([`from_branch_records`]): its branches, and its latest commits, whose
/// first is its default branch's tip.
pub(crate) fn listed_from_branches(section: Option<&str>) -> bool {
    matches!(section, Some(repo::BRANCHES | repo::COMMITS))
}

/// A repository's `branches` or `commits` section from the records the sync
/// wrote (ADR-0042 as amended 2026-11-12, the inner-pages pass of PR #2479):
/// `payload` the repository's, `under` its branches'. The branches are the
/// source's own rows over the same records, in the source's order, so a
/// branch list nothing changed since the sync reads the same as the source's
/// answer. The commits are the one the mirror knows: the default branch's
/// tip, the first row the source draws, with no count, since the mirror
/// holds no count of the branch's history; the source's read behind brings
/// the rest after it and the count. `None` for a record that is no
/// repository's, a section drawn otherwise, or a repository with no commit.
pub(crate) fn from_branch_records(
    source: &GiteaSource,
    owner: &str,
    name: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    under: &[serde_json::Value],
) -> Option<SourceView> {
    let record: rows::RepoRecord = serde_json::from_value(payload.clone()).ok()?;
    let mut listing = rows::Paged {
        items: under
            .iter()
            .filter_map(|raw| serde_json::from_value::<rows::ListedBranch>(raw.clone()).ok())
            .collect(),
        cut: false,
    };
    // A repository with a commit has a branch: no record under it is nothing synced yet, not an empty list.
    if listing.items.is_empty() {
        return None;
    }
    repo::sort_branches(&record, &mut listing.items);
    let section = match section {
        Some(repo::BRANCHES) => repo::branches(source, &record, owner, name, &listing),
        Some(repo::COMMITS) => {
            if record.repo.empty {
                return None;
            }
            let default = record.default_branch();
            let tip = listing
                .items
                .iter()
                .find(|branch| branch.name == default)?
                .commit
                .as_ref()?;
            repo::latest_commits(vec![rows::commit_row(&source.id, owner, name, tip)], None)
        }
        _ => return None,
    };
    Some(SourceView::new(vec![section]))
}

/// The bytes of the file at `path` in `entity`'s tree (#2256): at `commit`
/// where the shell hands one back from a file block, else at the entity's own
/// reference -- a commit's sha, a branch, a repository's default branch.
///
/// # Errors
///
/// [`SourceError::Protocol`] for an id that is not this source's, a kind
/// with no tree (a pull request, an issue), or a path that is no file;
/// otherwise whatever Gitea's answer maps to.
pub(crate) async fn file_bytes(
    source: &GiteaSource,
    entity: &str,
    path: &str,
    commit: Option<&str>,
    cap: u64,
) -> Result<knobas_source::view::FileBytes, SourceError> {
    let key = source.key_of(entity)?;
    let at = match (&key, commit) {
        (GiteaKey::Pr { .. } | GiteaKey::Issue { .. }, _) => {
            return Err(SourceError::protocol(format!(
                "gitea: {entity:?} has no tree to read {path:?} from"
            )));
        }
        (_, Some(commit)) => commit.to_owned(),
        (GiteaKey::Commit { sha, .. }, None) => sha.clone(),
        (GiteaKey::Branch { branch, .. }, None) => branch.clone(),
        (GiteaKey::Repo { owner, repo }, None) => {
            let record: rows::RepoRecord = source.client.repo_as(owner, repo).await?;
            record.default_branch().to_owned()
        }
    };
    let (owner, repo) = key.repository();
    files::bytes(source, owner, repo, &at, path, cap).await
}

/// What [`file_bytes`] stands at: fixed where the read is at a full sha (one
/// handed back, or a commit entity's own), live where it reads by a name.
pub(crate) fn bytes_standing(
    source: &GiteaSource,
    entity: &str,
    commit: Option<&str>,
) -> knobas_source::view::Standing {
    use knobas_source::view::Standing;
    let at = match (source.key_of(entity), commit) {
        (Ok(GiteaKey::Pr { .. } | GiteaKey::Issue { .. }) | Err(_), _) => None,
        (Ok(_), Some(sha)) => Some(sha.to_owned()),
        (Ok(GiteaKey::Commit { sha, .. }), None) => Some(sha),
        (Ok(_), None) => None,
    };
    if at.is_some_and(|sha| is_full_sha(&sha)) {
        Standing::Fixed
    } else {
        Standing::Live
    }
}

pub(crate) use files::tree_sections;
/// Whether `sha` is a whole object id (`knobas_core`'s one check).
pub(crate) use knobas_core::checkout::open::is_full_sha;

/// A commit: *Overview* and *Diff*. The diff is deferred (#2319, ADR-0036):
/// the commit tab reads it local-first, from a checkout that holds the
/// commit, and only otherwise as this view's `diff` section, so the whole
/// view reading it too would cost a request every opening.
async fn commit(
    source: &GiteaSource,
    entity: &str,
    owner: &str,
    repo: &str,
    sha: &str,
    section: Option<&str>,
) -> Result<SourceView, SourceError> {
    let sections = match section {
        None => {
            // The whole view's toolbar (#707): a branch from this commit, in
            // its repository -- disabled on a mirror, which Gitea refuses a
            // branch on (#722), as the branch and repository views have it.
            let (record, overview) = tokio::try_join!(
                source.client.repo_as::<rows::RepoRecord>(owner, repo),
                commit_overview(source, owner, repo, sha),
            )?;
            let diff = ViewSection {
                id: DIFF.to_owned(),
                title: "Diff".to_owned(),
                count: None,
                deferred: true,
                blocks: Vec::new(),
            };
            let new_branch = act::new_branch(
                Some(act::repo_id(source, owner, repo)),
                vec![knobas_source::view::ChoiceOption::new(sha, short(sha))],
                record.repo.mirror.then(|| act::MIRRORED.to_owned()),
            );
            return Ok(SourceView {
                sections: vec![overview, diff],
                actions: vec![new_branch],
            });
        }
        Some(OVERVIEW) => vec![commit_overview(source, owner, repo, sha).await?],
        Some(DIFF) => vec![commit_diff(source, owner, repo, sha).await?],
        // The tree at this commit (#2239): the Files tab's sections, read at
        // the sha, which no tab of a commit's view names yet.
        Some(id) if files::owns(id) => {
            vec![files::read(source, owner, repo, files::Of::Commit(sha), id).await?]
        }
        Some(other) => {
            return Err(SourceError::protocol(format!(
                "gitea: a commit's view has no section {other:?} (asked for {entity:?})"
            )));
        }
    };
    Ok(SourceView::new(sections))
}

async fn commit_overview(
    source: &GiteaSource,
    owner: &str,
    repo: &str,
    sha: &str,
) -> Result<ViewSection, SourceError> {
    let (record, checks) = tokio::join!(
        source.client.commit(owner, repo, sha),
        checks::block(source, owner, repo, sha),
    );
    let record = record?;
    let mut blocks = overview_blocks(&source.id, owner, repo, &record);
    // Right after the facts (#710): whether it is green is the next thing
    // asked of a commit.
    if let Some(checks) = checks {
        blocks.insert(1, checks);
    }
    Ok(ViewSection {
        id: OVERVIEW.to_owned(),
        title: "Overview".to_owned(),
        count: None,
        deferred: false,
        blocks,
    })
}

async fn commit_diff(
    source: &GiteaSource,
    owner: &str,
    repo: &str,
    sha: &str,
) -> Result<ViewSection, SourceError> {
    let text = source.client.commit_diff(owner, repo, sha).await?;
    let (files, truncated) = knobas_source::diff::parse_view(&text);
    Ok(ViewSection {
        id: DIFF.to_owned(),
        title: "Diff".to_owned(),
        count: Some(files.len() as u64),
        deferred: false,
        blocks: vec![Block::Diff {
            files,
            truncated,
            commentable: None,
            gone: Vec::new(),
            range: None,
        }],
    })
}

/// The overview's blocks: facts, then the parents, then the message.
///
/// The committer is named only where it is not the author -- a rebase, a
/// merge through the web UI -- since repeating the author's name under a
/// second label is a line that says nothing. Its time is always shown: the
/// commit time is the one a branch's history is ordered by.
fn overview_blocks(source_id: &str, owner: &str, repo: &str, record: &CommitDetail) -> Vec<Block> {
    let inner = record.commit.as_ref();
    let author = inner.and_then(|c| c.author.as_ref());
    let committer = inner.and_then(|c| c.committer.as_ref());

    let mut facts = vec![
        fact("Commit", short(&record.sha)),
        fact("SHA", record.sha.clone()),
    ];
    let author_name = author
        .and_then(person)
        .or_else(|| login(record.author.as_ref()));
    if let Some(name) = author_name {
        facts.push(fact("Author", name));
    }
    if let Some(when) = author.and_then(|a| a.date.as_deref()) {
        facts.push(fact("Authored", when_of(when)));
    }
    if let Some(committer) = committer {
        let same_person =
            author.is_some_and(|a| a.name == committer.name && a.email == committer.email);
        if !same_person && let Some(name) = person(committer) {
            facts.push(fact("Committer", name));
        }
        if let Some(when) = committer.date.as_deref() {
            facts.push(fact("Committed", when_of(when)));
        }
    }

    let mut blocks = vec![Block::Facts { facts }];
    if !record.parents.is_empty() {
        blocks.push(Block::Entities {
            title: Some(if record.parents.len() == 1 {
                "Parent".to_owned()
            } else {
                "Parents".to_owned()
            }),
            rows: record
                .parents
                .iter()
                .map(|parent| ViewRow {
                    // The address the parent would have; the app clears it
                    // where the mirror does not hold that commit (rule 7).
                    entity_id: Some(format!(
                        "{source_id}:{}",
                        keys::commit_key(owner, repo, &parent.sha)
                    )),
                    title: short(&parent.sha),
                    meta: None,
                    tone: None,
                    chip: None,
                    url: sibling_url(record, &parent.sha),
                    commit: None,
                    author: None,
                })
                .collect(),
        });
    }
    let message = inner
        .and_then(|c| c.message.as_deref())
        .map(str::trim_end)
        .unwrap_or_default();
    if !message.is_empty() {
        blocks.push(Block::Text {
            text: message.to_owned(),
            markdown: false,
        });
    }
    blocks
}

fn fact(label: &str, value: String) -> Fact {
    Fact {
        label: label.to_owned(),
        value,
        tone: None,
        account: None,
    }
}

fn short(sha: &str) -> String {
    sha.chars().take(SHORT_SHA).collect()
}

/// A Gitea account's login, where it has a non-blank one.
fn login(user: Option<&UserRef>) -> Option<String> {
    user.and_then(|u| u.login.clone())
        .filter(|l| !l.trim().is_empty())
}

/// A Gitea account's profile name, where it set one (F-107).
fn profile_name(user: Option<&UserRef>) -> Option<String> {
    user.and_then(|u| u.full_name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// What to call a Gitea account (F-107): the profile's name, else its
/// login, as a ticket's card names its people. `None` with neither.
fn name_of(user: Option<&UserRef>) -> Option<String> {
    profile_name(user).or_else(|| login(user))
}

/// A fact naming `user` by [`name_of`] in `value`, carrying the login as
/// its account, so the app knows the reader's own and what to send.
fn person_fact(label: &str, value: String, user: Option<&UserRef>) -> Fact {
    Fact {
        account: login(user),
        ..fact(label, value)
    }
}

/// `Name <email>`, or whichever half git recorded.
fn person(signature: &Signature) -> Option<String> {
    let name = signature
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let email = signature
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    match (name, email) {
        (Some(name), Some(email)) => Some(format!("{name} <{email}>")),
        (Some(name), None) => Some(name.to_owned()),
        (None, Some(email)) => Some(format!("<{email}>")),
        (None, None) => None,
    }
}

/// A git time to the minute, in the offset it was recorded in -- an author's
/// own clock is part of what the time says. Verbatim where it does not parse.
fn when_of(raw: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|t| t.format("%Y-%m-%d %H:%M %:z").to_string())
        .unwrap_or_else(|_| raw.to_owned())
}

/// The web page of another commit in the same repository, made from this
/// commit's own: Gitea's is `<base>/<owner>/<repo>/commit/<sha>`.
fn sibling_url(record: &CommitDetail, sha: &str) -> Option<String> {
    let own = record.html_url.as_deref()?;
    let base = own.strip_suffix(record.sha.as_str())?;
    base.ends_with("/commit/").then(|| format!("{base}{sha}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    fn at(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&Utc)
    }

    /// The boundaries of the shell's `ago()`, which this mirrors.
    #[test]
    fn an_age_reads_as_the_shells_does() {
        let now = at("2026-08-22T12:00:00Z");
        for (then, said) in [
            ("2026-08-22T12:05:00Z", "just now"),
            ("2026-08-22T11:59:40Z", "just now"),
            ("2026-08-22T11:59:00Z", "1 min ago"),
            ("2026-08-22T11:01:00Z", "59 min ago"),
            ("2026-08-22T11:00:00Z", "1 h ago"),
            ("2026-08-21T12:31:00Z", "23 h ago"),
            ("2026-08-21T12:00:00Z", "2026-08-21"),
        ] {
            assert_eq!(ago(at(then), now), said, "{then}");
        }
    }

    /// D3: an archive's entries, the first component (the archive's folder)
    /// stripped, `wanted` obeyed, an entry past the size cap and a link
    /// skipped unread.
    #[test]
    fn an_archive_hands_over_the_wanted_files_by_their_path_in_the_tree() {
        use std::io::Write as _;
        let mut spool = tempfile::tempfile().unwrap();
        {
            let gz = flate2::write::GzEncoder::new(&mut spool, flate2::Compression::fast());
            let mut builder = tar::Builder::new(gz);
            let mut add = |path: &str, bytes: &[u8]| {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append_data(&mut header, path, bytes).unwrap();
            };
            add(
                "ledger-gateway/src/SettleBridgeServer.java",
                b"class SettleBridgeServer {}",
            );
            add("ledger-gateway/README.md", b"The ledger gateway.");
            add(
                "ledger-gateway/big.json",
                &vec![b'x'; usize::try_from(knobas_core::code_text::SIZE_CAP).unwrap() + 1],
            );
            let mut link = tar::Header::new_gnu();
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_size(0);
            link.set_cksum();
            builder
                .append_link(&mut link, "ledger-gateway/link", "README.md")
                .unwrap();
            builder
                .into_inner()
                .unwrap()
                .finish()
                .unwrap()
                .flush()
                .unwrap();
        }
        let mut got: Vec<(String, Vec<u8>)> = Vec::new();
        let wanted = |path: &str| path != "README.md";
        unpack_archive(spool, 1 << 30, &wanted, &mut |path, bytes| {
            got.push((path, bytes))
        })
        .unwrap();
        assert_eq!(
            got,
            [(
                "src/SettleBridgeServer.java".to_owned(),
                b"class SettleBridgeServer {}".to_vec()
            )]
        );
    }

    /// A `.tar.gz` of `entries` (path, bytes), as Gitea answers an archive.
    fn gzipped_tar(entries: &[(&str, &[u8])]) -> std::fs::File {
        use std::io::Write as _;
        let mut spool = tempfile::tempfile().unwrap();
        {
            let gz = flate2::write::GzEncoder::new(&mut spool, flate2::Compression::best());
            let mut builder = tar::Builder::new(gz);
            for (path, bytes) in entries {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append_data(&mut header, path, *bytes).unwrap();
            }
            builder
                .into_inner()
                .unwrap()
                .finish()
                .unwrap()
                .flush()
                .unwrap();
        }
        spool
    }

    /// #2700: a path the archive holds twice is handed once, the first
    /// time, so repeating one wanted file cannot fill the host's memory.
    #[test]
    fn a_path_the_archive_holds_twice_is_handed_once() {
        let spool = gzipped_tar(&[
            ("top/README.md", b"first\n"),
            ("top/README.md", b"second\n"),
            ("top/docs/a.txt", b"a\n"),
        ]);
        let mut got: Vec<(String, Vec<u8>)> = Vec::new();
        unpack_archive(spool, 1 << 20, &|_| true, &mut |path, bytes| {
            got.push((path, bytes))
        })
        .unwrap();
        assert_eq!(
            got,
            [
                ("README.md".to_owned(), b"first\n".to_vec()),
                ("docs/a.txt".to_owned(), b"a\n".to_vec()),
            ]
        );
    }

    /// #2700: a small `.tar.gz` that inflates past the cap fails the read,
    /// even where the large entry is one nobody wants.
    #[test]
    fn an_archive_that_inflates_past_the_cap_fails() {
        let zeros = vec![0_u8; 4 << 20];
        let entries: [(&str, &[u8]); 2] = [("top/zeros.bin", &zeros), ("top/README.md", b"r\n")];
        let spool = gzipped_tar(&entries);
        assert!(spool.metadata().unwrap().len() < 64 << 10, "it compresses");
        let error =
            unpack_archive(spool, 1 << 20, &|_| true, &mut |_, _| {}).expect_err("past the cap");
        assert!(
            error.to_string().contains("unpacks past knobas' cap"),
            "{error}"
        );

        let mut got: Vec<String> = Vec::new();
        unpack_archive(gzipped_tar(&entries), 8 << 20, &|_| true, &mut |path, _| {
            got.push(path);
        })
        .expect("under the cap");
        assert_eq!(got, ["README.md"]);
    }
}
