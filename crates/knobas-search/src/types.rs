//! The frozen search IPC types (interfaces §2.4, ruling P2).
//!
//! One command carrying a query object, not a family of prefix commands: the
//! prefix/alias/`key:value` grammar of §4 is one grammar, and the same parser
//! has to serve M4's saved searches. The response echoes its interpretation so
//! the UI can render the chips it inferred.

use chrono::{DateTime, Utc};

/// What the launcher asks for: the raw box text, plus whatever the UI already
/// knows (chips the user clicked).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SearchQuery {
    /// Exactly what is in the box, prefixes and all. **The backend parses it**
    /// -- see the module docs.
    pub raw: String,
    pub limit: u32,
    pub filters: SearchFilters,
    /// *Titles* rather than *Everything* (spec #2419, #2430): match only what
    /// a row shows, its title or its key (a ticket's key), never its body.
    /// Every corpus indexes exactly those at weight A, so the engine matches
    /// the A lexemes alone. Off answers as before, bodies included.
    ///
    /// The reader's choice, sent with every query from the launcher and never
    /// stored with a saved list: a saved list answers as Everything.
    ///
    /// `#[serde(default)]` because it was **added** to a frozen struct
    /// (§10.8), as [`SearchFilters::authors`] was: a caller written before it
    /// sends none and is answered as Everything.
    #[serde(default)]
    pub titles: bool,
}

/// The filters a query is narrowed by, whether typed inline or clicked.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SearchFilters {
    pub sources: Vec<String>,
    pub kinds: Vec<String>,
    pub updated_within_days: Option<u32>,
    pub mine: bool,
    /// The people the query **named** -- `@jonas`, `author:jonas`, `owner:`,
    /// `by:`, or an author chip (ruling **E-Q1**).
    ///
    /// A username as the source spells it, matched exactly, because that is
    /// what `sync.item.author` holds and what `mine` already matches against.
    ///
    /// **What a source can answer depends on the source** (issue #106): a
    /// TeamCity item carries an author only when a person pressed Run, which
    /// on a real server is effectively never -- 100 of 100 of the newest
    /// finished builds on JetBrains' public instance named no user. So an
    /// author query narrowed to a corpus of builds legitimately comes back
    /// empty, and that is the data being sparse rather than this filter being
    /// broken. Ruled and left as it is on 2026-08-29; making the emptiness
    /// visible in the response is a change to this frozen schema and is
    /// Björn's call, not one taken here.
    ///
    /// [`Self::mine`] is a *separate* dimension and its resolved identity
    /// never appears here: the echo is what the launcher redraws its chips
    /// from, and putting usernames the user never typed into that row would
    /// have the chips claim a filter nobody wrote.
    ///
    /// The one field here carrying `#[serde(default)]`, because it is the one
    /// field that was **added** to a frozen struct (§10.8): a caller written
    /// against the four-field shape sends no `authors`, and refusing its query
    /// outright is a worse answer than reading the absence as "named nobody".
    /// The generated TypeScript declares it required, so the launcher always
    /// sends it -- the default is the wire being permissive, not the frontend
    /// being allowed to forget.
    #[serde(default)]
    pub authors: Vec<String>,
}

impl SearchFilters {
    /// Whether anything is actually being filtered on.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
            && self.kinds.is_empty()
            && self.updated_within_days.is_none()
            && !self.mine
            && self.authors.is_empty()
    }
}

/// What the backend made of the raw text -- echoed back so the UI renders the
/// chips it inferred rather than guessing at the same grammar twice.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct ParsedQuery {
    /// The search terms with the grammar stripped out.
    pub text: String,
    pub prefix: Option<Prefix>,
    pub filters: SearchFilters,
    /// `key:value` pairs the parser did not recognise, so the UI can say so
    /// instead of silently ignoring them.
    pub unknown_tokens: Vec<String>,
    /// Typed `under:`, `kind:` and `type:` tokens that explain an empty answer: the
    /// launcher leaves out the kind named, or everything beneath the name
    /// (#2488, [`crate::frames`]). Not unknown, because the grammar and the
    /// mirror both know them. Empty unless the launcher's answer is.
    #[serde(default)]
    pub left_out_tokens: Vec<String>,
    /// The text with a ticket key typed with a space or no separator read as
    /// the key (`pay 123` as `PAY-123`, [`crate::typed_key`]), whose answer
    /// leads: the launcher then lists the tickets first, as it does for a
    /// key typed with its `-`. Added to a frozen type (§10.8): optional on
    /// the wire and left out when nothing was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub keyed: Option<String>,
}

