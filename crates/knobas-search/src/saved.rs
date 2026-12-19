//! The lists a reader saved: *Save as list* and what it costs to keep one
//! (#506, spec #491 stories 56-58 and 60).
//!
//! A **saved smart list is a launcher query somebody wrote down**. Migration
//! `0025`'s `knobas.smart_list` holds the raw box text and the name they gave
//! it. What it answers with is asked when it is applied, and not before: no
//! read here touches the mirror (#3110).
//!
//! # Why the *text* is stored and not a parse of it
//!
//! Because the box is one line and the backend is what parses it (ruling P2).
//! A stored parse would be a snapshot of one version of §4's grammar, and
//! story 60 -- *"a saved list whose query the grammar no longer accepts shows
//! **needs attention** rather than an error"* -- would be unreachable, because
//! a parse has by construction already been accepted. Keeping the text means
//! the parser of the day is the judge, every time the list is read.
//!
//! # The two answers a saved row can give
//!
//! [`check`] runs the stored text through the same `query::parse` +
//! `query::merge` a keystroke goes through, and says whether the launcher can
//! run it or gives a [`Refusal`]. There is no third answer and no error arm: a
//! row this module cannot make sense of is a list that *needs attention*, and
//! the others are unmoved.
//!
//! **A refusal is not reachable through [`create`].** Creating a list runs
//! [`check`] first and refuses a query it could not run, so a stored row was
//! always runnable *when it was stored*. That is what makes *needs attention*
//! mean the world changed under a saved list rather than that knobas wrote
//! down something it never understood -- and it is why the test for it inserts
//! its row with SQL: there is no command that can make one.
//!
//! **And nothing ever rewrites a stored query.** There is no editor for one
//! and there is no migration that could be written for one: a data migration
//! that "upgraded" stored text to a newer grammar would be a parse in
//! disguise, committing the migration's reading of what the reader wrote, and
//! it would make *needs attention* a state no row can reach. `CONTEXT.md`'s
//! **Smart list** carries that rule. A refused row is deleted and the search
//! saved again, which is what [`Refusal::description`] offers.
//!
//! # What is *not* a refusal
//!
//! A database fault. [`summaries`] propagates [`SearchError::Db`], so a read
//! that fails surfaces as `internal` and the launcher says so. A *needs
//! attention* row means the grammar refused that query and nothing else; it is
//! never how a broken database looks.
//!
//! # What this module deliberately does not do
//!
//! * **No `list:` inside a saved query.** A saved list of a saved list is an
//!   alias nobody asked for, and one that could be made to point at itself.
//!   [`create`] refuses it and [`check`] reads an old one as a refusal.
//! * **No share export.** The archive's `smart_lists` part and the toggle the
//!   dialog shows once a saved list exists are #507's, and `CONTEXT.md`'s
//!   **Share** entry says so.

use sqlx::PgPool;

use crate::query;
use crate::types::{Prefix, SearchFilters};
use crate::vocab::Vocabulary;
use crate::{MAX_FILTER_VALUES, SearchError};

/// One saved list as `smart_lists` and `create_smart_list` answer it
/// (interfaces §2.4): Settings reads whether any exist, and *Save as list*
/// reads back the row it made.
///
/// One kind of list since #2423: the built-in ones are gone, so nothing tells
/// a saved list from another, and nothing badges one (`changed` and `saved`
/// went with them). In the launcher a list is a `list` hit, found behind `#l`.
/// Nor does it count what a list holds: nothing draws the number, and reading
/// it was a search a list (#3110).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SmartListSummary {
    /// The slug [`create`] made; what rename and delete take, and the `list`
    /// hit's entity id.
    pub id: String,
    pub label: String,
    /// The query the list stands for, or the reason it needs attention.
    pub description: String,
    /// The saved query cannot be run by today's grammar (#506, story 60).
    /// [`Self::description`] then carries [`NEEDS_ATTENTION`] and the rule that
    /// refused it.
    pub needs_attention: bool,
}

/// How a saved query that no longer runs is named.
///
/// Public so that this module and the seam tests compare against **one**
/// wording. The launcher draws none of it as its own literal: a `list` hit
/// that needs attention carries [`Refusal::description`] as its state, and
/// that text is what the launcher says when Enter refuses to apply it.
pub const NEEDS_ATTENTION: &str = "Needs attention";

/// Longest id [`create`] will generate.
///
/// A saved list's default label is the query itself, so an id derived from it
/// can be as long as the box: 512 characters is not a name, and an id is held
/// by favourites and keys (spec #2419).
const MAX_ID_CHARS: usize = 48;

