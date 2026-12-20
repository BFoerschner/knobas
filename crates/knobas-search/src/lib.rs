//! The launcher's read side.
//!
//! M0 answered `search(q, limit) -> Vec<SearchHit>` from `knobas_db::search`.
//! That shape cannot express the prefixes, chips, grouping or empty-query
//! board of §4, so ruling P2 replaces it with one command carrying a query
//! object, and ruling P9 moves the code here -- moved, not copied:
//! `knobas_db::search` is gone.
//!
//! # The pipeline
//!
//! One [`Searcher`], four stages, and nothing between them that guesses:
//!
//! 1. [`vocab::Vocabulary::load`] -- what this installation is configured with
//!    (sources, the identity behind `@me`, the kind catalog), one query;
//! 2. [`query::parse`] + [`query::merge`] -- the §4 grammar, pure, against that
//!    vocabulary, reconciled with the chips the UI already had;
//! 3. [`sql::search_sql`] -- the statement, assembled per query, every value a
//!    bind (roadmap §4 gotcha 2);
//! 4. [`group::group`] -- flat rows into the launcher's fixed-order groups.
//!
//! The seeded contract statement this replaces carried its per-kind total as a
//! `count(*) over (partition by kind)` -- a second window partition, so a
//! second full sort of every matching row, on the launcher's hot path. That is
//! the M0 carry-over, and installing the builder here is what discharges it.
//!
//! The corpora are [`corpus::ALL`]: the mirror, `knobas.note` since #46, and
//! the estate's assets (#428) and routes (#432) -- so one query answers over
//! what knobas synced *and* what it owns, an asset's ancestor path included
//! (spec §4, interfaces §2.4). A prefix that names no corpus at all -- `t `,
//! `>`, `?` -- answers with *no rows* and still echoes what it understood,
//! never invented ones.
//!
//! The gotcha-2 confinement is enforced, not merely intended: `tests/it/
//! sql_containment.rs` fails the build if any file in this crate outside
//! `sql.rs` so much as names the type, which is also why no other module here
//! spells it out.

mod business_key;
pub mod corpus;
pub(crate) mod coverage;
pub mod excerpt;
pub mod favourites;
mod files;
pub mod frames;
pub mod group;
pub mod home;
pub mod keys;
pub mod picker;
pub mod query;
pub mod saved;
pub mod snippet;
pub mod sql;
pub(crate) mod suggest;
/// The deterministic corpus the perf gate and the bench share.
#[cfg(any(test, feature = "test-util"))]
pub mod testing;
pub mod typed_key;
pub mod types;
pub(crate) mod under;
pub mod vocab;
pub mod warm;

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use sqlx::PgPool;

pub use coverage::Vouchers;
pub use favourites::FavouriteTarget;
pub use group::RawHit;
pub use home::LauncherBoard;
pub use keys::{ActionKey, Keys, ListKey};
pub use query::{
    EffectiveFilters, FieldFilter, FieldKey, KIND_LETTERS, Parsed, Pattern, merge, parse,
    pattern_of,
};
pub use saved::{Refusal, SavedList, SmartListSummary};
pub use suggest::{FIELD_SUGGESTIONS, PARENT_SUGGESTIONS};
pub use types::{
    AnswerOrder, EntityRow, EverythingMatches, Excerpt, FieldSuggestion, FileAt, FilesFound,
    FilesInRepo, FilterAnswer, FilterCoverage, FilterDimension, FilterSuggestions, KindSuggestion,
    PageSearch, ParentSuggestion, ParsedQuery, Prefix, ResultGroup, SearchFilters, SearchHit,
    SearchQuery, SearchResponse, Segment, SourceAnswer, SourceSuggestion,
};
pub use vocab::{KindCatalog, SourceVocab, Vocabulary, identity};

/// Longest raw query the launcher will parse.
///
/// A paste, not a query: §4's box is one line. The cap is on *characters*
/// rather than bytes so that a query in a non-Latin script is not cut shorter
/// than the same query in ASCII.
pub(crate) const MAX_RAW_CHARS: usize = 512;

/// Most rows one response may carry, whatever the caller asked for.
const MAX_LIMIT: u32 = 200;

/// Most values one filter dimension may carry.
///
/// `SearchFilters` is deserialized from the frontend, so "how many sources can
/// a chip name" is a question a caller answers, not the UI. Thirty-two is more
/// instances than any installation has and far fewer than an `= any(...)` that
/// costs anything.
pub(crate) const MAX_FILTER_VALUES: usize = 32;

/// How far a declaration change's recompute is: `done` of the `total` items
/// it owed have been read again (#2980). [`Searcher::declaring_with`] reports
/// one before its first batch and one after each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rereading {
    pub done: u64,
    pub total: u64,
}

/// How many owed items the app reads again in one transaction: about a second
/// a batch, so the boot screen moves about once a second and a sync waiting on
/// the declarations' key waits no longer than that. Measured on the saved
/// scale database grown to 119,310 items (#2980, 2026-12-15, a debug build):
/// Jira's declarations replaced whole owed its 69,555 tickets and views every
/// stored table, and they were read again at 1.1 ms an item, 75 s in all.
pub const REREAD_BATCH: u32 = 1_000;

/// Read the items a declaration change owes again, `batch` at a time, a
/// transaction each (migration `0112`'s `sync.resolve_owed`), counting them.
async fn reread_owed(
    pool: &PgPool,
    batch: u32,
    mut progress: impl FnMut(Rereading),
) -> Result<(), SearchError> {
    let (owed,): (i64,) = sqlx::query_as("select count(*) from sync.item_owed")
        .fetch_one(pool)
        .await?;
    let mut total = u64::try_from(owed).unwrap_or(0);
    if total == 0 {
        return Ok(());
    }
    let batch = i32::try_from(batch.max(1)).unwrap_or(i32::MAX);
    let mut done = 0_u64;
    progress(Rereading { done, total });
    loop {
        let mut tx = pool.begin().await?;
        // A batch on a slow machine may pass the pool's thirty seconds; the
        // limit is lifted for this transaction alone.
        sqlx::query("set local statement_timeout = 0")
            .execute(&mut *tx)
            .await?;
        let (read,): (i32,) = sqlx::query_as("select sync.resolve_owed($1)")
            .bind(batch)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        if read == 0 {
            return Ok(());
        }
        done += u64::try_from(read).unwrap_or(0);
        // Another change owing more meanwhile counts on past the first total.
        total = total.max(done);
        progress(Rereading { done, total });
    }
}

/// How many rows one kind may contribute to a page.
///
/// So a flood of tickets cannot push every build off the launcher (§4 groups
/// results by type, which is worth nothing if one type owns the page).
const PER_GROUP: u32 = 10;

/// Why a search could not be answered.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    /// The query is outside the bounds the engine will answer -- a paste
    /// rather than a query, or a filter list nobody can have clicked.
    #[error("invalid query: {0}")]
    Invalid(String),
    /// `list:<id>` named a smart list that does not exist.
    #[error("unknown smart list: {0}")]
    UnknownList(String),
}

/// What a stored query reads as today ([`Searcher::readings`], #812).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// The grammar read all of it, and this many rows match.
    Count(u64),
    /// The part the grammar could not read: the tokens it did not know, or
    /// the bound the text is past.
    Unreadable(String),
}

/// The launcher's engine.
///
/// Holds a pool and the kind catalog, and nothing per-query: a `Searcher` is
/// built once at startup and answers every keystroke.
#[derive(Debug, Clone)]
pub struct Searcher {
    pool: PgPool,
    kinds: KindCatalog,
    /// Each compiled-in adapter kind's declared payload paths, which every
    /// query's vocabulary hands to its configured sources -- the path line and
    /// `under:`'s coverage read them. Empty from [`Self::new`]: then no source
    /// declares anything to those two. What `under:` itself matches is the
    /// database's since #627 (`sync.item_parent`, kept from the declarations
    /// [`Self::declaring`] stores), so a bare searcher answers it from
    /// whatever was stored last.
    payload_paths: Vec<(String, Vec<knobas_core::payload::KindPaths>)>,
    /// Each adapter kind's kinds it declares not searchable (#3050), read
    /// from the same templates: [`Self::declaring`] stores them in the
    /// kinds' declarations, which the database's triggers read.
    unsearchable: Vec<(String, Vec<String>)>,
    /// Each adapter kind's declared search aliases (#2654), read from the
    /// same templates as [`Self::payload_paths`]: what every query's
    /// vocabulary resolves `in:` with after the built-in table.
    aliases: Vec<(String, Vec<String>)>,
    /// Whether notes are searched. False while *Show notes and quick capture*
    /// is off (#940, R-13a.6): the notes corpus leaves every statement, so
    /// `note:` finds nothing, and `kind:` stops offering `note`. The notes
    /// themselves stay (D10).
    notes_shown: bool,
    /// How many rows may hold a query for it to be ranked whole, and how many
    /// of a kind's newest rows a broader one is looked for in:
    /// [`sql::RANKED_WHOLE`] and [`sql::WALK`], but for a test, whose mirror
    /// holds tens of rows ([`Self::bounded_at`]).
    bounds: (u32, u32),
    /// Whether its statements are planned as on Windows, where no read a
    /// person waits on asks for a parallel worker ([`sql::matched_planning`],
    /// [`sql::letter_planning`]; the workers pass, 2026-11-16): `cfg!(windows)`,
    /// but for a test or a probe that plans the Windows statements on another
    /// platform ([`Self::planned_as_windows`]).
    windows: bool,
    /// Every name of the mirror, read by a picker (the fuzzy-search
    /// decisions, 2026-11-19): its names join each answer
    /// ([`Self::with_picker`]). `None`, and a picker that holds no name yet,
    /// answer exactly as before it.
    picker: Option<picker::Picker>,
    /// The live items that spare a source from being read whole for its
    /// coverage ([`Self::with_vouchers`]). `None` remembers nothing.
    vouchers: Option<Vouchers>,
    /// What *Everything* matches beyond names and keys (Settings › Search,
    /// the everything-search decisions, D13): every box on unless
    /// [`Self::with_everything`] says otherwise.
    everything: EverythingMatches,
    /// The files index (the everything-search decisions, D8 and D9): a
    /// repository is found by its files' names and text under *Everything*
    /// ([`Self::with_files`]). `None`, and an index that holds no file,
    /// answer exactly as before it.
    files: Option<knobas_files::FileIndex>,
    /// The instant the `updated:` and `assigned:` windows count back from
    /// ([`query::EffectiveFilters::now`]): `None`, the database's `now()`,
    /// but for a test that hands its own ([`Self::as_of`], #2924).
    now: Option<chrono::DateTime<chrono::Utc>>,
}