/// The launcher's prefixes (§4): `>` `@` `t ` `note:` `asset:` `?`, and
/// `source:` for [`Prefix::Source`].
///
/// `#` is no prefix since spec #2419 (#2420): `#t`, `#rl` and the other filter
/// letters are kind filters, which claim none, as `kind:` claims none; the
/// `ticket` variant went with the bare-key lookup it named. `/` for a source
/// went too, and `source:` is what claims `source` now. `list:` went with
/// #2423: a saved list is found behind `#l` and applied by its own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
#[serde(rename_all = "snake_case")]
pub enum Prefix {
    Action,
    Person,
    Source,
    Time,
    Note,
    Asset,
    Help,
}

/// One answered query.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SearchResponse {
    pub interpreted: ParsedQuery,
    pub groups: Vec<ResultGroup>,
    /// Matches across every kind, before `limit` was applied. For one, two
    /// or three typed characters that names answer, and for a query more
    /// than 2,000 rows hold, the rows the answer holds: such an answer reads
    /// each kind's first rows and counts no match (the one-letter pass,
    /// 2026-11-15, the two-letters pass and the long-words pass,
    /// 2026-11-16).
    pub total: u32,
    pub took_ms: u32,
    /// Which sources could answer the filters this query narrowed by, for the
    /// dimensions where "could not" is a thing that happens (issue #141).
    ///
    /// **Empty means there was nobody to report on**: no reportable dimension
    /// was filtered on -- the ordinary case, and why an ordinary keystroke pays
    /// nothing for this -- or no source put rows in this query's corpus, which
    /// is a scope that matched nothing rather than a filter that could not be
    /// answered. A dimension that *was* filtered on is here with **every**
    /// contributing source listed, whatever each answered, so a reader can tell
    /// "measured, and they all answered" from "not measured". A list pruned to
    /// the failures could not.
    ///
    /// `#[serde(default)]` for the same reason [`SearchFilters::authors`]
    /// carries it: this field was **added** to a frozen struct (§10.8), and a
    /// peer that sends no `coverage` means "nothing to report" rather than a
    /// response worth refusing. The generated TypeScript declares it required,
    /// and the backend always sends it.
    #[serde(default)]
    pub coverage: Vec<FilterCoverage>,
    /// How the rows were chosen, for a reader who can't tell from the page
    /// (#3119): every match weighed, or the newest of more than that.
    ///
    /// `#[serde(default)]` for `coverage`'s reason: added to a frozen struct
    /// (§10.8), and a peer that sends none weighed every match.
    #[serde(default)]
    pub order: AnswerOrder,
}

/// How the rows of an answer were chosen among those that match.
///
/// - `whole`: every match was read and ordered. A browse, and an answer that
///   holds nothing, too.
/// - `names`: one to three typed letters, answered by the names a word of which
///   begins with them: the names that begin with them first, then the newest.
/// - `newest`: more rows match than are ranked whole (2,000), so what the words
///   name comes first, then each kind's newest. Better matches can be missing.
///
/// Read off the way the search took, so a filter that comes to be answered
/// another way says so with no change here. It is the answer to the words as
/// typed, or as corrected where nobody wrote them. Rows of a word's longer forms
/// and of a typed key that join those don't say, and do where the words found
/// none. The picker's and the files' never do.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "search.ts")]
pub enum AnswerOrder {
    #[default]
    Whole,
    Names,
    Newest,
}

/// What each source in a query's scope could do with **one** filter dimension.
///
/// One entry per *reported* dimension, and a dimension is reported only when
/// the query actually filtered on it. Issue #141 scopes the behaviour to
/// [`FilterDimension::Author`]; the list shape is what makes a second dimension
/// an addition rather than a reshape.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FilterCoverage {
    pub dimension: FilterDimension,
    /// Every source that put rows in this query's corpus, **ordered by id** --
    /// the vocabulary's own order, which is the order the sources list shows.
    ///
    /// A configured source the query's `source:` or kind scope left with
    /// nothing is **not** here, and that is not an omission: it contributed no
    /// corpus, so this dimension is not why it is absent from the results.
    /// Neither is a **disabled** source — the report's scope is the
    /// vocabulary's, which reads enabled sources only. Since migration
    /// `0012`, `sync.live_item` reads enabled sources only too, so a disabled
    /// source's rows match nothing, and this report does not verdict it.
    pub sources: Vec<SourceAnswer>,
}