/// How many saved lists one installation may keep.
///
/// Eight, a bound and not a measurement. It was read off a curve while every
/// list was counted on the launcher's board: 64 at first, sixteen when that was
/// timed (#533), eight when held runs read sixteen inside their own spread of
/// the 100 ms budget (#653). Nothing counts a list since #3110. The number
/// stays, as `CONTEXT.md`'s **Smart list** states it, and `#l` reads the table
/// with no index.
///
/// A database restored with more keeps them all; [`create`] refuses the next
/// one until there are fewer than eight again.
pub const MAX_SAVED_LISTS: i64 = 8;

/// One row of `knobas.smart_list`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SavedList {
    pub id: String,
    pub label: String,
    /// The raw box text, exactly as it was when *Save as list* was pressed.
    pub query: String,
}

/// Why a saved list cannot be run by today's grammar.
///
/// Each variant is a bound or a rule the *engine* enforces on a live query, so
/// none of them is invented here: a saved row hits exactly the refusals a
/// keystroke would hit, plus the one rule that is this module's own (a saved
/// query may not name another list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The engine itself refused the stored text, with this message.
    ///
    /// Produced by calling `crate::validate` rather than by restating its
    /// rules: that function is where the launcher's bounds on a query live,
    /// and a bound added to it has to reach a saved list on the same commit or
    /// the two drift. Its message is carried through because it already names
    /// the rule and the numbers.
    Rejected(String),
    /// A dimension the **parse** produced carries more values than the engine
    /// accepts.
    ///
    /// Not the same check `crate::validate` makes, which is over the chips a
    /// *caller* sent and which a saved query has none of: this one is over
    /// what §4's grammar made of the stored text.
    TooManyValues {
        dimension: &'static str,
        values: usize,
    },
    /// The query opens with `list:<id>`, which opened another list until
    /// #2423 retired the prefix; today it would search for its own marker.
    NamesAnotherList,
    /// A word is `/` and a source (`/ji`), which named the source until
    /// spec #2419's grammar (#2420); today it is the word. Carries the word.
    OldSourceMarker(String),
    /// The prefix names no corpus at all -- `t `, `>`, `?` (`empty_corpus`).
    ///
    /// Carries the prefix so that [`Refusal::on_create`] can name the one the
    /// reader typed; [`Refusal::description`] does not need it.
    NotASearch(Prefix),
    /// Neither text nor a filter survived the parse, which is the board's
    /// question and not a query.
    NothingToSearchFor,
}

impl Refusal {
    /// The sentence a stored list that needs attention says.
    ///
    /// Begins with [`NEEDS_ATTENTION`] so that the words a reader sees and the
    /// words a test asserts on are the same string, produced once.
    ///
    /// **It ends by offering what actually clears the state, which is not a
    /// rename.** A rename changes the label; the query is what today's grammar
    /// refuses, and nothing edits a stored query -- see the module docs and
    /// `CONTEXT.md`'s **Smart list**, which is where the rule that no
    /// migration ever rewrites one lives. So the way out is to delete the row
    /// and save the search again, which is one search away in the box the
    /// reader is already looking at.
    #[must_use]
    pub fn description(&self) -> String {
        format!(
            "{NEEDS_ATTENTION}: {}. Delete it and save the search again.",
            self.reason()
        )
    }

    /// The sentence `create` refuses with, when the box asks to save a query
    /// that cannot be a list (#1413).
    ///
    /// Not [`Refusal::description`]: that one is for a row already stored, and
    /// its way out -- delete it and save the search again -- names a list that
    /// at creation time does not exist. This one names the rule and stops. The
    /// two refusals the box can reach (an opened list, a `t ` query) get a
    /// sentence of their own; the rest are refusals the box has already shown
    /// on the keystroke, and keep the reason as a sentence.
    #[must_use]
    pub fn on_create(&self) -> String {
        match self {
            Self::NamesAnotherList => "A saved list cannot open another list.".to_owned(),
            Self::NotASearch(prefix) => match prefix {
                Prefix::Time => "`t` is not a search.",
                Prefix::Action => "`>` is not a search.",
                Prefix::Help => "`?` is not a search.",
                // `empty_corpus` admits only the three above. Listed rather
                // than a wildcard, so a prefix added to `Prefix` is a compile
                // error here and someone decides its sentence.
                Prefix::Person | Prefix::Source | Prefix::Note | Prefix::Asset => {
                    "That prefix is not a search."
                }
            }
            .to_owned(),
            _ => {
                let reason = self.reason();
                let mut letters = reason.chars();
                letters.next().map_or_else(String::new, |first| {
                    format!("{}{}.", first.to_uppercase(), letters.as_str())
                })
            }
        }
    }