impl Searcher {
    /// A searcher that has heard from no adapter: a group is labelled from
    /// its kind id, as a kind no adapter declares is anyway (spec §3a).
    /// [`Self::with_payload_paths`] gives it the adapters' words.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            kinds: KindCatalog::default(),
            payload_paths: Vec::new(),
            unsearchable: Vec::new(),
            aliases: Vec::new(),
            notes_shown: true,
            bounds: (sql::RANKED_WHOLE, sql::WALK),
            windows: cfg!(windows),
            picker: None,
            vouchers: None,
            everything: EverythingMatches::default(),
            files: None,
            now: None,
        }
    }

    /// The same searcher, the names `picker` holds joining each launcher
    /// answer (the fuzzy-search decisions, 2026-11-19, D2 and D6): what
    /// was typed is read against every name in memory, and the names it
    /// finds join PostgreSQL's rows without moving one of them. A searcher
    /// built without this call is the launcher as it was before.
    #[must_use]
    pub fn with_picker(mut self, picker: picker::Picker) -> Self {
        self.picker = Some(picker);
        self
    }

    /// The same searcher, remembering in `vouchers` a live item of each source
    /// an `author:` or `under:` search had to read whole, so that the next one
    /// asks for that item instead (#3118). It changes what a search costs and
    /// no answer.
    #[must_use]
    pub fn with_vouchers(mut self, vouchers: Vouchers) -> Self {
        self.vouchers = Some(vouchers);
        self
    }

    /// What this searcher remembers in ([`Self::with_vouchers`]).
    #[must_use]
    pub fn vouchers(&self) -> Option<&Vouchers> {
        self.vouchers.as_ref()
    }

    /// The same searcher, its statements planned as on Windows where
    /// `windows` says so, whatever this build runs on. A new searcher plans
    /// as its platform does.
    #[must_use]
    pub fn planned_as_windows(mut self, windows: bool) -> Self {
        self.windows = windows;
        self
    }

    /// The same searcher, *Everything* finding a repository by its files in
    /// `files` too (the everything-search decisions, D8): the one switch, as
    /// ADR-0050 says.
    #[must_use]
    pub fn with_files(mut self, files: knobas_files::FileIndex) -> Self {
        self.files = Some(files);
        self
    }

    /// The files of `repository` that `raw`'s words find (the
    /// everything-search decisions, D11): what the pane lists under the
    /// file the answer carried, eight at most, each with its line. Nothing
    /// where the searcher has no files index, the boxes ask no file, or the
    /// index knows no such repository.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the vocabulary cannot be read.
    pub async fn files_in_repo(
        &self,
        repository: &str,
        raw: &str,
    ) -> Result<FilesInRepo, SearchError> {
        let Some(index) = self.files.clone() else {
            return Ok(FilesInRepo::default());
        };
        let reads = knobas_files::Reads {
            names: self.everything.file_names,
            text: self.everything.file_text,
        };
        let repos = index.repos();
        let Some((no, repo)) = repos.iter().find(|(_, repo)| repo.entity_id == repository) else {
            return Ok(FilesInRepo::default());
        };
        if reads.none() {
            return Ok(FilesInRepo::default());
        }
        let vocab = self.vocabulary().await?;
        let typed = query::parse(raw, &vocab).query.text;
        let terms = knobas_core::code_text::query(&typed).terms;
        let no = *no;
        let found =
            tokio::task::spawn_blocking(move || index.in_repo_counted(no, &typed, reads, 8))
                .await
                .unwrap_or_default();
        Ok(FilesInRepo {
            more: usize::try_from(found.total).unwrap_or(usize::MAX) > found.files.len(),
            files: found
                .files
                .iter()
                .map(|hit| files::excerpt(hit, &terms))
                .collect(),
            by_text: found.by_text,
            by_name: found.by_name,
            branch: repo.branch.clone(),
        })
    }

    /// The same searcher, *Everything* matching what `matches` says beyond
    /// names and keys (Settings › Search, D13). A new searcher matches
    /// everything.
    #[must_use]
    pub fn with_everything(mut self, matches: EverythingMatches) -> Self {
        self.everything = matches;
        self
    }

    /// The same searcher, searching notes or leaving them out (#940). A new
    /// searcher searches them.
    #[must_use]
    pub fn with_notes_shown(mut self, shown: bool) -> Self {
        self.notes_shown = shown;
        self
    }

    /// The same searcher, answering as at `now`: the `updated:` and
    /// `assigned:` windows of [`Self::search`], [`Self::page_search`] and
    /// [`Self::readings`] count back from it and not from the database's
    /// `now()`, so a test says how old its rows are (#2924).
    #[cfg(any(test, feature = "test-util"))]
    #[must_use]
    pub fn as_of(mut self, now: chrono::DateTime<chrono::Utc>) -> Self {
        self.now = Some(now);
        self
    }

    /// The same searcher, ranking a query whole while no more than
    /// `ranked_whole` rows hold it and looking for a broader one's text in
    /// `walk` of a kind's newest rows: the two bounds of
    /// [`Self::rows_by_words`], at a size a test's mirror reaches.
    #[cfg(any(test, feature = "test-util"))]
    #[must_use]
    pub fn bounded_at(mut self, ranked_whole: u32, walk: u32) -> Self {
        self.bounds = (ranked_whole, walk);
        self
    }

    /// `stored` as a search with these filters reads it, or `None` where its authors
    /// wrote nothing, so that nothing can answer. How much they wrote is counted
    /// first ([`corpus::written`]), and only where the copy would be asked for them:
    /// it holds the author and no index of it, so it is the read for many items.
    async fn read_for_authors(
        &self,
        stored: corpus::Stored,
        filters: &EffectiveFilters,
    ) -> Result<Option<corpus::Stored>, sqlx::Error> {
        if !filters.filters_by_author() || !stored.authors {
            return Ok(Some(stored));
        }
        // No further than what is ranked whole, or the two reads could answer
        // differently: a test's bound can be the smaller one.
        let few = corpus::WRITTEN_FEW.min(self.bounds.0);
        let wrote = corpus::written(&self.pool, &filters.authors(), few).await?;
        Ok(match wrote {
            corpus::Written::Nothing => None,
            corpus::Written::Few => Some(stored.by_their_items()),
            corpus::Written::Many => Some(stored),
        })
    }

    /// The corpora a statement is built over: [`corpus::ALL`], less notes
    /// while they are hidden.
    fn corpora(&self) -> &'static [&'static corpus::Corpus] {
        if self.notes_shown {
            corpus::ALL
        } else {
            corpus::WITHOUT_NOTES
        }
    }

    /// A searcher labelling groups from what the adapters declared.
    #[must_use]
    pub fn with_kinds(pool: PgPool, kinds: KindCatalog) -> Self {
        Self {
            pool,
            kinds,
            payload_paths: Vec::new(),
            unsearchable: Vec::new(),
            aliases: Vec::new(),
            notes_shown: true,
            bounds: (sql::RANKED_WHOLE, sql::WALK),
            windows: cfg!(windows),
            picker: None,
            vouchers: None,
            everything: EverythingMatches::default(),
            files: None,
            now: None,
        }
    }

    /// The same searcher, reading what these adapters declare about their
    /// payloads -- their **templates**, since where a source keeps its parent
    /// is a property of the adapter kind and not of the instance (#277's
    /// reading, which `knobas_app::sources::paths` makes too). Their search
    /// aliases too (#2654), and the words they declare for their kinds, which
    /// a group and a `kind:` suggestion are labelled with (#2931).
    #[must_use]
    pub fn with_payload_paths(
        mut self,
        templates: impl IntoIterator<Item = knobas_source::SourceDescriptor>,
    ) -> Self {
        let templates: Vec<knobas_source::SourceDescriptor> = templates.into_iter().collect();
        self.aliases = templates
            .iter()
            .filter(|template| !template.search_aliases.is_empty())
            .map(|template| {
                (
                    template.adapter_kind.clone(),
                    template.search_aliases.clone(),
                )
            })
            .collect();
        self.unsearchable = templates
            .iter()
            .map(|template| {
                (
                    template.adapter_kind.clone(),
                    template
                        .entity_kinds
                        .iter()
                        .filter(|kind| !kind.searchable)
                        .map(|kind| kind.id.clone())
                        .collect(),
                )
            })
            .collect();
        let mut kinds = Vec::new();
        self.payload_paths = templates
            .into_iter()
            .map(|template| {
                kinds.extend(template.entity_kinds);
                (template.adapter_kind, template.payload_paths)
            })
            .collect();
        self.kinds = KindCatalog::from_infos(kinds);
        self
    }

    /// A searcher reading what these adapters declare, **and the database's
    /// stored copy of the same declarations**, written from the same list in
    /// the same call so the two cannot differ (#627, ADR-0019).
    ///
    /// `under:` no longer walks the declarations per query: migration `0028`
    /// keeps `sync.item_parent`, the names every item answers to, and
    /// recomputes it from `sync.parent_declaration` whenever an item or a
    /// declaration changes; which adapter a source uses is matched when the
    /// rows are read, so a source command recomputes nothing. This writes that table
    /// whole -- each template's `payload_paths` under its adapter kind, every
    /// other adapter kind removed. It reads the table first and writes only
    /// when it differs, so a call that changes nothing is one read, takes no
    /// lock and recomputes nothing. The path line and coverage still read the in-memory copy
    /// [`Self::with_payload_paths`] keeps.
    ///
    /// The one way the app builds its searcher, and the one way a test that
    /// searches `under:` builds one. [`Self::declaring_with`] with the app's
    /// batch and no one counting.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the declarations cannot be written.
    pub async fn declaring(
        pool: PgPool,
        templates: impl IntoIterator<Item = knobas_source::SourceDescriptor>,
    ) -> Result<Self, SearchError> {
        Self::declaring_with(pool, templates, REREAD_BATCH, |_| {}).await
    }

    /// [`Self::declaring`], saying how far it is (#2980).
    ///
    /// A changed declaration owes every item whose stored rows read the part
    /// that changed (migration `0112`): this stores the declarations and the
    /// items they owe in one transaction, then reads the items again `batch`
    /// at a time, a transaction each, and calls `progress` before the first
    /// batch and after each. A quit between batches leaves the items still
    /// owed, and the next call finishes them, changed declarations or not; a
    /// call with nothing owed and nothing changed never calls `progress`. The
    /// boot screen draws the counts (`DbState::Starting`).
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the declarations cannot be written or an owed
    /// batch cannot be read again. Each batch committed stays done.
    pub async fn declaring_with(
        pool: PgPool,
        templates: impl IntoIterator<Item = knobas_source::SourceDescriptor>,
        batch: u32,
        progress: impl FnMut(Rereading),
    ) -> Result<Self, SearchError> {
        let searcher = Self::new(pool).with_payload_paths(templates);
        let kinds: Vec<String> = searcher
            .payload_paths
            .iter()
            .map(|(kind, _)| kind.clone())
            .collect();
        let declared: Vec<serde_json::Value> = searcher
            .payload_paths
            .iter()
            .map(|(adapter, paths)| {
                let unsearchable = searcher
                    .unsearchable
                    .iter()
                    .find(|(kind, _)| kind == adapter)
                    .map_or(&[][..], |(_, kinds)| kinds.as_slice());
                stored_declaration(paths, unsearchable)
            })
            .collect();
        let paths: Vec<sqlx::types::Json<&serde_json::Value>> =
            declared.iter().map(sqlx::types::Json).collect();
        // Read first, and write only on a difference: this runs on every
        // command, and an `on conflict do update` locks the row it matches
        // even when its `where` then declines to change it. Equal is the
        // usual case -- every call after bring-up's first one. The same
        // statement asks whether a recompute was cut off, so the usual case
        // stays one round trip.
        let (stored, owed): (serde_json::Value, bool) = sqlx::query_as(
            "select coalesce(jsonb_agg(jsonb_build_array(adapter_kind, payload_paths)
                                       order by adapter_kind), '[]'::jsonb),
                    exists (select from sync.item_owed)
               from sync.parent_declaration",
        )
        .fetch_one(&searcher.pool)
        .await?;
        let mut wanted: Vec<(String, serde_json::Value)> = kinds
            .iter()
            .cloned()
            .zip(declared.iter().cloned())
            .collect();
        wanted.sort_by(|a, b| a.0.cmp(&b.0));
        let stored: Vec<(String, serde_json::Value)> =
            serde_json::from_value(stored).unwrap_or_default();
        let changed = stored != wanted;
        if !changed && !owed {
            return Ok(searcher);
        }
        if changed {
            let mut tx = searcher.pool.begin().await?;
            // The trigger records the items the change owes instead of
            // reading them again (`0112`), and owes only the stored tables
            // whose keys changed. On 119,310 items (#2980): a changed state
            // tone owes nothing and takes 0.4 s; a change that owes every
            // ticket's every table takes 3.2 s here and 1.1 ms an item in
            // [`REREAD_BATCH`]es after it, where before one statement read
            // them all again at 1.6 ms an item (110.8 s; the #745 review's
            // 7.6 s at 100,000 items was the parents alone, over 13,334
            // small seeded rows). The app's pool cancels a
            // statement after thirty seconds, and a slower machine should
            // not have every search retry the write and be cancelled with
            // it, so the limit is lifted for this transaction alone (`local`
            // ends with it).
            sqlx::query("set local statement_timeout = 0")
                .execute(&mut *tx)
                .await?;
            sqlx::query("set local knobas.owe_declared = 'on'")
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "insert into sync.parent_declaration (adapter_kind, payload_paths)
                 select * from unnest($1::text[], $2::jsonb[])
                 on conflict (adapter_kind) do update set payload_paths = excluded.payload_paths
                  where sync.parent_declaration.payload_paths
                        is distinct from excluded.payload_paths",
            )
            .bind(&kinds)
            .bind(&paths)
            .execute(&mut *tx)
            .await?;
            sqlx::query("delete from sync.parent_declaration where adapter_kind <> all($1)")
                .bind(&kinds)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
        reread_owed(&searcher.pool, batch, progress).await?;
        Ok(searcher)
    }

    /// What this installation is configured with, its sources given their
    /// declarations, the reader's tone overrides merged in (spec #2463).
    ///
    /// The overrides are read here, per vocabulary, rather than kept beside
    /// [`Self::with_payload_paths`]' copy: that copy is the adapters' own and
    /// is what [`Self::declaring`] writes into `sync.parent_declaration`, so an
    /// override never reaches the stored table and never recomputes the
    /// parents. Two round trips: the source listing, and a read of a table of
    /// a few rows.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if a read fails.
    pub async fn vocabulary(&self) -> Result<Vocabulary, SearchError> {
        let overrides = knobas_core::state_colours::overrides(&self.pool).await?;
        let templates: Vec<(String, Vec<knobas_core::payload::KindPaths>)> = self
            .payload_paths
            .iter()
            .map(|(adapter, paths)| {
                (
                    adapter.clone(),
                    knobas_core::state_colours::merged(paths.clone(), &overrides),
                )
            })
            .collect();
        let mut vocab = Vocabulary::load(&self.pool, self.kinds.clone())
            .await?
            .declaring(&templates)
            .aliasing(self.aliases.iter().cloned());
        if let Some(picker) = &self.picker {
            // Read on their own where the names are not yet (ux26): the
            // first key typed after a start reads as the key. A failed read
            // reads no key, as before.
            vocab.projects = match picker.projects_read(&self.pool).await {
                Ok(projects) => projects,
                Err(_) => picker.projects(),
            };
        }
        Ok(vocab)
    }

    /// Read `raw` as a link-set pattern (#868, R-7.2) with this
    /// installation's vocabulary (`source:` and `in:` resolved), or say why
    /// it is not one: [`query::pattern_of`].
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the vocabulary cannot be read. A text that is
    /// not a pattern is the inner `Err`, never an error.
    pub async fn pattern(&self, raw: &str) -> Result<Result<Pattern, String>, SearchError> {
        if raw.chars().count() > MAX_RAW_CHARS {
            return Ok(Err(format!(
                "a pattern is at most {MAX_RAW_CHARS} characters"
            )));
        }
        let vocab = self.vocabulary().await?;
        Ok(query::pattern_of(&query::parse(raw, &vocab)))
    }

    /// The pool this searcher reads through.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Answer one launcher query.
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a query outside the engine's bounds,
    /// [`SearchError::Db`] if the statement fails.
    pub async fn search(&self, query: SearchQuery) -> Result<SearchResponse, SearchError> {
        self.search_as(query, true).await
    }

    /// [`Self::search`] with a word's first characters ranked as longer words
    /// are ([`sql::search_sql`]), as every query was answered before the
    /// one-letter pass (2026-11-15): the reference `tests/it/one_letter.rs`
    /// and `tests/it/short_words.rs` hold the queries the names do not
    /// answer to, and show one to three characters against.
    ///
    /// # Errors
    ///
    /// As [`Self::search`].
    #[cfg(any(test, feature = "test-util"))]
    pub async fn search_by_words(&self, query: SearchQuery) -> Result<SearchResponse, SearchError> {
        self.search_as(query, false).await
    }

    /// [`Self::search`], a word's first characters answered by names where
    /// `by_name` says so.
    async fn search_as(
        &self,
        query: SearchQuery,
        by_name: bool,
    ) -> Result<SearchResponse, SearchError> {
        let started = Instant::now();
        let query = validate(query)?;

        // The vocabulary, and beside it what the database holds of the
        // mirror's stored reads (migrations `0084` and `0093` to `0095`,
        // [`corpus::stored`]): one round trip, asked while the vocabulary's
        // two reads are out, so it adds no wait of its own.
        let (vocab, stored) = tokio::try_join!(self.vocabulary(), async {
            Ok(corpus::stored(&self.pool).await?)
        })?;
        let mut parsed = query::parse(&query.raw, &vocab);
        // Pipelines under the shell's word, and no runs or commits (#2422).
        let frames = frames::LauncherFrames::of(&vocab.declarations);
        // Whether an `under:` value names any parent is the mirror's to say,
        // and it is said before the echo is built so the greyed-out token
        // rides back with everything else the parse reported. The same read
        // says which known names have nothing the launcher admits beneath
        // them, the left-out kinds being what it leaves out (#2495).
        let known_under = under::report_unknown(&self.pool, &mut parsed, &frames.left_out).await?;
        // Settings › Search (D13): under *Everything*, what a cleared box
        // leaves to names and keys, bound only where words are matched.
        let everything = if query.titles {
            EverythingMatches::default()
        } else {
            self.everything
        };
        let filters = EffectiveFilters {
            titles: query.titles,
            excerpts: !query.titles,
            pipeline_kinds: frames.pipelines,
            hidden_kinds: frames.left_out,
            names_only_kinds: everything.names_only_kinds(),
            no_logs: !everything.build_logs,
            now: self.now,
            ..query::merge(&parsed, &query.filters)
        };
        let mut interpreted = ParsedQuery {
            filters: filters.echo(),
            ..parsed.query.clone()
        };

        // What the authors asked for wrote decides how they are read (#3110).
        let read = self.read_for_authors(stored, &filters).await?;
        // Nothing can answer: a parent with nothing admitted beneath it, or a
        // name no item carries.
        let admits_nothing = known_under.admits_nothing || read.is_none();
        let stored = read.unwrap_or(stored);

        let text = (!parsed.query.text.is_empty()).then_some(parsed.query.text.as_str());

        // An empty box is the *board's* job (see `launcher_board`), and so is
        // a query that is nothing but grammar: the builder would generate a
        // browse over the whole mirror and count every row in it.
        if text.is_none() && filters.is_empty() {
            return Ok(empty(interpreted, started));
        }
        // A corpus M1 does not have answers with nothing rather than with
        // something else's rows (interfaces §2.4).
        if empty_corpus(parsed.query.prefix) {
            return Ok(empty(interpreted, started));
        }

        // The picker's names, read beside the statements (D6): only for a
        // searcher that holds names, text of two letters and more, and a
        // query whose `under:` admits something.
        let picking = self
            .picker
            .as_ref()
            .filter(|picker| picker.holds_names() && !admits_nothing)
            .and(text)
            .and_then(|typed| {
                picker::Typed::read(typed)
                    .filter(|read| read.letters() >= 2)
                    .map(|read| (typed.to_owned(), read))
            });
        // A leading `!` on a word is the picker's sign for *not*, and
        // `websearch_to_tsquery` would read it as the word itself: the
        // statements are handed `-` in its place (D4 rule 9). The echo stays
        // as typed.
        let negated = picking
            .as_ref()
            .and_then(|(typed, _)| query::bangs_as_minus(typed));
        let text = negated.as_deref().or(text);
        // A ticket key typed with a space or none (`pay 123`, `pay123`), read
        // as the key where the mirror's tickets are numbered under its
        // project ([`typed_key`]): asked beside the words as typed, its
        // answer leads, and the words' answer follows it.
        let keyed = text.and_then(|typed| vocab.projects.read(typed));
        interpreted.keyed.clone_from(&keyed);

        // An `under:` scoped to names with nothing admitted beneath any of
        // them answers with nothing, and the statement is not asked: to say
        // nothing, it reads the whole mirror, and with a word the run logs
        // beside it (#2495).
        let ask = async |text: Option<&str>, prefix_last: bool| {
            if admits_nothing {
                return Ok::<(Vec<RawHit>, AnswerOrder), SearchError>((
                    Vec::new(),
                    AnswerOrder::Whole,
                ));
            }
            // A word's first characters are read off the stored ones only
            // once every item has its own (`Stored::names`): until bring-up's
            // fill has passed, they are ranked as every query was before.
            let named = self
                .rows_by_name(
                    text.filter(|_| by_name && stored.names),
                    prefix_last,
                    &filters,
                    query.limit,
                )
                .await?;
            Ok(match named {
                Named::Rows(rows) => (rows, AnswerOrder::Names),
                words => {
                    // The mirror's match stage off its search copies alone,
                    // once every copy holds what the stage reads (migration
                    // `0084`).
                    let corpora = corpus::with_mirror(
                        corpus::searched(self.corpora(), filters.titles, !filters.no_logs),
                        stored.mirror,
                    );
                    // An author who wrote much is a filter of the copy, once every
                    // copy holds its item's (migration `0122`). A word's first
                    // characters with one are ranked whole still: the names'
                    // index holds no author (ruling 11 of 2026-11-16).
                    let author_bounded = !filters.filters_by_author()
                        || (stored.authors
                            && !text.is_some_and(|typed| prefix_last && named_by_its_start(typed)));
                    let (rows, order) = self
                        .rows_by_words(
                            &corpora,
                            text,
                            prefix_last,
                            &filters,
                            query.limit,
                            by_name && stored.whole() && author_bounded,
                        )
                        .await?;
                    match words {
                        // Few names: the text's rows in the room they leave.
                        // They lead the answer, so it is the names' unless
                        // better matches can be missing from the text's.
                        Named::Few(names) => (
                            group::filled(names, rows, PER_GROUP, query.limit),
                            match order {
                                AnswerOrder::Newest => order,
                                _ => AnswerOrder::Names,
                            },
                        ),
                        // No name holds the characters, or they are no
                        // word's first: the words' answer whole.
                        _ => (rows, order),
                    }
                }
            })
        };
        // The files (the everything-search decisions, D8): under
        // *Everything*, with words, a box of them set, and the kinds asked for
        // admitting repositories. Read beside the picker's names, and their
        // rows read by the picker's statement.
        let file_reads = knobas_files::Reads {
            names: everything.file_names,
            text: everything.file_text,
        };
        let filing = self
            .files
            .as_ref()
            .filter(|files| files.holds_files())
            .filter(|_| !filters.titles && !file_reads.none() && !admits_nothing)
            .filter(|_| {
                let kinds = filters.kind_scope();
                kinds.is_empty() || kinds.iter().any(|kind| kind == "repo")
            })
            .and(text)
            .map(str::to_owned);
        let names = async {
            let typed = picking.as_ref().map(|(typed, _)| typed.as_str());
            if typed.is_none() && filing.is_none() {
                return Ok::<Option<PickedRows>, SearchError>(None);
            }
            self.named_and_filed(typed, filing.as_deref(), file_reads, &filters, query.limit)
                .await
                .map(Some)
        };
        // What the mirror's words make of the text, under *Everything* (the
        // fuzzy-search decisions, D10): the longer words a written word is
        // part of, asked beside the text as typed, and the nearest written
        // word for one nobody wrote, asked only where the text found nothing.
        let reading = match (&self.picker, text) {
            (Some(picker), Some(typed)) if !filters.titles && picker.holds_words() => {
                picker.reading(typed, parsed.prefix_last_term)
            }
            _ => picker::WordReading::default(),
        };
        let parts = async {
            match reading.parts.as_deref() {
                Some(parts) if !admits_nothing => ask(Some(parts), false).await.map(Some),
                _ => Ok::<Option<(Vec<RawHit>, AnswerOrder)>, SearchError>(None),
            }
        };
        // The corrected text is known before the first answer: asked beside it,
        // and taken only where the text as typed found nothing, so a key with
        // a word nobody wrote waits for one round trip, not two.
        let corrected = async {
            match reading.corrected.as_deref() {
                Some(corrected) if !admits_nothing => ask(Some(corrected), parsed.prefix_last_term)
                    .await
                    .map(Some),
                _ => Ok::<Option<(Vec<RawHit>, AnswerOrder)>, SearchError>(None),
            }
        };
        let keyed_answer = async {
            match keyed.as_deref() {
                Some(keyed) => ask(Some(keyed), parsed.prefix_last_term).await.map(Some),
                None => Ok::<Option<(Vec<RawHit>, AnswerOrder)>, SearchError>(None),
            }
        };
        // Each branch on the heap (the ux21 Windows pass, 2026-11-19): four
        // of them hold a whole `ask`, so inline they made this future 37 kB,
        // and Windows copies a command's future several times on the main
        // thread before it is spawned: the launcher's first letter overflowed
        // the 1 MB of stack it had then (`0xc00000fd`). It has 8 MB since
        // #3121. Nothing holds this future to a size.
        let (rows, parted, picked, corrected_rows, keyed_rows) = tokio::join!(
            Box::pin(ask(text, parsed.prefix_last_term)),
            Box::pin(parts),
            Box::pin(names),
            Box::pin(corrected),
            Box::pin(keyed_answer)
        );
        let (mut rows, mut order) = rows?;
        let corrected_rows = corrected_rows?;
        // The key's answer, where it holds a row: the text found something,
        // so no word of it is corrected.
        let keyed_rows = keyed_rows?.filter(|(keyed, _)| keyed.iter().any(RawHit::is_hit));
        let mut needles = query::needles(&parsed.query.text);
        let mut needles_of = |asked: &str| {
            for needle in query::needles(asked) {
                if !needles.contains(&needle) {
                    needles.push(needle);
                }
            }
        };
        if rows.is_empty()
            && keyed_rows.is_none()
            && let (Some(corrected), Some(answer)) = (reading.corrected.as_deref(), corrected_rows)
        {
            (rows, order) = answer;
            needles_of(corrected);
        }
        // Where the words found no row, the text's rows on the page are the longer
        // forms' or the key's, and so is what the answer says of them (#3119).
        let found = rows.iter().any(RawHit::is_hit);
        // The picker's names join the text's own answer (D6), and the rows of
        // the longer words follow in the room both leave (D10): a name the
        // second ask also found stands where the merge put it, not after a
        // single mention.
        // The files' rows the text alone found, placed last (D9 row 7), and
        // what the files found of every repository on the page.
        let mut filed: Option<(Vec<RawHit>, HashMap<String, group::InFiles>)> = None;
        if let Some(picked) = picked? {
            let PickedRows {
                rows: picked,
                found,
                text_only,
            } = picked;
            let (last, picked): (Vec<RawHit>, Vec<RawHit>) = picked
                .into_iter()
                .partition(|row| row.id().is_some_and(|id| text_only.contains(id)));
            let named = |title: &str| {
                picking
                    .as_ref()
                    .is_some_and(|(_, typed)| typed.names(title))
            };
            rows = group::with_names(rows, picked, &named, PER_GROUP, query.limit);
            filed = Some((last, found));
        }
        if let Some((parted, parts_order)) = parted?.filter(|(parted, _)| !parted.is_empty()) {
            if !found {
                order = parts_order;
            }
            if let Some(asked) = reading.parts.as_deref() {
                needles_of(asked);
            }
            rows = group::filled(rows, parted, PER_GROUP, query.limit);
        }
        if let (Some(keyed), Some((answer, keyed_order))) = (keyed.as_deref(), keyed_rows) {
            if !found {
                order = keyed_order;
            }
            needles_of(keyed);
            rows = group::keyed_first(answer, rows, PER_GROUP, query.limit);
        }
        if let Some((last, found)) = filed {
            if last.iter().any(RawHit::is_hit) {
                rows = group::filled(rows, last, PER_GROUP, query.limit);
            }
            // A repository the statements found that the files found too
            // keeps its place and is shown by its file (D9 point 6).
            for row in &mut rows {
                if let Some(in_files) = row.id().and_then(|id| found.get(id)) {
                    row.in_files = Some(in_files.clone());
                }
            }
        }
        if let Some((_, typed)) = &picking {
            group::mark(&mut rows, typed);
        }
        if rows.is_empty() {
            interpreted.left_out_tokens = under::left_out_tokens(&parsed, &known_under, &filters);
        }
        let mut groups = if filters.excerpts {
            group::with_excerpts(rows, &vocab.kinds, &needles, &filters.names_only_kinds)
        } else {
            group::group(rows, &vocab.kinds)
        };
        flag_lists_needing_attention(&mut groups, &vocab);

        // A second round trip, and only for a query that filtered by author
        // (issue #141) or by parent (#595). It answers a question the statement above structurally
        // cannot: the match set says which rows came back, never whether a
        // source *could have* contributed one -- and those two are what an
        // empty `author:` result has to be told apart by.
        let vouchers = self.vouchers.clone().unwrap_or_default();
        let coverage = coverage::report(&self.pool, &vocab, &filters, &vouchers).await?;

        Ok(SearchResponse {
            interpreted,
            // Nothing found was looked for whole.
            order: if groups.is_empty() {
                AnswerOrder::Whole
            } else {
                order
            },
            total: groups.iter().map(|g| g.total).sum(),
            groups,
            coverage,
            took_ms: took_ms(started),
        })
    }

    /// The rows the picker chooses for `typed` (D5), as the statement that
    /// reads them by key gives them (D8, [`sql::picked_sql`]): live, within
    /// every filter, each kind's best ten and twice the page at most. The
    /// read itself runs on a blocking thread, one core, and the statement
    /// on a pooled connection of its own, beside the words' statements.
    async fn picked_rows(
        &self,
        typed: &str,
        filters: &EffectiveFilters,
        limit: u32,
    ) -> Result<Vec<RawHit>, SearchError> {
        let Some(picker) = self.picker.clone() else {
            return Ok(Vec::new());
        };
        let limits = picker::Limits {
            sources: filters.sources.clone(),
        };
        let typed = typed.to_owned();
        let Ok(picked) = tokio::task::spawn_blocking(move || picker.pick(&typed, &limits)).await
        else {
            // A read that panicked answers as no names: the statements'
            // rows stand alone.
            return Ok(Vec::new());
        };
        if picked.is_empty() {
            return Ok(Vec::new());
        }
        let built = sql::picked_sql(
            &picked.ids(),
            &picked.ranks(),
            filters,
            PER_GROUP,
            limit.saturating_mul(2),
        );
        Ok(sql::fetch_kept(&self.pool, built).await?)
    }

    /// The picker's names and the repositories the files found (the
    /// everything-search decisions, D8 and D9), read side by side on two
    /// blocking threads, then by one statement ([`sql::picked_sql`]): the
    /// picker's rows with their ranks, and each repository the files found
    /// and the picker did not with the rank D9 gives it. A repository of a
    /// source the query leaves out is dropped.
    async fn named_and_filed(
        &self,
        typed: Option<&str>,
        filing: Option<&str>,
        reads: knobas_files::Reads,
        filters: &EffectiveFilters,
        limit: u32,
    ) -> Result<PickedRows, SearchError> {
        let picker = self.picker.clone().zip(typed.map(str::to_owned));
        let limits = picker::Limits {
            sources: filters.sources.clone(),
        };
        let files = self.files.clone().zip(filing.map(str::to_owned));
        let most = if filters.sources.is_empty() { 30 } else { 200 };
        let asked = files.clone();
        let (picked, in_files) = tokio::join!(
            async move {
                match picker {
                    Some((picker, typed)) => {
                        tokio::task::spawn_blocking(move || picker.pick(&typed, &limits))
                            .await
                            .unwrap_or_default()
                    }
                    None => picker::Picked::default(),
                }
            },
            async move {
                match asked {
                    Some((index, typed)) => {
                        tokio::task::spawn_blocking(move || index.ask(&typed, reads, most))
                            .await
                            .unwrap_or_default()
                    }
                    None => Vec::new(),
                }
            }
        );
        let mut ids = picked.ids();
        let mut ranks = picked.ranks();
        let mut found: HashMap<String, group::InFiles> = HashMap::new();
        let mut text_only: HashSet<String> = HashSet::new();
        if let Some((index, typed)) = &files {
            let repos = index.repos();
            let terms = knobas_core::code_text::query(typed).terms;
            let (mut named, mut texted) = (0_usize, 0_usize);
            for hit in in_files {
                let Some(repo) = repos.get(&hit.no) else {
                    continue;
                };
                if !filters.sources.is_empty() && !filters.sources.contains(&repo.source_id) {
                    continue;
                }
                let id = repo.entity_id.clone();
                found.insert(
                    id.clone(),
                    group::InFiles {
                        found: types::FilesFound {
                            by_text: hit.by_text,
                            by_name: hit.by_name,
                            branch: repo.branch.clone(),
                        },
                        excerpt: files::excerpt(&hit.best, &terms),
                    },
                );
                // A repository the picker chose keeps the picker's rank.
                if ids.contains(&id) {
                    continue;
                }
                let rank = if hit.by_name > 0 {
                    named += 1;
                    files::named_rank(named - 1)
                } else {
                    texted += 1;
                    text_only.insert(id.clone());
                    files::text_rank(texted - 1)
                };
                ids.push(id);
                ranks.push(rank);
            }
        }
        if ids.is_empty() {
            return Ok(PickedRows::default());
        }
        let built = sql::picked_sql(&ids, &ranks, filters, PER_GROUP, limit.saturating_mul(2));
        let mut rows: Vec<RawHit> = sql::fetch_kept(&self.pool, built).await?;
        for row in &mut rows {
            if let Some(in_files) = row.id().and_then(|id| found.get(id)) {
                row.in_files = Some(in_files.clone());
            }
        }
        Ok(PickedRows {
            rows,
            found,
            text_only,
        })
    }

    /// The rows **a word's first characters** are answered with: one typed
    /// character (the one-letter pass, 2026-11-15;
    /// `docs/decisions/2026-11-15-one-letter-is-answered-by-names.md`), and
    /// two or three (the two-letters pass, 2026-11-16;
    /// `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`).
    /// The names that hold a word beginning with them, those that begin
    /// with them first, then the newest ([`sql::letter_sql`]), under
    /// *Titles* and under *Everything* alike.
    ///
    /// Where [`sql::search_sql`] is to answer instead, or beside, it says
    /// which way:
    ///
    /// * [`Named::NotAsked`] for a longer word, a finished one (`p` and a
    ///   space), two or three characters that are not all letters and
    ///   digits, or a query that asks what the stored characters do not
    ///   hold.
    /// * [`Named::NoName`] where, under *Everything*, no name holds the
    ///   characters, so the bodies are asked as before and *nothing matches*
    ///   stays true of them too.
    /// * [`Named::Few`] where, under *Everything*, the names of two or three
    ///   characters are few, filling no kind and not the page
    ///   ([`group::few`]): the text is asked too, and its rows take the room
    ///   the names leave ([`group::filled`]). Names that fill a kind are the
    ///   answer, and so are one character's, as they were decided.
    ///
    /// Under *Titles* the names were the whole question, and none is the
    /// answer.
    async fn rows_by_name(
        &self,
        words: Option<&str>,
        prefix_last: bool,
        filters: &EffectiveFilters,
        limit: u32,
    ) -> Result<Named, sqlx::Error> {
        let Some(typed) = words.filter(|text| prefix_last && named_by_its_start(text)) else {
            return Ok(Named::NotAsked);
        };
        // Names, so no run log: a log is never one (`corpus::searched`).
        let corpora = corpus::searched(self.corpora(), true, true);
        let Some(built) = sql::letter_sql(&corpora, typed, filters, PER_GROUP, limit) else {
            return Ok(Named::NotAsked);
        };
        let rows: Vec<RawHit> = sql::fetch_named(&self.pool, built).await?;
        Ok(if filters.titles {
            Named::Rows(rows)
        } else if rows.is_empty() {
            Named::NoName
        } else if typed.chars().count() > 1 && group::few(&rows, PER_GROUP, limit) {
            Named::Few(rows)
        } else {
            Named::Rows(rows)
        })
    }

    /// The rows **words** are answered with (the long-words pass, 2026-11-16;
    /// `docs/decisions/2026-11-16-a-word-many-rows-hold.md`): four typed
    /// characters and more, a finished word, and what a word's first
    /// characters leave to the text ([`Self::rows_by_name`]).
    ///
    /// The matches are counted first, no further than one past
    /// [`sql::RANKED_WHOLE`] ([`sql::probe_sql`]):
    ///
    /// * **Few rows hold the query**: every match is ranked, as
    ///   [`sql::search_sql`] always ranked, the same answer
    ///   ([`sql::kept_search_sql`]).
    /// * **Many do**: the rows the query names, ranked where they are few
    ///   and the newest where they are many too, and under *Everything*,
    ///   where they leave a kind room, that kind's newest rows whose text
    ///   holds it ([`sql::broad_sql`]). Ranking 18,553 matches to keep ten a
    ///   kind was 54 ms of `payout` on Björn's scale; this is 10.
    ///
    /// Both run under one plan a connection ([`sql::fetch_kept`]), and which of
    /// the two it was is answered beside the rows ([`AnswerOrder`], #3119).
    ///
    /// `bounded` says the stored reads those statements take are whole
    /// (`corpus::Stored::whole`, and `Stored::authors` for a query with one)
    /// and a word's first characters are answered by names: where it is false,
    /// and for a browse, a query that asks what the narrow relations do not hold
    /// (a parent, a reach, a name glob) or one with a ticket key,
    /// [`sql::search_sql`] answers, planned for the query, as before.
    async fn rows_by_words(
        &self,
        corpora: &[&'static corpus::Corpus],
        text: Option<&str>,
        prefix_last: bool,
        filters: &EffectiveFilters,
        limit: u32,
        bounded: bool,
    ) -> Result<(Vec<RawHit>, AnswerOrder), sqlx::Error> {
        let whole = || sql::search_sql(corpora, text, prefix_last, filters, PER_GROUP, limit);
        let Some(typed) = text.filter(|_| bounded) else {
            return Ok((self.rows_of(whole(), text).await?, AnswerOrder::Whole));
        };
        let (ranked_whole, walk) = self.bounds;
        let Some(probe) = sql::probe_sql(typed, prefix_last, filters, ranked_whole) else {
            return Ok((self.rows_of(whole(), text).await?, AnswerOrder::Whole));
        };
        // The count and the answer in one transaction, on one connection.
        let mut kept = sql::Kept::begin(&self.pool).await?;
        let (matched, named) = kept
            .fetch::<(i64, i64)>(probe)
            .await?
            .first()
            .copied()
            .unwrap_or_default();
        let cap = i64::from(ranked_whole);
        let (built, order) = if matched <= cap {
            (
                sql::kept_search_sql(corpora, typed, prefix_last, filters, PER_GROUP, limit),
                AnswerOrder::Whole,
            )
        } else {
            let names = if named <= cap {
                sql::Names::Ranked
            } else {
                sql::Names::Newest
            };
            let built = sql::broad_sql(
                corpora,
                typed,
                prefix_last,
                filters,
                PER_GROUP,
                limit,
                names,
                walk,
                ranked_whole,
            );
            (built, AnswerOrder::Newest)
        };
        let Some(built) = built else {
            kept.end().await?;
            return Ok((self.rows_of(whole(), text).await?, AnswerOrder::Whole));
        };
        let rows = kept.fetch(built).await?;
        kept.end().await?;
        Ok((rows, order))
    }

    /// The rows of a statement [`sql::search_sql`] built: through the indexes
    /// when it has words to match ([`sql::fetch_matched`]), the narrow table
    /// read whole for a single character
    /// ([`sql::fetch_matched_by_a_letter`]), as the planner chooses for a
    /// browse. A single character reaches it from the Docs search, and from
    /// the launcher only where no name holds it, it is a finished word, or an
    /// author or a ticket key is asked with it ([`Self::rows_by_name`]).
    async fn rows_of(
        &self,
        built: sql::SearchSql,
        words: Option<&str>,
    ) -> Result<Vec<RawHit>, sqlx::Error> {
        match words {
            // One character matches most of any mirror: read whole, where
            // the whole is the narrow table and not the mirror's own rows.
            Some(text) if text.chars().count() == 1 && built.matches_narrowly() => {
                sql::fetch_matched_by_a_letter_as(&self.pool, built, self.windows).await
            }
            Some(_) => sql::fetch_matched_as(&self.pool, built, self.windows).await,
            None => sql::query_as_with(built).fetch_all(&self.pool).await,
        }
    }

    /// Every entity id of `kind` the query admits, uncapped (#810): the
    /// ticket-first Tickets view's server-side filter (R-2.7), which hands the
    /// ids to the board it narrows. `None` for a query with neither text nor a
    /// filter, which narrows nothing; `Some` of none for one that admits no
    /// `kind` (a `type:` naming another kind among them).
    ///
    /// The keys are the launcher's: [`query::parse`] and [`query::merge`]
    /// with no chips, matched by the predicates [`sql::search_sql`] uses. The
    /// words are the view's: each must appear in the row's key, title,
    /// assignee or epic, a `-word` or `-"phrase"` must not, and `or`
    /// separates alternatives ([`query::word_alternatives`],
    /// [`sql::ids_sql`], #1889). A key typed with a space or none (`pay
    /// 123`, `pay123`) admits what the key admits too, where the searcher's
    /// picker holds its project ([`typed_key::alternatives`]). Over the live mirror. A prefix (`#`, `>`)
    /// and `list:` mean nothing here and are not acted on.
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a query past the launcher's length,
    /// [`SearchError::Db`] if a statement fails.
    pub async fn matching_ids(
        &self,
        raw: &str,
        kind: &str,
    ) -> Result<Option<Vec<String>>, SearchError> {
        let vocab = self.vocabulary().await?;
        self.matching_ids_in(&vocab, raw, kind).await
    }

    /// [`matching_ids`](Self::matching_ids) against a vocabulary the caller
    /// already loaded from [`vocabulary`](Self::vocabulary), for a command that
    /// needs the identity in it too and so loads it once (#1659).
    ///
    /// # Errors
    ///
    /// As [`matching_ids`](Self::matching_ids).
    pub async fn matching_ids_in(
        &self,
        vocab: &Vocabulary,
        raw: &str,
        kind: &str,
    ) -> Result<Option<Vec<String>>, SearchError> {
        match Self::admits_in(vocab, raw, kind)? {
            Admits::Every => Ok(None),
            Admits::Nothing => Ok(Some(Vec::new())),
            Admits::Some(narrowing) => Ok(Some(narrowing.ids(&self.pool).await?)),
        }
    }

    /// What `raw` admits of `kind`, as [`matching_ids`](Self::matching_ids)
    /// reads it, without asking the mirror for the ids: for a reader that
    /// narrows a scan of its own by the query ([`Narrowing`]), the Tickets
    /// view's board, which then reads its tickets once and not twice (the
    /// broad-keys pass, 2026-11-13).
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a query past the launcher's length.
    pub fn admits_in(vocab: &Vocabulary, raw: &str, kind: &str) -> Result<Admits, SearchError> {
        let query = validate(SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 1,
            filters: SearchFilters::default(),
        })?;
        let parsed = query::parse(&query.raw, vocab);
        let mut filters = query::merge(&parsed, &query.filters);
        let alternatives = typed_key::alternatives(&parsed.query.text, &vocab.projects);
        if alternatives.is_empty() && filters.is_empty() {
            return Ok(Admits::Every);
        }
        if !filters.kinds.is_empty() && !filters.kinds.iter().any(|k| k == kind) {
            return Ok(Admits::Nothing);
        }
        filters.kinds = vec![kind.to_owned()];
        Ok(Admits::Some(Box::new(Narrowing {
            alternatives,
            filters,
        })))
    }

    /// The Docs search (#860, R-10.3, R-10.4): the live pages a query
    /// admits, best first, at most `limit` of them, with how many there are
    /// in all and the words and phrases a reader marks.
    ///
    /// The launcher's grammar and statement ([`query::parse`],
    /// [`sql::search_sql`]) over the mirror, kept to pages: every word must
    /// appear, English stemming, `"…"` a phrase, `-word` leaves out, `by:`
    /// and `updated:` filter, and `space:` is `project:` under another name.
    /// `space` is the picker's `(source id, space key)`; a `space:` the reader
    /// typed wins over it, as typed text wins over a chip in the launcher. A
    /// `type:` naming another kind admits nothing.
    ///
    /// `None` for a query with neither words nor a filter, which the Docs
    /// pane answers with its tree.
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a query past the launcher's length,
    /// [`SearchError::Db`] if the statement fails.
    pub async fn page_search(
        &self,
        raw: &str,
        space: Option<(&str, &str)>,
        limit: u32,
    ) -> Result<Option<PageSearch>, SearchError> {
        const PAGE: &str = "page";
        let started = Instant::now();
        let query = validate(SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit,
            filters: SearchFilters::default(),
        })?;
        let vocab = self.vocabulary().await?;
        let mut parsed = query::parse(&query.raw, &vocab);
        under::report_unknown(&self.pool, &mut parsed, &[]).await?;
        let mut filters = query::merge(&parsed, &query.filters);
        filters.now = self.now;
        let text = (!parsed.query.text.trim().is_empty()).then_some(parsed.query.text.as_str());
        if text.is_none() && filters.is_empty() {
            return Ok(None);
        }
        let answer = |hits: Vec<SearchHit>, total: u32| PageSearch {
            total,
            hits,
            needles: query::needles(&parsed.query.text),
            unknown_tokens: parsed.query.unknown_tokens.clone(),
            took_ms: took_ms(started),
        };
        if !filters.kinds.is_empty() && !filters.kinds.iter().any(|k| k == PAGE) {
            return Ok(Some(answer(Vec::new(), 0)));
        }
        filters.kinds = vec![PAGE.to_owned()];
        let typed_space = filters
            .fields
            .iter()
            .any(|f| f.key == query::FieldKey::Project && !f.negated);
        if let Some((source, key)) = space
            && !typed_space
        {
            if filters.sources.is_empty() {
                filters.sources = vec![source.to_owned()];
            }
            filters.fields.push(query::FieldFilter {
                key: query::FieldKey::Project,
                negated: false,
                values: vec![key.to_owned()],
                within_days: None,
                me: Vec::new(),
            });
        }
        let stored = corpus::stored(&self.pool).await?;
        let Some(stored) = self.read_for_authors(stored, &filters).await? else {
            return Ok(Some(answer(Vec::new(), 0)));
        };
        let whole = || {
            sql::search_sql(
                &[stored.mirror],
                text,
                parsed.prefix_last_term,
                &filters,
                query.limit,
                query.limit,
            )
        };
        // **One typed character is answered by the pages' names** once every
        // item has its stored characters (the workers pass, 2026-11-16;
        // Fable's ruling): the pages a name of which holds a word beginning
        // with it, those that begin with it first, then the newest, all of
        // them counted ([`sql::page_letter_sql`]). A character no page's
        // name holds is asked of the bodies as before, so *no pages* is
        // never said of one a body holds; and so is every character until
        // the names are whole.
        let named = match text {
            Some(typed)
                if stored.names && parsed.prefix_last_term && typed.chars().count() == 1 =>
            {
                match sql::page_letter_sql(
                    &[stored.mirror],
                    typed,
                    &filters,
                    query.limit,
                    query.limit,
                ) {
                    Some(built) => sql::fetch_named::<RawHit>(&self.pool, built).await?,
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        // A key typed with a space or none, read as the key ([`typed_key`]):
        // the pages that name it, asked beside the words and first.
        let keyed = text.and_then(|typed| vocab.projects.read(typed));
        let keyed_answer = async {
            let Some(keyed) = keyed.as_deref() else {
                return Ok::<Option<Vec<RawHit>>, sqlx::Error>(None);
            };
            let built = sql::search_sql(
                &[stored.mirror],
                Some(keyed),
                parsed.prefix_last_term,
                &filters,
                query.limit,
                query.limit,
            );
            self.rows_of(built, Some(keyed)).await.map(Some)
        };
        let words = async {
            if named.is_empty() {
                self.rows_of(whole(), text).await
            } else {
                Ok(named)
            }
        };
        // On the heap, as in [`Self::search_as`] (the ux21 Windows pass).
        let (rows, keyed_rows) = tokio::join!(Box::pin(words), Box::pin(keyed_answer));
        let mut rows = rows?;
        let keyed_rows = keyed_rows?.filter(|keyed| keyed.iter().any(RawHit::is_hit));
        // The pages' names by the picker and the mirror's words, as the
        // launcher reads them (the fuzzy-search decisions, D12 step 3): a
        // word nobody wrote asked again where the text found nothing, the
        // longer words a written one is part of beside it, and the pages
        // whose names hold what was typed, kept to pages and the space asked
        // for. A searcher with no picker answers as before.
        let mut needles = query::needles(&parsed.query.text);
        if let (Some(picker), Some(typed)) = (&self.picker, text) {
            let reading = if picker.holds_words() {
                picker.reading(typed, parsed.prefix_last_term)
            } else {
                picker::WordReading::default()
            };
            let mut needles_of = |asked: &str| {
                for needle in query::needles(asked) {
                    if !needles.contains(&needle) {
                        needles.push(needle);
                    }
                }
            };
            if rows.is_empty()
                && keyed_rows.is_none()
                && let Some(corrected) = reading.corrected.as_deref()
            {
                let built = sql::search_sql(
                    &[stored.mirror],
                    Some(corrected),
                    parsed.prefix_last_term,
                    &filters,
                    query.limit,
                    query.limit,
                );
                rows = self.rows_of(built, Some(corrected)).await?;
                needles_of(corrected);
            }
            let reads = picker::Typed::read(typed).filter(|read| read.letters() >= 2);
            let names = async {
                if reads.is_none() || !picker.holds_names() {
                    return Ok::<Vec<RawHit>, SearchError>(Vec::new());
                }
                self.picked_rows(typed, &filters, query.limit).await
            };
            let parts = async {
                match reading.parts.as_deref() {
                    Some(parts) => {
                        let built = sql::search_sql(
                            &[stored.mirror],
                            Some(parts),
                            false,
                            &filters,
                            query.limit,
                            query.limit,
                        );
                        Ok::<Vec<RawHit>, SearchError>(self.rows_of(built, Some(parts)).await?)
                    }
                    None => Ok(Vec::new()),
                }
            };
            // On the heap, as in [`Self::search_as`] (the ux21 Windows pass).
            let (picked, parted) = tokio::join!(Box::pin(names), Box::pin(parts));
            if let Some(read) = &reads {
                rows = group::with_names(
                    rows,
                    picked?,
                    &|title| read.names(title),
                    query.limit,
                    query.limit,
                );
            }
            let parted = parted?;
            if !parted.is_empty() {
                if let Some(asked) = reading.parts.as_deref() {
                    needles_of(asked);
                }
                rows = group::filled(rows, parted, query.limit, query.limit);
            }
            if let Some(read) = &reads {
                group::mark(&mut rows, read);
            }
        }
        if let (Some(keyed), Some(answer)) = (keyed.as_deref(), keyed_rows) {
            for needle in query::needles(keyed) {
                if !needles.contains(&needle) {
                    needles.push(needle);
                }
            }
            rows = group::keyed_first(answer, rows, query.limit, query.limit);
        }
        let group = group::group(rows, &vocab.kinds)
            .into_iter()
            .find(|g| g.kind == PAGE);
        Ok(Some(match group {
            Some(group) => PageSearch {
                needles,
                ..answer(group.hits, group.total)
            },
            None => PageSearch {
                needles,
                ..answer(Vec::new(), 0)
            },
        }))
    }

    /// What each stored text reads as today (#812): how many rows of `kind`
    /// [`matching_ids`](Self::matching_ids) would admit, or the part the
    /// grammar could not read. A ticket view's count in the views pane.
    ///
    /// One vocabulary for all of them, then one statement counting every
    /// readable text ([`sql::ids_counts_sql`], #1654). A
    /// text with neither words nor a filter counts every live row of `kind`,
    /// which is what its board draws. Nothing is rewritten: the text is read,
    /// never stored back.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if a statement fails. A text the grammar refuses is
    /// a [`Reading::Unreadable`], never an error.
    pub async fn readings(&self, raws: &[&str], kind: &str) -> Result<Vec<Reading>, SearchError> {
        let vocab = self.vocabulary().await?;
        let mut out: Vec<Option<Reading>> = Vec::with_capacity(raws.len());
        // The readable texts that still need a count: (slot in `out`, words, filters).
        let mut pending: Vec<(usize, Vec<query::WordAlternative>, query::EffectiveFilters)> =
            Vec::new();
        // **A text is counted once** however many views hold it (the workers
        // pass, 2026-11-16): the same text reads the same, and each count is
        // a read of every live row of `kind` the text admits. Björn's nine
        // views held one text between them, and the statement counted his
        // 23,176 tickets nine times. Each later view of a text is pointed at
        // the slot of its first.
        let mut first_of: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut same_as: Vec<(usize, usize)> = Vec::new();
        for raw in raws {
            if let Some(first) = first_of.get(raw) {
                same_as.push((out.len(), *first));
                out.push(None);
                continue;
            }
            first_of.insert(*raw, out.len());
            if let Err(error) = validate(SearchQuery {
                titles: false,
                raw: (*raw).to_owned(),
                limit: 1,
                filters: SearchFilters::default(),
            }) {
                out.push(Some(Reading::Unreadable(match error {
                    SearchError::Invalid(message) => message,
                    other => other.to_string(),
                })));
                continue;
            }
            let parsed = query::parse(raw, &vocab);
            if !parsed.query.unknown_tokens.is_empty() {
                out.push(Some(Reading::Unreadable(
                    parsed.query.unknown_tokens.join(" "),
                )));
                continue;
            }
            let mut filters = query::merge(&parsed, &SearchFilters::default());
            filters.now = self.now;
            if !filters.kinds.is_empty() && !filters.kinds.iter().any(|k| k == kind) {
                out.push(Some(Reading::Count(0)));
                continue;
            }
            filters.kinds = vec![kind.to_owned()];
            let words = typed_key::alternatives(&parsed.query.text, &vocab.projects);
            pending.push((out.len(), words, filters));
            out.push(None);
        }
        // One statement for every readable text, not a scan awaited per view.
        let queries: Vec<(&[query::WordAlternative], &query::EffectiveFilters)> = pending
            .iter()
            .map(|(_, words, filters)| (words.as_slice(), filters))
            .collect();
        if let Some(built) = sql::ids_counts_sql(&queries) {
            let rows: Vec<(i64, i64)> = sql::query_as_with(built).fetch_all(&self.pool).await?;
            for (position, count) in rows {
                if let Some((slot, ..)) = usize::try_from(position)
                    .ok()
                    .and_then(|position| pending.get(position))
                {
                    out[*slot] = Some(Reading::Count(u64::try_from(count).unwrap_or(0)));
                }
            }
        }
        for (slot, first) in same_as {
            out[slot] = out[first].clone();
        }
        Ok(out
            .into_iter()
            .map(|reading| reading.unwrap_or(Reading::Count(0)))
            .collect())
    }

    /// What an empty box answers with: the favourites, then the newest items.
    ///
    /// Spec §4's board. Deliberately not a search: a query with no text and no
    /// filter would scan the whole mirror to return nothing, and the read here
    /// is index-backed instead. No lists since #2423: a saved list is found
    /// behind `#l`, and the built-in ones are gone.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the read fails.
    pub async fn launcher_board(&self) -> Result<LauncherBoard, SearchError> {
        // The newest rows' path line reads the declarations (#596).
        let vocab = self.vocabulary().await?;
        Ok(LauncherBoard {
            favourites: favourites::list(&self.pool, &vocab).await?,
            recent: home::recent(&self.pool, home::RECENT_LIMIT, &vocab.declarations).await?,
        })
    }

    /// Every favourite, in the order they were favourited (#2428): what the
    /// board draws above the recent items. See [`favourites::list`].
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if a read fails.
    pub async fn favourites(&self) -> Result<Vec<EntityRow>, SearchError> {
        let vocab = self.vocabulary().await?;
        favourites::list(&self.pool, &vocab).await
    }

    /// Favourite an entity or a saved list, last in the block (#2428).
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownList`] for a list nobody saved,
    /// [`SearchError::Db`] if the write fails.
    pub async fn add_favourite(&self, target: &FavouriteTarget) -> Result<(), SearchError> {
        favourites::add(&self.pool, target).await
    }

    /// Unfavourite an entity or a saved list (#2428); not a favourite is no
    /// error.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the delete fails.
    pub async fn remove_favourite(&self, target: &FavouriteTarget) -> Result<(), SearchError> {
        favourites::remove(&self.pool, target).await
    }

    /// The values the query box suggests after `kind:`, `source:` and
    /// `under:` (#601) -- only values that exist right now; see
    /// [`FilterSuggestions`].
    ///
    /// Four round trips: the vocabulary every query loads, the kinds with
    /// rows, the parents, and the enabled sources with rows. The parents are
    /// the newest [`PARENT_SUGGESTIONS`] whose name starts with `under`,
    /// ignoring case, and simply the newest for an empty one (#761).
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if any read fails.
    pub async fn filter_suggestions(&self, under: &str) -> Result<FilterSuggestions, SearchError> {
        let vocab = self.vocabulary().await?;
        suggest::read(&self.pool, &vocab, under, self.notes_shown).await
    }

    /// The parents half of [`Searcher::filter_suggestions`] and nothing else
    /// (#768): `kinds` and `sources` come back empty, unread.
    ///
    /// What the box asks on each keystroke of an `under:` value after the
    /// opening's first read, which already holds the kinds and the sources.
    /// One round trip, and no vocabulary.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the read fails.
    pub async fn filter_parent_suggestions(
        &self,
        under: &str,
    ) -> Result<FilterSuggestions, SearchError> {
        Ok(FilterSuggestions {
            kinds: Vec::new(),
            sources: Vec::new(),
            parents: suggest::parents(&self.pool, under).await?,
            fields: Vec::new(),
        })
    }

    /// The parents [`Searcher::filter_parent_suggestions`] offers, read by
    /// the whole statement however many parent rows there are: what the
    /// newest rows' shortcut has to answer the same as.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the read fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn whole_parent_suggestions(
        &self,
        under: &str,
    ) -> Result<Vec<ParentSuggestion>, SearchError> {
        suggest::whole_parents(&self.pool, under).await
    }

    /// The ticket keys' values [`Searcher::filter_suggestions`] offers, as
    /// `(key, value, detail)` rows, read from what the database stores and
    /// then by the walk of every sampled payload the statement made before:
    /// the two a test holds equal.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if a read fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn field_suggestion_rows_both_ways(
        &self,
    ) -> Result<(Vec<suggest::FieldRow>, Vec<suggest::FieldRow>), SearchError> {
        let vocab = self.vocabulary().await?;
        suggest::field_rows_both_ways(&self.pool, &vocab).await
    }

    /// The plan the board's recency read runs under.
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the plan cannot be read.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn explain_recent(&self) -> Result<String, SearchError> {
        home::explain_recent(&self.pool, home::RECENT_LIMIT).await
    }

    /// Every list a reader saved (#506), in the order they were saved, each
    /// with its text, or the reason it needs attention.
    ///
    /// The vocabulary, then [`saved::summaries`]: neither asks the mirror what
    /// a list holds (#3110). Not on the `⌘K` path since #2423: the board draws
    /// no lists, and `#l` finds them through [`Self::search`].
    ///
    /// # Errors
    ///
    /// [`SearchError::Db`] if the summary cannot be read.
    pub async fn smart_lists(&self) -> Result<Vec<SmartListSummary>, SearchError> {
        let vocab = self.vocabulary().await?;
        saved::summaries(&self.pool, &vocab).await
    }

    /// Save the launcher's current query as a smart list (story 56).
    ///
    /// Answers with the row as [`Self::smart_lists`] reads it, so a caller that
    /// has just saved one holds its id without reading them all.
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a blank name, for a query today's grammar
    /// cannot run, and when [`saved::MAX_SAVED_LISTS`] are already saved;
    /// [`SearchError::Db`] if the row cannot be written.
    pub async fn save_list(&self, label: &str, raw: &str) -> Result<SmartListSummary, SearchError> {
        let vocab = self.vocabulary().await?;
        let created = saved::create(&self.pool, &vocab, label, raw).await?;
        Ok(saved::summary(created, &vocab))
    }

    /// Give a saved list a different name (story 58). The id does not move.
    ///
    /// # Errors
    ///
    /// [`SearchError::Invalid`] for a blank name,
    /// [`SearchError::UnknownList`] if nobody saved a list by that id,
    /// [`SearchError::Db`] if the write fails.
    pub async fn rename_list(&self, id: &str, label: &str) -> Result<(), SearchError> {
        saved::rename(&self.pool, id, label).await.map(|_| ())
    }

    /// Forget a saved list (story 58).
    ///
    /// # Errors
    ///
    /// [`SearchError::UnknownList`] if nobody saved a list by that id,
    /// [`SearchError::Db`] if the delete fails.
    pub async fn delete_list(&self, id: &str) -> Result<(), SearchError> {
        saved::delete(&self.pool, id).await
    }
}

/// What the names say of a word's first characters
/// ([`Searcher::rows_by_name`]).
enum Named {
    /// The answer: the rows the names give, which under *Titles* may be none.
    Rows(Vec<RawHit>),
    /// The names of two or three characters, and few of them: under
    /// *Everything* the text is still to ask, for the room they leave.
    Few(Vec<RawHit>),
    /// No name holds the characters, and under *Everything* the bodies are
    /// still to ask.
    NoName,
    /// Not a word's first characters, or asked with what the stored
    /// characters do not hold: the words' ranking answers, as before.
    NotAsked,
}

/// What [`Searcher::named_and_filed`] read: the rows, what the files found of
/// each repository, and the repositories only the files' text found.
#[derive(Default)]
struct PickedRows {
    rows: Vec<RawHit>,
    found: HashMap<String, group::InFiles>,
    text_only: HashSet<String>,
}

/// One adapter's declarations as `sync.parent_declaration` stores them: its
/// payload paths, and `"searchable": false` on the entry of each kind in
/// `unsearchable` (#3050, migration `0116`), which the triggers that write
/// the search index read. A kind that declares no path gets an entry of its
/// own. A searchable kind's entry says nothing, so the declarations of an
/// adapter whose every kind is found are stored as before.
fn stored_declaration(
    paths: &[knobas_core::payload::KindPaths],
    unsearchable: &[String],
) -> serde_json::Value {
    let mut entries = match serde_json::to_value(paths) {
        Ok(serde_json::Value::Array(entries)) => entries,
        _ => Vec::new(),
    };
    for kind in unsearchable {
        let at = entries
            .iter()
            .position(|entry| entry.get("kind").and_then(serde_json::Value::as_str) == Some(kind));
        let at = at.unwrap_or_else(|| {
            entries.push(serde_json::json!({ "kind": kind }));
            entries.len() - 1
        });
        if let Some(entry) = entries[at].as_object_mut() {
            entry.insert("searchable".to_owned(), serde_json::Value::Bool(false));
        }
    }
    serde_json::Value::Array(entries)
}

/// Whether `text` is a word's first characters as the stored ones hold them
/// (`sync.item_initial`): one character, or two or three that are all
/// letters and digits. A longer word is ranked, and so are two or three
/// characters the parser would read as more than one word (`c#`, `a-b`,
/// `-pa`): their lexemes are not what was typed.
fn named_by_its_start(text: &str) -> bool {
    match text.chars().count() {
        1 => true,
        2 | 3 => text.chars().all(char::is_alphanumeric),
        _ => false,
    }
}

/// What a query admits of one kind ([`Searcher::admits_in`]).
#[derive(Debug)]
pub enum Admits {
    /// A query with neither words nor a filter: it narrows nothing.
    Every,
    /// One that admits none of the kind, a `type:` naming another among
    /// them.
    Nothing,
    /// The rows of the kind the [`Narrowing`] keeps.
    Some(Box<Narrowing>),
}

/// A query as the rows of one kind it keeps: the words and keys of
/// [`Searcher::matching_ids`], parsed and not yet asked of the mirror.
///
/// Asked for the ids ([`Self::ids`]), or put in a ticket board's own scan:
/// it is a [`knobas_core::mini_board::CardsNarrowing`], which reads the board's
/// card rows with the query's predicates beside the board's
/// ([`sql::board_sql`]).
#[derive(Debug)]
pub struct Narrowing {
    alternatives: Vec<query::WordAlternative>,
    filters: query::EffectiveFilters,
}

impl Narrowing {
    /// Every live id the narrowing keeps: [`sql::ids_sql`]'s.
    ///
    /// # Errors
    ///
    /// [`sqlx::Error`] if the statement fails.
    pub async fn ids(&self, pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
        let built = sql::ids_sql(&self.alternatives, &self.filters);
        let ids: Vec<(String,)> = sql::query_as_with(built).fetch_all(pool).await?;
        Ok(ids.into_iter().map(|(id,)| id).collect())
    }

    /// Whether a board bound to `declarations` takes the narrowing in its
    /// own scan ([`sql::board_sql`]): they are the declarations the query
    /// was parsed with. Under any others the narrowing reads its ids first.
    #[must_use]
    pub fn in_scan_under(&self, declarations: &knobas_core::payload::Declarations) -> bool {
        self.declared_as(&declarations.as_param().0)
    }

    fn declared_as(&self, declared: &serde_json::Value) -> bool {
        self.filters.declarations.as_param().0 == *declared
    }
}

impl knobas_core::mini_board::CardsNarrowing for Narrowing {
    /// The board's card rows for the tickets the query keeps.
    ///
    /// In the board's own scan where the board binds the declarations the
    /// query was parsed with, which is every board the app reads: both come
    /// from the registry's descriptors and the configured sources. A board
    /// bound to other declarations reads the ids first and its statement
    /// over them, the two statements a filter always was: the query's words
    /// and keys read a stored card and stored fields under *its*
    /// declarations, and in the board's scan they would read the board's.
    async fn rows(
        &self,
        pool: &PgPool,
        statement: knobas_core::mini_board::CardsStatement,
        binds: knobas_core::mini_board::CardsBinds<'_>,
    ) -> Result<Vec<knobas_core::mini_board::CardRow>, sqlx::Error> {
        if self.declared_as(&binds.declared.0) {
            let built = sql::board_sql(statement, binds, &self.alternatives, &self.filters);
            return sql::query_as_with(built).fetch_all(pool).await;
        }
        let mut ids = self.ids(pool).await?;
        if let Some(members) = binds.members {
            let members: std::collections::HashSet<&str> =
                members.iter().map(String::as_str).collect();
            ids.retain(|id| members.contains(id.as_str()));
        }
        let query = sqlx::query_as(statement.whole)
            .persistent(false)
            .bind(&ids)
            .bind(binds.sources)
            .bind(binds.project)
            .bind(binds.declared)
            .bind(binds.per_column)
            .bind(binds.lanes)
            .bind(binds.lanes_first);
        // `$8` only where the statement reads a page (`CardsStatement::paged`).
        if statement.paged {
            query.bind(binds.page).fetch_all(pool).await
        } else {
            query.fetch_all(pool).await
        }
    }
}

/// A saved list whose text today's grammar refuses says so (#2423): its
/// state is the refusal, in the warning tone, so the row is coloured by it and
/// the launcher refuses to apply it with the reason. Read here and not in the
/// corpus's SQL because the grammar is this crate's Rust ([`saved::check`]),
/// and a list hit's path line is the text it checks.
fn flag_lists_needing_attention(groups: &mut [ResultGroup], vocab: &Vocabulary) {
    for group in groups.iter_mut().filter(|group| group.kind == "list") {
        for hit in &mut group.hits {
            let Some(text) = hit.row.path.as_deref() else {
                continue;
            };
            if let Err(refusal) = saved::check(text, vocab) {
                hit.row.state = Some(knobas_core::payload::StateChip {
                    text: refusal.description(),
                    tone: Some(knobas_core::tone::Tone::Warn),
                });
            }
        }
    }
}

/// Bound one query, or refuse it.
///
/// The limit is **clamped**, the rest is **refused**. That split is on
/// purpose: a limit outside the range is a caller asking for a bigger page
/// than the launcher draws, and answering with a smaller one is what it meant;
/// a 600-character box or a chip naming forty sources is not a query anybody
/// typed, and quietly truncating it would answer a question nobody asked.
pub(crate) fn validate(mut query: SearchQuery) -> Result<SearchQuery, SearchError> {
    let chars = query.raw.chars().count();
    if chars > MAX_RAW_CHARS {
        return Err(SearchError::Invalid(format!(
            "query is {chars} characters; the launcher accepts {MAX_RAW_CHARS}"
        )));
    }
    for (dimension, values) in [
        ("sources", &query.filters.sources),
        ("kinds", &query.filters.kinds),
        ("authors", &query.filters.authors),
    ] {
        if values.len() > MAX_FILTER_VALUES {
            return Err(SearchError::Invalid(format!(
                "{dimension} filter names {} values; at most {MAX_FILTER_VALUES} are accepted",
                values.len()
            )));
        }
    }
    query.limit = query.limit.clamp(1, MAX_LIMIT);
    Ok(query)
}

/// Whether this prefix names a corpus the launcher does not answer from yet.
///
/// `t `, `>` and `?` are not corpus searches at all -- worklogs, the command
/// palette and help. Every one of them is still **parsed and echoed**, so the
/// launcher greys the prefix out with a reason instead of showing tickets for
/// `t `.
///
/// **`asset:` left this list with #436** and is the second prefix to do so.
/// The rows had existed since #428 ([`corpus::ASSET`], and [`corpus::ROUTE`]
/// since #432), so a *plain* query already answered with them; what was
/// missing was the launcher's own estate hit -- the monogram, the path from
/// the root, and the action chain -- and a prefix that promised the estate and
/// answered with nothing was the honest state until that landed. It has, so
/// removing the variant here is the whole of what turns the prefix on: the
/// parser already claimed it and already set `kinds = ["asset"]`.
/// Interfaces §2.4's *"the parser must simply return no `asset:` results
/// rather than pretending"* is discharged rather than broken -- there is
/// nothing left to pretend about.
///
/// `note:` was in this list until #46 and left it the same way, for the same
/// reason.
pub(crate) fn empty_corpus(prefix: Option<Prefix>) -> bool {
    matches!(prefix, Some(Prefix::Time | Prefix::Action | Prefix::Help))
}

/// A response that understood the query and found nothing.
///
/// No coverage, and it is not an omission: both callers are queries that never
/// reached a corpus at all -- an empty box, or a prefix that is not a corpus
/// search (`t `, `>`, `?`). Reporting "and Buildserver has no authors" for one
/// of those would explain the wrong absence. `asset: @jonas` is no longer one
/// of them (#436): it reaches the corpora like any other query and is reported
/// on like any other -- which is what "coverage reports assets like any other
/// kind" means.
fn empty(interpreted: ParsedQuery, started: Instant) -> SearchResponse {
    SearchResponse {
        interpreted,
        groups: Vec::new(),
        total: 0,
        coverage: Vec::new(),
        order: AnswerOrder::Whole,
        took_ms: took_ms(started),
    }
}

fn took_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

pub(crate) fn saturating_u32(value: i64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(raw: &str) -> SearchQuery {
        SearchQuery {
            titles: false,
            raw: raw.to_owned(),
            limit: 30,
            filters: SearchFilters::default(),
        }
    }

    #[test]
    fn a_pasted_document_is_refused_rather_than_truncated() {
        let long = query(&"x".repeat(MAX_RAW_CHARS + 1));
        assert!(matches!(validate(long), Err(SearchError::Invalid(_))));
        // Exactly at the cap is a query, not a paste.
        assert!(validate(query(&"x".repeat(MAX_RAW_CHARS))).is_ok());
        // Counted in characters, so a non-Latin query is not cut short.
        assert!(validate(query(&"ß".repeat(MAX_RAW_CHARS))).is_ok());
    }
}
