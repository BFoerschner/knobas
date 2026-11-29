//! The job's conversation (#819, spec #808 "Signals, conversation and
//! proposals"; requirements R-5.1 to R-5.5): the thread a ticket carries, who
//! of it is new since the reader last looked, and which comments mention them.
//!
//! Two reads, each its own command on the entity module:
//!
//! * [`visit`] -- **last visit**. Opening a job writes one `visited` line to the
//!   activity stream and answers the one before it, so "new since your last
//!   visit" means since the reader last opened this ticket in knobas. The
//!   stream is the record (R-5.5 names it); there is no table of visits.
//! * [`thread`] -- the **comments**, and nothing else (#2163: the status-move
//!   and pull-request lines of #819 and #929 are retired). The comments are
//!   read where the ticket's kind declares its thread ([`comments_of`],
//!   #2682); *mentions me* is matched in each body against the identity
//!   `@me` resolves to.
//!
//! # A `visited` line is bookkeeping, not work
//!
//! It is an action the reader took, so its actor is `user`, and it says
//! nothing about what they did all afternoon. The worklog draft leaves it out
//! (`time::worklog`'s `NOT_WORK`), and so does the activity read the history
//! panel and the status bar draw from (`knobas_core::activity::recent`):
//! a line per opened job would push every real change off both.
use chrono::{DateTime, Utc};
use knobas_core::entity::EntityRef;
use sqlx::{PgPool, Row};

use crate::IpcError;

/// The activity verb a job's opening writes.
pub use knobas_core::activity::VISITED;

/// The actor of a visit: the reader, like every action they take.
const ACTOR: &str = "user";

/// The newest visit to `$1` before this one.
///
/// Through `0001`'s `activity_entity_idx (entity_id, at desc)`.
const LAST_VISIT: &str = "select max(at) from knobas.activity
    where entity_id = $1 and verb = $2 and actor = $3";

/// Record that the reader opened `entity_id`, and answer when they last did
/// before now -- `None` for a first visit.
///
/// The read and the line are one transaction, so two windows opening the same
/// job at once each answer a visit that really happened before theirs.
///
/// # Errors
///
/// `invalid` for something that is not an entity id, `not_found` for one the
/// database does not know, `internal` for a query failure.
pub async fn visit(pool: &PgPool, entity_id: &str) -> Result<Option<DateTime<Utc>>, IpcError> {
    let entity = EntityRef::parse(entity_id).map_err(IpcError::invalid)?;
    let id = entity.to_string();
    let known: Option<(String,)> = sqlx::query_as("select id from knobas.entity where id = $1")
        .bind(&id)
        .fetch_optional(pool)
        .await?;
    if known.is_none() {
        return Err(IpcError::not_found(format!("{id} is not in the mirror")));
    }
    let mut tx = pool.begin().await?;
    let before: Option<DateTime<Utc>> = sqlx::query_scalar(LAST_VISIT)
        .bind(&id)
        .bind(VISITED)
        .bind(ACTOR)
        .fetch_one(&mut *tx)
        .await?;
    knobas_core::activity::record_with(
        &mut *tx,
        ACTOR,
        VISITED,
        Some(&entity),
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(before)
}

/// One comment of a thread.
///
/// Issue #819.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ThreadComment {
    /// Who wrote it, as the source names them to a person (Jira's
    /// `displayName`), else their account. `None` when the record says nobody.
    pub author: Option<String>,
    /// When it was written. `None` when the source's stamp is absent or reads
    /// as no time: such a comment keeps its place in the source's order.
    ///
    /// RFC 3339 on the wire.
    pub at: Option<DateTime<Utc>>,
    /// The text as the source wrote it, untrusted. Drawn by
    /// [`markup`](Self::markup), never as HTML.
    pub body: String,
    /// How the source writes it (#2308), as the ticket's kind declares:
    /// `jira_wiki` for Jira, `text` where nothing is declared.
    pub markup: knobas_source::Markup,
    /// The reader wrote it: its author's account is one of the identity's.
    pub mine: bool,
    /// The body names the reader (R-5.3), by [`mentions`]'s rule.
    ///
    /// `@name` or Jira's `[~name]`, for an account `@me` resolves to.
    pub mentions_me: bool,
}