/// A filter dimension whose coverage is reported.
///
/// Deliberately an enum rather than a bare string: the wire vocabulary is
/// closed, so a UI that branches on it cannot be handed a word nobody defined.
/// Two variants since #595; a further dimension appends one (#141's entry in
/// §10.8).
///
/// - `author` (since #141): `@jonas`, `author:jonas`, an author chip, or
///   `@me` -- everything that ends up in the one `author = any(...)`
///   predicate.
/// - `under` (ADR-0018, #595): `under:<name>`. Answered by a source some live
///   item of which names a parent (measured on the corpus since #642); a
///   source whose corpus names none -- an Uptime Kuma, whose metrics have no
///   grouping, or a classic Jira with no Epic Link field configured -- has
///   nothing the filter can match, and an empty `under:` there is not an
///   empty repo. The second dimension #141's list shape was built for: an
///   entry and a variant, nothing existing moved.
///
/// The variants are documented here and not on each variant because the
/// generated TypeScript (`app/src/lib/ipc/generated/search.ts`) carries a
/// type's and a field's doc but not a variant's (#1325).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
#[serde(rename_all = "snake_case")]
pub enum FilterDimension {
    Author,
    Under,
}

/// One source, and what it could do with the dimension it is listed under.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SourceAnswer {
    /// The configured instance id, which is also `SearchHit.source_id`.
    pub source_id: String,
    /// The name the sources list shows. Carried rather than looked up: the
    /// launcher has `CredentialHealth` per source and that DTO has no name in
    /// it, so a UI that had to say *Buildserver* would otherwise print an id.
    pub display_name: String,
    pub answer: FilterAnswer,
}

/// Whether a source's corpus can answer a filter at all.
///
/// **These two are the whole of issue #141**: collapsing them is the defect
/// this type exists to remove. An `author:` query that comes back empty is
/// *honest* for an [`Answered`](FilterAnswer::Answered) source and
/// *unanswerable* for a [`NoValues`](FilterAnswer::NoValues) one, and nothing
/// on the wire said which until now.
///
/// There is deliberately **no third variant** for a source that contributed no
/// rows to the query at all. Such a source is left out of
/// [`FilterCoverage::sources`] instead: whatever it is missing from the
/// results, the filter is not the reason, and a verdict on it would explain the
/// wrong absence.
///
/// - `answered`: the source's corpus carries values this dimension matches
///   on, so an empty result for it means nobody matched -- for `author:`,
///   *nobody by that name*.
/// - `no_values`: the source put rows in this query's corpus and **not one of
///   them** carries such a value -- *this source cannot be asked*. Measured on
///   the corpus, not declared about the source: this is why issue #141 was
///   ruled onto the response rather than onto the descriptor.
///
/// Documented here and not on each variant for [`FilterDimension`]'s reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
#[serde(rename_all = "snake_case")]
pub enum FilterAnswer {
    Answered,
    NoValues,
}

/// Results of one entity kind, with the display metadata the launcher renders
/// from (§3a: never a hardcoded kind list).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct ResultGroup {
    pub kind: String,
    pub label: String,
    pub plural: String,
    pub monogram: String,
    /// Matches of this kind, before `limit` was applied. For one, two or
    /// three typed characters that names answer, and for a query more than
    /// 2,000 rows hold, at most the rows a kind may contribute: see
    /// [`SearchResponse::total`].
    pub total: u32,
    pub hits: Vec<SearchHit>,
}