    /// The rule, as the middle of [`Refusal::description`]'s sentence.
    fn reason(&self) -> String {
        match self {
            Self::Rejected(message) => format!("the launcher refuses the saved query: {message}"),
            Self::TooManyValues { dimension, values } => format!(
                "the saved query narrows by {values} {dimension} and the launcher accepts \
                 {MAX_FILTER_VALUES}"
            ),
            Self::NamesAnotherList => {
                "the saved query opens another list with `list:`, which the launcher no longer reads"
                    .to_owned()
            }
            Self::OldSourceMarker(word) => format!(
                "the saved query names a source as `{word}`, which the launcher now reads as a \
                 word; today that is `source:{}`",
                word.trim_start_matches('/')
            ),
            Self::NotASearch(_) => {
                "the saved query starts with a prefix that is not a search".to_owned()
            }
            Self::NothingToSearchFor => {
                "the saved query has no words and no filters left in it".to_owned()
            }
        }
    }
}

/// Read a saved query the way a keystroke is read, and say whether the
/// launcher can run it.
///
/// # Errors
///
/// The [`Refusal`] a query this cannot run comes back as, which is what keeps
/// one bad row from failing the read of the others.
pub fn check(raw: &str, vocab: &Vocabulary) -> Result<(), Refusal> {
    // The engine's own bounds, applied to the stored text before the parser
    // sees it -- and applied by *calling* `crate::validate` rather than by
    // restating what it checks, so a bound added there reaches a saved list on
    // the same commit. The limit it clamps is irrelevant here (nothing is
    // fetched) and its refusal is what this needs.
    crate::validate(crate::SearchQuery {
        titles: false,
        raw: raw.to_owned(),
        limit: 1,
        filters: SearchFilters::default(),
    })
    .map_err(|error| {
        // The message and not the `Display` of the whole error: that prefixes
        // "invalid query:", and the sentence this ends up in already says the
        // launcher refused it.
        Refusal::Rejected(match error {
            SearchError::Invalid(message) => message,
            other => other.to_string(),
        })
    })?;

    // The grammar before spec #2419, which today's reads as words (#2423):
    // `list:<id>` opened a list and `/ji` named a source. Read off the text,
    // since the parse has no marker left to report either by.
    if raw.trim_start().to_lowercase().starts_with("list:") {
        return Err(Refusal::NamesAnotherList);
    }
    if let Some(word) = raw.split_whitespace().find(|word| {
        word.strip_prefix('/')
            .is_some_and(|source| !vocab.resolve_source(source).is_empty())
    }) {
        return Err(Refusal::OldSourceMarker(word.to_owned()));
    }

    let parsed = query::parse(raw, vocab);
    // `crate::empty_corpus` and not a second copy of its list: that function is
    // where "this prefix names no corpus at all" is decided, and a prefix that
    // leaves it -- as `note:` did with #46 and `asset:` with #436 -- must stop
    // making saved lists need attention on the same commit.
    if let Some(prefix) = parsed
        .query
        .prefix
        .filter(|p| crate::empty_corpus(Some(*p)))
    {
        return Err(Refusal::NotASearch(prefix));
    }

    let filters = query::merge(&parsed, &SearchFilters::default());
    for (dimension, values) in [
        ("sources", filters.sources.len()),
        ("kinds", filters.kinds.len()),
        ("authors", filters.authors().len()),
    ] {
        if values > MAX_FILTER_VALUES {
            return Err(Refusal::TooManyValues { dimension, values });
        }
    }

    if parsed.query.text.is_empty() && filters.is_empty() {
        return Err(Refusal::NothingToSearchFor);
    }
    Ok(())
}

/// Every saved list, in the order they were saved.
///
/// Creation order, and `id` breaks the tie a shared timestamp would leave: a
/// reader's lists stay where they were put.
///
/// # Errors
///
/// [`SearchError::Db`] if the table cannot be read.
pub async fn all(pool: &PgPool) -> Result<Vec<SavedList>, SearchError> {
    Ok(sqlx::query_as::<_, SavedList>(
        "select id, label, query from knobas.smart_list order by created_at, id",
    )
    .fetch_all(pool)
    .await?)
}