/// A ticket's thread, oldest first.
///
/// Issue #819.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Thread {
    /// In the source's order, oldest first.
    pub comments: Vec<ThreadComment>,
    /// The accounts `@me` resolves to, so the shell can mark `@name` in a body
    /// by the same identity this read matched.
    pub me: Vec<String>,
}

/// The record a thread is read off, with what says where it is.
const ITEM: &str = "select payload, source_id, kind from sync.item where entity_id = $1";

/// The comments of `payload`, read where its kind declares its thread
/// (`KindPaths::comments`, #2682), each marked against the identity `me`.
///
/// Until #2682 this read two fixed spellings, Jira's `fields.comment.comments`
/// and the mock adapter's `comments`, and each entry's four fields at keys of
/// its own (ADR-0007). Now every adapter says where its thread is, Jira and
/// the mock included, and a source of any shape gets a conversation.
///
/// **Failure direction: a miss is an empty thread**, never a wrong one: a
/// kind that declares no thread, or a payload whose declared list is not an
/// array, reads as no comments, and the summary says *No comments yet*.
fn comments_of(
    payload: &serde_json::Value,
    paths: Option<&knobas_source::KindPaths>,
    me: &[String],
) -> Vec<ThreadComment> {
    let Some(paths) = paths else {
        return Vec::new();
    };
    knobas_core::payload::resolve_comments(payload, &paths.comments)
        .into_iter()
        .map(|comment| ThreadComment {
            mine: comment
                .author
                .as_deref()
                .is_some_and(|account| me.iter().any(|name| name == account)),
            mentions_me: mentions(&comment.body, me),
            author: comment.author_name.or(comment.author),
            at: comment.created,
            body: comment.body,
            markup: paths.markup,
        })
        .collect()
}

/// Whether `body` names one of `me`.
///
/// The inbox's rule (`knobas_core::inbox`'s `mention!`), so a comment the
/// inbox calls a mention is one here: the account preceded by `@` or `[~` (Jira
/// Data Center writes `[~name]`), and **not** followed by another name
/// character, `.` or `-`, so `mara` does not match `@mara.lindqvist`. A name
/// character is the inbox's ASCII class `[A-Za-z0-9_]`, so the two rules
/// agree on every body. Case-sensitive, as the account is spelled.
pub fn mentions(body: &str, me: &[String]) -> bool {
    me.iter().filter(|name| !name.is_empty()).any(|name| {
        ["@", "[~"].iter().any(|lead| {
            let needle = format!("{lead}{name}");
            body.match_indices(&needle).any(|(at, _)| {
                body[at + needle.len()..].chars().next().is_none_or(|next| {
                    !(next.is_ascii_alphanumeric() || matches!(next, '_' | '.' | '-'))
                })
            })
        })
    })
}

/// The identity behind `@me`: the one place "who am I" lives
/// (`knobas_search::Vocabulary`), as the inbox reads it.
async fn identity(pool: &PgPool) -> Result<Vec<String>, IpcError> {
    Ok(
        knobas_search::Vocabulary::load(pool, knobas_search::KindCatalog::default())
            .await
            .map_err(IpcError::internal)?
            .identity,
    )
}