/// The identity of one result -- everything a row needs before its excerpt.
///
/// Its fields cross inlined into every [`SearchHit`] (`#[serde(flatten)]`),
/// and the launcher board's `recent` rows cross as the room's
/// `knobas_core::entity_list::EntityRow`, which has the same wire shape.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct EntityRow {
    pub entity_id: String,
    pub kind: String,
    pub source_id: String,
    pub title: String,
    /// When the source says the item changed, an RFC 3339 timestamp; `None`
    /// if the source never dated the item.
    pub updated_at: Option<DateTime<Utc>>,
    /// When knobas last saw it, an RFC 3339 timestamp -- the per-row
    /// provenance §4 requires ("synced 4 min ago").
    pub synced_at: DateTime<Utc>,
    /// Where this row sits **inside its source**, as one line -- a Confluence
    /// page's ancestor path, `Engineering \u{203a} Payments` (#284, ratified
    /// as a contract §10.8 exception under that ticket's criterion 5).
    ///
    /// Since #596 it is the **parent chain** the row's kind declares
    /// (ADR-0018) -- `owner/repo` for a Gitea branch, pull request or commit
    /// -- drawn by one SQL expression, `knobas_core::path_line_read!`, so the
    /// launcher row and the detail panel cannot disagree about what a path
    /// is. A page's chain is
    /// its `ancestors`, which Confluence declares (#599, and #646 retired the
    /// undeclared ancestor read). `None` for every row whose kind declares no
    /// parent or whose declared parent misses: the ADR-0007 **miss**, so a
    /// launcher row shows no path rather than a wrong one, and nothing
    /// downstream has to ask what kind it is holding.
    ///
    /// `#[serde(default)]`, so a stored or piped row written before this
    /// existed still decodes -- as a row that sits nowhere, which is the same
    /// thing a miss says.
    #[serde(default)]
    pub path: Option<String>,
    /// The item's state chip (#666) -- a pull request's `open` / `merged` /
    /// `closed`, a build's `running` or outcome -- read by
    /// `knobas_core::declared_state!` beside the path line. `None` for a kind
    /// that declares no state, a value the declaration does not name, and
    /// every row of a corpus knobas owns: the ADR-0007 **miss**.
    /// `#[serde(default)]` for `path`'s reason.
    #[serde(default)]
    pub state: Option<knobas_core::payload::StateChip>,
    /// The row's key cell (#2452, spec #2419 story 19): what a person reads
    /// beside the title to know where the thing sits -- a pull request's
    /// repository, a page's space, a pipeline's project, a monitor's type.
    /// Resolved from the kind's declarations when the row is written
    /// (`sync.item.key_cell`, migration `0068`), and indexed at the title's
    /// weight so *Titles* finds it (#2451). Absent for a ticket (its key is
    /// its id), for a row whose declarations name none, and for every row of
    /// a corpus knobas owns: the ADR-0007 **miss**, and the launcher falls
    /// back to the path line, then the kind's word.
    ///
    /// Optional on the wire and left out when absent, so a reader written
    /// before it, and a fixture that never sets it, read the same row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cell: Option<String>,
}

/// One result: a row, its rank, and where the words appear in its text.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SearchHit {
    #[serde(flatten)]
    pub row: EntityRow,
    pub rank: f32,
    /// Empty from every command since 2026-11-12 (the query audit, PR
    /// #2479). It held a `ts_headline` of the row, which no screen drew and
    /// which cost a quarter of a common word's keystroke, so no command asks
    /// its statement for one any more
    /// ([`EffectiveFilters::headline`](crate::query::EffectiveFilters::headline)).
    /// The field keeps its place on the wire, so a reader written before that
    /// decodes a hit as it did. What a reader sees of the match is
    /// [`Self::excerpts`].
    pub snippet: Vec<Segment>,
    /// Where the words appear in the row's text, each with its place
    /// (#2431): what the launcher's preview draws under *Everything*, so the
    /// preview is this list and no second read. Empty under *Titles*, for a
    /// browse, and for a row with nothing to quote: a hit by its title, its
    /// key, a property or a stem the excerpts' rule misses. Read from the
    /// index: a page's section, comment and link marks
    /// (`knobas_source::docs::indexed`), which quote a heading, an author or a
    /// linked page that holds the words, a pipeline's stored latest run log
    /// (migration `0067`), a ticket's, pull request's or note's text.
    #[serde(default)]
    pub excerpts: Vec<Excerpt>,
    /// The letters of [`EntityRow::title`] what was typed matched (the
    /// fuzzy-search decisions, 2026-11-19, D9): pairs of start and end in
    /// UTF-16 code units, ascending and never overlapping, which the launcher
    /// paints over the title's text. Empty for a row only the words found,
    /// and from a searcher with no picker.
    ///
    /// Added to a frozen type (§10.8): optional on the wire and left out when
    /// empty, so a reader written before it decodes a hit as it did.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<u32>>", optional)]
    pub marks: Vec<u32>,
    /// Under *Everything*, a repository's files that hold the words (the
    /// everything-search decisions, 2026-11-20, D10): how many by their text
    /// and how many by their names. The file it is shown by is its first
    /// excerpt ([`Excerpt::file`]).
    ///
    /// Added to a frozen type (§10.8): optional on the wire and left out when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub files: Option<FilesFound>,
}