/// One saved list, if there is one by that id.
///
/// # Errors
///
/// [`SearchError::Db`] if the table cannot be read.
pub async fn find(pool: &PgPool, id: &str) -> Result<Option<SavedList>, SearchError> {
    Ok(sqlx::query_as::<_, SavedList>(
        "select id, label, query from knobas.smart_list where id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

/// Save a launcher query as a list.
///
/// The id is **generated**, never supplied: it is the `list` hit's entity id,
/// and a caller that could choose it could take another list's. [`slug`]
/// derives it from the label and [`free_id`] walks past whatever is taken.
///
/// # Errors
///
/// [`SearchError::Invalid`] for a blank label, for a query today's grammar
/// cannot run (with [`Refusal::on_create`], so the reader is told *which*
/// rule and is not told to delete a list that does not exist), and when [`MAX_SAVED_LISTS`] are already saved;
/// [`SearchError::Db`] if the row cannot be written.
pub async fn create(
    pool: &PgPool,
    vocab: &Vocabulary,
    label: &str,
    raw: &str,
) -> Result<SavedList, SearchError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(SearchError::Invalid("a saved list needs a name".to_owned()));
    }
    // Trimmed here and not at the caller, so it is true of every caller: the
    // stored text is the list's path line, and trailing space in it is
    // invisible there.
    let raw = raw.trim();
    // Refused here rather than stored and shown as *needs attention*: the box
    // has just answered this query, so a query that cannot run is a caller
    // bug, and a row nothing could have produced is a state no reader should
    // ever meet.
    if let Err(refusal) = check(raw, vocab) {
        return Err(SearchError::Invalid(refusal.on_create()));
    }

    let taken: i64 = sqlx::query_scalar("select count(*) from knobas.smart_list")
        .fetch_one(pool)
        .await?;
    if taken >= MAX_SAVED_LISTS {
        return Err(SearchError::Invalid(format!(
            "there are already {MAX_SAVED_LISTS} saved lists; delete one first"
        )));
    }

    let id = free_id(pool, &slug(label)).await?;
    sqlx::query("insert into knobas.smart_list (id, label, query) values ($1, $2, $3)")
        .bind(&id)
        .bind(label)
        .bind(raw)
        .execute(pool)
        .await?;
    Ok(SavedList {
        id,
        label: label.to_owned(),
        query: raw.to_owned(),
    })
}

/// Give a saved list a different name.
///
/// **The id does not move.** It is the `list` hit's entity id, which a
/// favourite or a key bound to the list holds (spec #2419), so re-deriving it
/// from the new label would orphan them.
///
/// # Errors
///
/// [`SearchError::Invalid`] for a blank name, [`SearchError::UnknownList`] if
/// nobody saved a list by that id, [`SearchError::Db`] if the write fails.
pub async fn rename(pool: &PgPool, id: &str, label: &str) -> Result<SavedList, SearchError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(SearchError::Invalid("a saved list needs a name".to_owned()));
    }
    sqlx::query_as::<_, SavedList>(
        "update knobas.smart_list
            set label = $2, updated_at = now()
          where id = $1
      returning id, label, query",
    )
    .bind(id)
    .bind(label)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| SearchError::UnknownList(id.to_owned()))
}

/// Forget a saved list.
///
/// # Errors
///
/// [`SearchError::UnknownList`] if nobody saved a list by that id,
/// [`SearchError::Db`] if the delete fails.
pub async fn delete(pool: &PgPool, id: &str) -> Result<(), SearchError> {
    let deleted = sqlx::query("delete from knobas.smart_list where id = $1")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(SearchError::UnknownList(id.to_owned()));
    }
    Ok(())
}

/// Every saved list's summary: one read of the table, and the grammar over each
/// text. Nothing is asked of the mirror (#3110).
///
/// # Errors
///
/// [`SearchError::Db`] if the table cannot be read.
pub async fn summaries(
    pool: &PgPool,
    vocab: &Vocabulary,
) -> Result<Vec<SmartListSummary>, SearchError> {
    Ok(all(pool)
        .await?
        .into_iter()
        .map(|list| summary(list, vocab))
        .collect())
}

/// One saved list as the bridge carries it.
#[must_use]
pub fn summary(list: SavedList, vocab: &Vocabulary) -> SmartListSummary {
    let refused = check(&list.query, vocab).err();
    SmartListSummary {
        id: list.id,
        label: list.label,
        needs_attention: refused.is_some(),
        // The query itself is the description: a saved list's blurb is what it
        // searches for, and a reader who has forgotten what `#@me updated:7d`
        // meant is one glance from the answer.
        description: refused.map_or(list.query, |refusal| refusal.description()),
    }
}