/// The thread of `entity_id`: its comments in the source's order, oldest
/// first, as each adapter's declared list holds them (Jira's comment list is
/// ordered by `created`, and the Jira adapter reads it so). Each comment carries the markup its
/// source declares for the ticket's kind (#2308), read off `registry`.
///
/// # Errors
///
/// `invalid` for something that is not an entity id, `not_found` for one the
/// mirror does not hold, `internal` for a query failure.
pub async fn thread(
    pool: &PgPool,
    registry: &dyn knobas_sync::scheduler::AdapterRegistry,
    entity_id: &str,
) -> Result<Thread, IpcError> {
    let entity = EntityRef::parse(entity_id).map_err(IpcError::invalid)?;
    let id = entity.to_string();
    let row = sqlx::query(ITEM)
        .bind(&id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| IpcError::not_found(format!("{id} is not in the mirror")))?;
    let payload: serde_json::Value = row.get("payload");
    let source_id: String = row.get("source_id");
    let kind: String = row.get("kind");
    let declarations = crate::sources::paths::declared_paths(pool, registry).await?;
    let me = identity(pool).await?;
    let comments = comments_of(&payload, declarations.get(&source_id, &kind), &me);
    Ok(Thread { comments, me })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Vec<String> {
        vec!["mara".to_owned()]
    }

    #[test]
    fn a_mention_is_the_account_after_an_at_or_a_jira_tilde() {
        assert!(mentions("@mara can you pick this up?", &me()));
        assert!(mentions("[~mara] can you pick this up?", &me()));
        assert!(mentions("Thanks @mara", &me()));
        assert!(!mentions("@mara.lindqvist is someone else", &me()));
        assert!(!mentions("@marathon", &me()));
        assert!(!mentions("mara wrote this", &me()));
        assert!(
            !mentions("@Mara", &me()),
            "case-sensitive, as the account is spelled"
        );
        assert!(!mentions("@mara", &[String::new()]));
        assert!(
            mentions("@maraé", &me()),
            "the inbox's ASCII name class, so both call it a mention"
        );
    }

    fn jira() -> knobas_source::KindPaths {
        use knobas_core::payload::{CommentPath, PayloadPath};
        knobas_source::KindPaths {
            kind: "ticket".into(),
            markup: knobas_source::Markup::JiraWiki,
            comments: vec![CommentPath {
                at: PayloadPath::of(["fields", "comment", "comments"]),
                author: vec![PayloadPath::of(["author", "name"])],
                author_name: vec![PayloadPath::of(["author", "displayName"])],
                created: vec![PayloadPath::of(["created"])],
                body: vec![PayloadPath::of(["body"])],
                mentions: Vec::new(),
            }],
            ..knobas_source::KindPaths::default()
        }
    }

    /// A comment is drawn by its author's name, else the account, and is the
    /// reader's by the account; it carries its kind's markup.
    #[test]
    fn a_declared_comment_is_named_marked_and_drawn_in_its_kinds_markup() {
        let payload = serde_json::json!({ "fields": { "comment": { "comments": [
            { "author": { "name": "priya", "displayName": "Priya Nair" },
              "created": "2026-08-12T09:40:00.000+0200",
              "body": "Yes. [~mara] can you pick this up?" },
            { "author": { "name": "mara" }, "body": "Sure." }
        ] } } });
        let read = comments_of(&payload, Some(&jira()), &me());
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].author.as_deref(), Some("Priya Nair"));
        assert_eq!(read[0].at, Some("2026-08-12T07:40:00Z".parse().unwrap()));
        assert_eq!(read[0].markup, knobas_source::Markup::JiraWiki);
        assert!(!read[0].mine);
        assert_eq!(read[1].author.as_deref(), Some("mara"));
        assert!(read[1].mine);
    }

    /// No declaration, no thread: the fixed keys are read by nobody.
    #[test]
    fn a_kind_that_declares_no_thread_has_none() {
        let payload = serde_json::json!({
            "fields": { "comment": { "comments": [{ "body": "x" }] } },
            "comments": [{ "who": "mara", "text": "x" }]
        });
        assert!(comments_of(&payload, None, &me()).is_empty());
        let undeclared = knobas_source::KindPaths {
            kind: "ticket".into(),
            ..knobas_source::KindPaths::default()
        };
        assert!(comments_of(&payload, Some(&undeclared), &me()).is_empty());
    }
}