/// How many of a repository's files hold the words (D10).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FilesFound {
    /// Files whose text holds them.
    pub by_text: u32,
    /// Files whose path holds them.
    pub by_name: u32,
    /// The branch they are read on, the repository's default: what the pane
    /// names (D11). Empty where it is not known.
    pub branch: String,
}

/// What the pane draws of the repository it shows (D11, `search_files`):
/// the first files the words find, each an excerpt as the answer's first is,
/// and how many there are.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FilesInRepo {
    /// Up to eight: those the path found first, then the shortest path.
    pub files: Vec<Excerpt>,
    pub by_text: u32,
    pub by_name: u32,
    /// More files than `files` hold the words.
    pub more: bool,
    /// The branch, as [`FilesFound::branch`].
    pub branch: String,
}

/// The file an excerpt quotes (D10, D11): its path in the repository, and
/// where its text holds the words, the line and the lines around it. A file
/// found by its name alone has no line.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FileAt {
    pub path: String,
    /// The line's number, from 1.
    pub line: Option<u32>,
    /// The line before it, or empty.
    pub before: String,
    /// The line after it, or empty.
    pub after: String,
}

/// **What *Everything* matches** beyond names and keys, a box each in
/// Settings › Search (the everything-search decisions, 2026-11-20, D13).
/// *Titles* matches names and keys whatever this says. A box filters what
/// the next key matches and changes nothing kept: everything stays synced
/// and indexed. A field left out on the wire is `true`, so every box starts
/// on and a later box reads as on from an older setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(default)]
#[ts(export_to = "search.ts")]
#[allow(clippy::struct_excessive_bools)]
pub struct EverythingMatches {
    /// A ticket's description and comments.
    pub ticket_text: bool,
    /// A pull request's description and comments.
    pub pr_text: bool,
    /// A Docs page's text and comments.
    pub page_text: bool,
    /// The end of each pipeline's last finished run's log.
    pub build_logs: bool,
    /// The names of a repository's files.
    pub file_names: bool,
    /// The text of a repository's files.
    pub file_text: bool,
}

impl Default for EverythingMatches {
    fn default() -> Self {
        Self {
            ticket_text: true,
            pr_text: true,
            page_text: true,
            build_logs: true,
            file_names: true,
            file_text: true,
        }
    }
}

impl EverythingMatches {
    /// The kinds a cleared box leaves to their names and keys
    /// ([`crate::query::EffectiveFilters::names_only_kinds`]).
    #[must_use]
    pub fn names_only_kinds(&self) -> Vec<String> {
        [
            (self.ticket_text, "ticket"),
            (self.pr_text, "pr"),
            (self.page_text, "page"),
        ]
        .into_iter()
        .filter(|(on, _)| !on)
        .map(|(_, kind)| kind.to_owned())
        .collect()
    }
}

/// One place the words appear in a hit's text (#2431).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct Excerpt {
    /// Where in the row it sits, as the reader finds it there: a page's
    /// section heading, `Heading` for that heading's own words,
    /// `Comment by <name>`, a run log's `Log line <n>`, `Description` for a
    /// ticket's or a pull request's own text (the everything-search
    /// decisions, 2026-11-20, D10). `None` for text the index keeps no place
    /// for (a page's lead, a note's text), for a comment's author line, whose
    /// text says `Comment by <name>` itself (#2481), and for a page link's
    /// line, whose text says `Links to <title> in <space>` itself (#2491).
    pub place: Option<String>,
    /// The text around the words, the words flagged (raw source text, as
    /// [`Segment`] says).
    pub segments: Vec<Segment>,
    /// The file it quotes, for a repository found by its files (the
    /// everything-search decisions, 2026-11-20, D10): `place` is then
    /// `<path>:<line>`, or the path where its name found it, and `segments`
    /// the line or the path, the matched letters flagged.
    ///
    /// Added to a frozen type (§10.8): optional on the wire and left out when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file: Option<FileAt>,
}