/// The id a label becomes: lower case, one hyphen between runs of letters and
/// digits, and nothing on either end.
///
/// The character class is migration `0025`'s own check constraint, which is
/// what stops a row the launcher cannot address from reaching the table by
/// another route.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for character in label.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
        if out.trim_end_matches('-').chars().count() >= MAX_ID_CHARS {
            break;
        }
    }
    let slug = out.trim_matches('-').to_owned();
    // A label of nothing but punctuation or non-Latin script leaves no slug at
    // all, and an id is still owed: `free_id` turns this into `list-2` and so
    // on, which is addressable even though it says nothing.
    if slug.is_empty() {
        "list".to_owned()
    } else {
        slug
    }
}

/// The first id in the `<slug>`, `<slug>-2`, `<slug>-3` sequence that nobody
/// holds.
///
async fn free_id(pool: &PgPool, slug: &str) -> Result<String, SearchError> {
    let taken: Vec<String> =
        sqlx::query_scalar("select id from knobas.smart_list where id = $1 or id like $2")
            .bind(slug)
            .bind(format!("{slug}-%"))
            .fetch_all(pool)
            .await?;
    let mut candidate = slug.to_owned();
    let mut suffix = 1_u32;
    while taken.iter().any(|id| id == &candidate) {
        suffix += 1;
        candidate = format!("{slug}-{suffix}");
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ids this makes are ids migration `0025` will
    /// accept -- the constraint is `^[a-z0-9]+(-[a-z0-9]+)*$`.
    #[test]
    fn a_slug_is_addressable_whatever_the_label_was() {
        for (label, expected) in [
            ("My items", "my-items"),
            ("  Payments   retries  ", "payments-retries"),
            ("#@me updated:7d", "me-updated-7d"),
            ("SEPA/retry — backoff", "sepa-retry-backoff"),
            ("...", "list"),
            ("\u{4e2d}\u{6587}", "list"),
        ] {
            let slug = slug(label);
            assert_eq!(slug, expected, "{label:?}");
        }
        // Every one of them against migration `0025`'s own character class --
        // `^[a-z0-9]+(-[a-z0-9]+)*$`, read out here as the four things it
        // says, because the constraint is what an id has to survive and a
        // hand-written expectation of what this function does is not.
        for label in [
            "My items",
            "#@me updated:7d",
            "...",
            "a",
            "----",
            "9",
            "\u{4e2d}\u{6587}",
            &"long ".repeat(80),
        ] {
            let slug = slug(label);
            assert!(!slug.is_empty(), "{label:?} left no id at all");
            assert!(
                slug.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{label:?} -> {slug:?}"
            );
            assert!(
                !slug.starts_with('-') && !slug.ends_with('-'),
                "{label:?} -> {slug:?}"
            );
            assert!(!slug.contains("--"), "{label:?} -> {slug:?}");
            assert!(slug.chars().count() <= MAX_ID_CHARS, "{slug:?}");
        }
    }

    /// A list saved under the grammar before spec #2419 that now means
    /// something else needs attention rather than quietly searching for its
    /// own markers (#2423): `list:` opened another list, and `/ji` named a
    /// source. A word that merely starts with `/` and names no source is a
    /// word, as the box reads it.
    #[test]
    fn a_list_saved_under_the_old_grammar_needs_attention() {
        let v = Vocabulary::fixture();
        assert_eq!(
            check("list:payouts", &v).unwrap_err(),
            Refusal::NamesAnotherList
        );
        assert_eq!(
            check("  LIST:payouts sepa", &v).unwrap_err(),
            Refusal::NamesAnotherList
        );
        assert_eq!(
            check("/ji sepa", &v).unwrap_err(),
            Refusal::OldSourceMarker("/ji".to_owned())
        );
        assert_eq!(
            check("sepa /gitea", &v).unwrap_err(),
            Refusal::OldSourceMarker("/gitea".to_owned())
        );
        assert!(check("/nowhere sepa", &v).is_ok());
        assert!(check("source:ji sepa", &v).is_ok());
        assert!(check("#t sepa", &v).is_ok());
        let said = Refusal::OldSourceMarker("/ji".to_owned()).description();
        assert!(
            said.contains("`/ji`") && said.contains("`source:ji`"),
            "{said}"
        );
    }
}