/// A run of excerpt text, and whether it is part of the match.
///
/// **XSS-unsafe: `text` is raw source text** -- whatever a person typed into
/// a ticket, `<script>` included. Render it as text (`{segment.text}`), never
/// with `{@html}`; the highlighting is the `hit` flag, and no markup crosses
/// the bridge (roadmap §4 gotcha 7).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct Segment {
    pub text: String,
    pub hit: bool,
}

/// The values the query box suggests after `kind:`, `source:` and `under:`
/// (#601, spec #591 stories 27-30).
///
/// **Only values that exist right now**, so a picked suggestion never leads
/// to an empty result or an unknown token: the kinds the corpus has live rows
/// of, the enabled sources that have a live row, and the parents the
/// mirror and the estate declare. The kinds and sources are read once per
/// launcher opening and narrowed by the box; the parents are asked again per
/// keystroke of an `under:` value, by prefix (#761) and alone (#768).
/// Free-text keys (`author:`, `updated:`) get no suggestions and have no list
/// here.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FilterSuggestions {
    /// Every kind with at least one row in the launcher's corpora, by id.
    pub kinds: Vec<KindSuggestion>,
    /// Every enabled source with at least one live row, ordered by id -- the
    /// sources `source:` resolves that lead somewhere (#614).
    pub sources: Vec<SourceSuggestion>,
    /// The newest [`crate::PARENT_SUGGESTIONS`] names a parent answers to that
    /// start with the prefix asked for, ignoring case, each with the parent's
    /// kind, newest first (#761). A parent with two names (a Gitea repo's
    /// `owner/name` and `name`) is listed once per name that has the prefix.
    pub parents: Vec<ParentSuggestion>,
    /// The values the ticket keys can take (#811): for each of `project:`,
    /// `status:`, `issuetype:`, `priority:`, `assignee:` and `label:` the
    /// most used [`crate::FIELD_SUGGESTIONS`] values the live mirror holds,
    /// in the source's spelling; `assignee:`'s `@me` first; `sprint:`'s
    /// `current` while a ticket is in an active sprint; `assigned:`'s
    /// `today` and `week`. Read with the kinds and the sources, once per
    /// opening, and empty from a parents-only read.
    #[serde(default)]
    pub fields: Vec<FieldSuggestion>,
}

/// One value a ticket key can take (#811).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FieldSuggestion {
    /// The key as the grammar spells it, without the colon: `status`.
    pub key: String,
    /// What the box completes the key with: `In Review`, `PAY`, `@me`.
    pub value: String,
    /// What is drawn beside it: a project's name, `you` for `@me`, or empty.
    pub detail: String,
}

/// One kind `kind:` can name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct KindSuggestion {
    /// The kind id, which is what the box completes `kind:` with.
    pub kind: String,
    /// The catalog's label for it, which is what a result group says.
    pub label: String,
}

/// One source `source:` can name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct SourceSuggestion {
    /// The instance id, which is what the box completes `source:` with: an
    /// exact id resolves to that instance and nothing else.
    pub id: String,
    /// The name the sources list shows.
    pub display_name: String,
}

/// One name `under:` can scope by (ADR-0018).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct ParentSuggestion {
    /// The name the parent answers to, as its source spells it.
    pub name: String,
    /// The parent's kind, so `payout-service · repo` and a same-named page can
    /// be told apart. For a parent outside the mirror it is the kind its
    /// children declare, which is why `ParentPath` carries one (#594).
    pub kind: String,
}

/// The Docs search's answer (#860): what [`crate::Searcher::page_search`]
/// found, before the app adds each page's snippet, space and editor.
#[derive(Debug, Clone)]
pub struct PageSearch {
    /// Every live page the query admits, before the limit.
    pub total: u32,
    /// The best of them, at most the limit, best first.
    pub hits: Vec<SearchHit>,
    /// The words and phrases a reader marks ([`crate::query::needles`]).
    pub needles: Vec<String>,
    /// What the grammar could not read, as the launcher reports it.
    pub unknown_tokens: Vec<String>,
    pub took_ms: u32,
}
