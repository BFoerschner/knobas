//! Search and the launcher -- stream E (interfaces §2.4).
//!
//! Its `State<'_, Lifecycle>` is not an accident and is not stream D being
//! tidy: carry-over §10.6(a). `AppState` exists only once PostgreSQL is up,
//! and a `#[tauri::command]` resolves every argument *before* its body runs,
//! so a command declaring `State<'_, AppState>` is rejected by Tauri itself
//! during bring-up with the bare string `"state not managed"` -- no code for
//! the frontend to branch on. `Lifecycle` is managed at build time and is
//! always there; `lifecycle.pool()?` is the single place `not_ready` comes
//! from.
//!
//! # Why every command has an `_inner`
//!
//! A `#[tauri::command]` cannot be called without a window, and a
//! `tauri::State` cannot be built by hand -- so a command whose body is the
//! only place a behaviour lives is a behaviour no test can reach. Each command
//! here is therefore two lines (resolve the pool, call the inner function) and
//! everything worth asserting is in the `_inner`, which takes a `&PgPool` and
//! the lifecycle's `&dyn AdapterRegistry` (#1322) and is exercised by
//! `tests/it/search_ipc.rs`. `demo_load_inner` set the pattern.

use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;
use tauri::State;

use crate::{IpcError, IpcErrorCode, Lifecycle};

/// What an empty launcher box shows (interfaces §2.4).
///
/// **The one DTO in this stream that composes two streams' data**, which is
/// why it lives in the command module rather than in `knobas-search`:
/// `recent` is the search crate's [`LauncherBoard`],
/// `sources` is stream F's [`CredentialHealth`], and `pending_writes` counts
/// stream G's write queue. `knobas-search` takes a `PgPool` and deliberately
/// depends on none of those crates.
///
/// No lists since #2423 (spec #2419): a saved list is a `list` hit behind
/// `#l`, and the built-in ones are gone.
///
/// [`LauncherBoard`]: knobas_search::LauncherBoard
/// [`CredentialHealth`]: knobas_sync::CredentialHealth
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct LauncherHome {
    /// `knobas_search::EntityRow`, a *different Rust struct* from
    /// `knobas_core::entity_list::EntityRow` with the same eight fields on
    /// the wire. The shell has one type for both, the room's, which is the
    /// truth about the JSON; `the_two_entity_rows_are_one_wire_shape` fails
    /// if the two ever stop agreeing.
    #[ts(as = "Vec<knobas_core::entity_list::EntityRow>")]
    pub recent: Vec<knobas_search::EntityRow>,
    /// What the reader favourited (#2428, spec #2419 stories 39 and 40),
    /// in the order they were favourited, drawn above `recent` under one
    /// heading: an entity as `recent` draws one, a saved list as its `list`
    /// hit (kind and source `list`, its text as `path`, the refusal as
    /// `state`). The rows of [`favourites`].
    #[ts(as = "Vec<knobas_core::entity_list::EntityRow>")]
    pub favourites: Vec<knobas_search::EntityRow>,
    /// Stream F's credential health, read straight from `knobas.source_config`
    /// -- **not** a second copy of the type (interfaces §2.2, open question
    /// **E-Q5**, resolved: `knobas_sync::CredentialHealth` has merged, so the
    /// planned field-identical stand-in is not needed).
    pub sources: Vec<knobas_sync::CredentialHealth>,
    /// What the launcher's footer counts in *"mirror · N pending writes"*:
    /// the writes knobas still owes a source and will send on its own.
    ///
    /// [`QueueCounts::pending`] alone, never the sum of the three open states.
    /// A pending write asks the user for patience; a held or refused one asks
    /// for a *decision*, and the status bar's badge is where those are put
    /// (`QueueCounts`: "3 waiting" may never absorb a held write). Folding
    /// them in would let this number fall to zero with nothing sent.
    ///
    /// [`QueueCounts::pending`]: knobas_core::write_queue::QueueCounts::pending
    pub pending_writes: u32,
    /// Whether *Show notes and quick capture* is on (#1036, R-13a.6): the one
    /// read of `capture.notes_shown` the board's own searcher already made.
    /// The launcher drops its `note:` syntax row and Help entry while this is
    /// `false`, because typing the prefix then finds nothing.
    pub notes_shown: bool,
}

/// A search failure, as something the frontend can branch on (ruling P1).
///
/// The whole mapping, in one place, because it is the only decision this
/// module makes: a malformed query is the caller's fault (`invalid`), a
/// saved list nobody saved is `not_found` (a rename or a delete of one already
/// gone), and a database failure is
/// `internal`, because nothing downstream can do anything about it.
impl From<knobas_search::SearchError> for IpcError {
    fn from(error: knobas_search::SearchError) -> Self {
        match error {
            knobas_search::SearchError::Invalid(_) => Self::invalid(error),
            knobas_search::SearchError::UnknownList(_) => Self::not_found(error),
            knobas_search::SearchError::Db(_) => Self::internal(error),
        }
    }
}

/// Answer one launcher query.
///
/// The **backend** parses the raw box text (ruling P2): the prefix, alias and
/// `key:value` grammar of §4 is one grammar, and the same parser serves M4's
/// saved searches. The response echoes its interpretation so the UI can render
/// the chips it inferred.
///
/// `query.raw` is user text in the `websearch_to_tsquery` dialect and is bound
/// as a parameter all the way down; it is never interpolated into SQL. Every
/// `Segment.text` in the result is an excerpt of **raw source text** -- render
/// it as text, never as markup.
///
/// # Errors
///
/// `invalid` for a query outside the engine's bounds, `not_ready` before the
/// database is up, `internal` for anything else.
#[tauri::command]
pub async fn search(
    lifecycle: State<'_, Lifecycle>,
    query: knobas_search::SearchQuery,
) -> Result<knobas_search::SearchResponse, IpcError> {
    search_picked(
        &lifecycle.pool()?,
        lifecycle.registry(),
        lifecycle.picker(),
        &lifecycle.files(),
        query,
    )
    .await
}

/// The files of `repository` that `raw`'s words find (the everything-search
/// decisions, 2026-11-20, D11): what the pane lists under the file the
/// answer carried, asked once the selection rests on a repository the files
/// found. `raw` is the box's text, parsed as `search` parses it.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn search_files(
    lifecycle: State<'_, Lifecycle>,
    repository: String,
    raw: String,
) -> Result<knobas_search::FilesInRepo, IpcError> {
    let pool = lifecycle.pool()?;
    Ok(searcher(&pool, lifecycle.registry())
        .await?
        .with_files(lifecycle.files())
        .files_in_repo(&repository, &raw)
        .await?)
}

/// Settings › Search (the everything-search decisions, 2026-11-20, D13):
/// what *Everything* matches beyond names and keys, and how much of the
/// mirror each box covers.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn search_settings(
    lifecycle: State<'_, Lifecycle>,
) -> Result<crate::search_settings::SearchSettings, IpcError> {
    settings_page(&lifecycle, &lifecycle.pool()?).await
}

/// Settings › Search as it now stands, over the adapters installed: what
/// each of the page's commands answers.
async fn settings_page(
    lifecycle: &Lifecycle,
    pool: &PgPool,
) -> Result<crate::search_settings::SearchSettings, IpcError> {
    crate::search_settings::settings(pool, &lifecycle.registry().descriptors()).await
}

/// Store what *Everything* matches, and answer the page as it now stands:
/// the next key matches what was set. Nothing kept changes.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if the write or a read
/// fails.
#[tauri::command]
pub async fn set_search_everything(
    lifecycle: State<'_, Lifecycle>,
    matches: knobas_search::EverythingMatches,
) -> Result<crate::search_settings::SearchSettings, IpcError> {
    let pool = lifecycle.pool()?;
    crate::search_settings::set_everything(&pool, matches).await?;
    settings_page(&lifecycle, &pool).await
}

/// Store *Keep at most* (the everything-search decisions, D13), `mb` of file
/// text kept on this computer, `0` for *None*, and answer the page.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if the write or a read
/// fails.
#[tauri::command]
pub async fn set_search_files_kept(
    lifecycle: State<'_, Lifecycle>,
    mb: u32,
) -> Result<crate::search_settings::SearchSettings, IpcError> {
    let pool = lifecycle.pool()?;
    crate::search_settings::set_files_kept(&pool, mb).await?;
    settings_page(&lifecycle, &pool).await
}

/// *Read every repository again* (D13): every repository's files are read
/// whole by the next files pass. Answers the page.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if the write or a read
/// fails.
#[tauri::command]
pub async fn reread_files(
    lifecycle: State<'_, Lifecycle>,
) -> Result<crate::search_settings::SearchSettings, IpcError> {
    let pool = lifecycle.pool()?;
    crate::search_settings::reread_files(&pool).await?;
    settings_page(&lifecycle, &pool).await
}

/// What the launcher shows before anything is typed: the newest items, and
/// the health of every configured source.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if either read fails.
#[tauri::command]
pub async fn launcher_home(lifecycle: State<'_, Lifecycle>) -> Result<LauncherHome, IpcError> {
    launcher_home_inner(&lifecycle.pool()?, lifecycle.registry()).await
}

/// Every saved list, with its text or the reason it needs attention.
///
/// Settings reads it to know whether there is any list to share; the launcher
/// finds lists through `search` (`#l`, #2423).
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if the summary fails.
#[tauri::command]
pub async fn smart_lists(
    lifecycle: State<'_, Lifecycle>,
) -> Result<Vec<knobas_search::SmartListSummary>, IpcError> {
    smart_lists_inner(&lifecycle.pool()?, lifecycle.registry()).await
}

/// Save the launcher's current query as a smart list (#506, story 56).
///
/// `label` is the list's name; `query` is the **raw box text**, which is
/// the whole of §4's grammar -- the prefix, the chips and the terms are all in
/// it, and the backend is what parses it (ruling P2). Answers with the list it
/// made.
///
/// # Errors
///
/// `invalid` for a blank name, for a query the grammar cannot run and when the
/// cap is reached, `not_ready` before the database is up, `internal` if the
/// write fails.
#[tauri::command]
pub async fn create_smart_list(
    lifecycle: State<'_, Lifecycle>,
    label: String,
    query: String,
) -> Result<knobas_search::SmartListSummary, IpcError> {
    create_smart_list_inner(&lifecycle.pool()?, lifecycle.registry(), &label, &query).await
}

/// Rename a saved smart list (#506, story 58).
///
/// # Errors
///
/// `invalid` for a blank name, `not_found` if nobody saved a list by that id,
/// `not_ready` before the database is up, `internal` if the write fails.
#[tauri::command]
pub async fn rename_smart_list(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    label: String,
) -> Result<(), IpcError> {
    rename_smart_list_inner(&lifecycle.pool()?, lifecycle.registry(), &id, &label).await
}

/// Forget a saved smart list (#506, story 58).
///
/// # Errors
///
/// `not_found` if nobody saved a list by that id, `not_ready` before the
/// database is up, `internal` if the delete fails.
#[tauri::command]
pub async fn delete_smart_list(
    lifecycle: State<'_, Lifecycle>,
    id: String,
) -> Result<(), IpcError> {
    delete_smart_list_inner(&lifecycle.pool()?, lifecycle.registry(), &id).await
}

/// Every favourite (#2428), in the order they were favourited: the block
/// the empty box draws above the recent items, which `launcher_home` also
/// carries.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn favourites(
    lifecycle: State<'_, Lifecycle>,
) -> Result<Vec<knobas_search::EntityRow>, IpcError> {
    favourites_inner(&lifecycle.pool()?, lifecycle.registry()).await
}

/// Favourite an entity or a saved list (#2428, story 39), last in the block;
/// favouriting one twice leaves it in its place.
///
/// # Errors
///
/// `not_found` for a saved list nobody saved, `not_ready` before the database
/// is up, `internal` if the write fails.
#[tauri::command]
pub async fn add_favourite(
    lifecycle: State<'_, Lifecycle>,
    target: knobas_search::FavouriteTarget,
) -> Result<(), IpcError> {
    add_favourite_inner(&lifecycle.pool()?, lifecycle.registry(), &target).await
}

/// Unfavourite an entity or a saved list (#2428); not a favourite is no
/// error.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if the delete fails.
#[tauri::command]
pub async fn remove_favourite(
    lifecycle: State<'_, Lifecycle>,
    target: knobas_search::FavouriteTarget,
) -> Result<(), IpcError> {
    remove_favourite_inner(&lifecycle.pool()?, lifecycle.registry(), &target).await
}

/// Every key bound (#2429, spec #2419 stories 43 to 47): the saved lists'
/// chords, each with the list's name and text, and the actions' chords per
/// kind. See [`knobas_search::keys`].
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn keys(lifecycle: State<'_, Lifecycle>) -> Result<knobas_search::Keys, IpcError> {
    keys_inner(&lifecycle.pool()?).await
}

/// Give a saved list a chord that opens it from anywhere (#2429, story 43),
/// or take its chord away with `chord: null`. A chord another list held moves
/// to this one.
///
/// # Errors
///
/// `invalid` for a chord that is none, `not_found` for a list nobody saved,
/// `not_ready` before the database is up, `internal` if the write fails.
#[tauri::command]
pub async fn bind_list_key(
    lifecycle: State<'_, Lifecycle>,
    list_id: String,
    chord: Option<String>,
) -> Result<(), IpcError> {
    bind_list_key_inner(&lifecycle.pool()?, &list_id, chord.as_deref()).await
}

/// Give an action a chord on one kind (#2429, stories 44 and 45), or take
/// it away with `chord: null`. `action_id` is the Tab sheet's stable id. A
/// chord another action of the kind held moves to this one.
///
/// # Errors
///
/// `invalid` for a chord that is none, `not_ready` before the database is
/// up, `internal` if the write fails.
#[tauri::command]
pub async fn bind_action_key(
    lifecycle: State<'_, Lifecycle>,
    kind: String,
    action_id: String,
    chord: Option<String>,
) -> Result<(), IpcError> {
    bind_action_key_inner(&lifecycle.pool()?, &kind, &action_id, chord.as_deref()).await
}

/// Every ticket view (#812, R-3.2, R-3.3), in list order, each with its count
/// or the part of its text today's grammar could not read. See
/// [`crate::ticket_views`].
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn ticket_views(
    lifecycle: State<'_, Lifecycle>,
) -> Result<Vec<crate::ticket_views::TicketViewRow>, IpcError> {
    crate::ticket_views::list(
        &lifecycle.pool()?,
        lifecycle.registry(),
        Some(lifecycle.picker()),
    )
    .await
}

/// Save a ticket view (#812): a new one, or over the view the draft names,
/// which also puts a deleted one back (*Undo*). The text is stored exactly as
/// sent. Answers the view as stored.
///
/// # Errors
///
/// `invalid` for a blank name or group, or a display word the Tickets screen
/// does not know; `not_ready` before the database is up; `internal` if the
/// write fails.
#[tauri::command]
pub async fn save_ticket_view(
    lifecycle: State<'_, Lifecycle>,
    view: crate::ticket_views::TicketViewDraft,
) -> Result<crate::ticket_views::TicketView, IpcError> {
    crate::ticket_views::save(&lifecycle.pool()?, view).await
}

/// Delete a ticket view (#812). *Undo* saves the view back.
///
/// # Errors
///
/// `not_found` if no view has that id, `not_ready` before the database is up,
/// `internal` if the delete fails.
#[tauri::command]
pub async fn delete_ticket_view(
    lifecycle: State<'_, Lifecycle>,
    id: String,
) -> Result<(), IpcError> {
    crate::ticket_views::delete(&lifecycle.pool()?, &id).await
}

/// *Hide from the list* (`hidden: true`) or *Show* a saved view, such as a Jira view (#878, #1245,
/// R-3.25); it keeps syncing either way.
///
/// # Errors
///
/// `not_found` if no view has that id, `invalid` for a view somebody made,
/// `not_ready` before the database is up, `internal` if the write fails.
#[tauri::command]
pub async fn hide_saved_view(
    lifecycle: State<'_, Lifecycle>,
    id: String,
    hidden: bool,
) -> Result<(), IpcError> {
    crate::ticket_views::hide(&lifecycle.pool()?, &id, hidden).await
}

/// *Make an editable copy* of a saved view (#1208): its query read into the
/// search grammar by its source, live. `None` for a source that translates
/// no query. See [`crate::ticket_views::translate`].
///
/// # Errors
///
/// `not_ready` before bring-up, and whatever
/// [`crate::ticket_views::translate`] refuses with.
#[tauri::command]
pub async fn translate_ticket_view<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
) -> Result<Option<knobas_source::query::Translation>, IpcError> {
    let state = crate::sources::state(&app)?;
    crate::ticket_views::translate(
        &state.pool,
        &state.secrets,
        &state.registry,
        &state.live,
        &id,
    )
    .await
}

/// A ticket view was opened: a saved view, such as a Jira view, stops saying
/// *new* (#878, #1245, R-3.20).
///
/// # Errors
///
/// `not_found` if no view has that id, `not_ready` before the database is
/// up, `internal` if the write fails.
#[tauri::command]
pub async fn open_saved_view(lifecycle: State<'_, Lifecycle>, id: String) -> Result<(), IpcError> {
    crate::ticket_views::open(&lifecycle.pool()?, &id).await
}

/// The values the query box suggests after `kind:`, `source:` and `under:`
/// (#601): the kinds with rows, the enabled sources, and the names the
/// mirror's and the estate's parents answer to, each with its kind. Only
/// values that exist right now.
///
/// `under` is the `under:` value being typed (#761): the parents are the
/// newest [`knobas_search::PARENT_SUGGESTIONS`] whose name starts with it,
/// ignoring case -- the newest outright when it is absent or empty. The box
/// reads the lists once per opening and asks again per keystroke of an
/// `under:` value, narrowing the last answer itself while the next is in
/// flight.
///
/// `parents_only` (#768), absent meaning false: read the parents and leave
/// `kinds` and `sources` empty. The box sets it on every read after the
/// opening's first, which already holds those two lists.
///
/// # Errors
///
/// `not_ready` before the database is up, `internal` if a read fails.
#[tauri::command]
pub async fn filter_suggestions(
    lifecycle: State<'_, Lifecycle>,
    under: Option<String>,
    parents_only: Option<bool>,
) -> Result<knobas_search::FilterSuggestions, IpcError> {
    filter_suggestions_inner(
        &lifecycle.pool()?,
        lifecycle.registry(),
        under.as_deref().unwrap_or(""),
        parents_only.unwrap_or(false),
    )
    .await
}

/// The launcher's engine, reading what `registry`'s adapters declare about
/// their payloads -- the parent `under:` scopes by among it (#595) -- and the
/// one place the app hands those declarations to the database too (#627).
///
/// **`registry` is the lifecycle's** (#1322), for the reason
/// `commands::entity`'s `declared_paths` gives: a declaration is a property
/// of the adapter kind, compiled in or installed, which the lifecycle holds
/// before the database is up, so the search has nothing to wait for and no
/// reason to answer `not_ready` until the scheduler is up.
///
/// **One function for both copies** (the deputy's ruling of 2026-10-12 on
/// #627): `Searcher::declaring` keeps the templates in memory for the path
/// line, coverage and the words of each kind (#2931), and writes the same list to `sync.parent_declaration`,
/// from which the database keeps `sync.item_parent` -- what `under:` reads.
/// Bring-up calls this before the first sync, and every command calls it
/// again, so the stored copy is always the running process's. A call that changes
/// nothing is one read and writes nothing.
///
/// # Errors
///
/// `internal` if the declarations cannot be written.
pub async fn searcher(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
) -> Result<knobas_search::Searcher, IpcError> {
    // **Notes leave the search while *Show notes and quick capture* is off**
    // (#940, R-13a.6, D10): the one primary-key read of `knobas.setting` that
    // every command's searcher makes, so the launcher, the lists and the
    // suggestions all agree. The notes stay in the database.
    // The same read says what *Everything* matches (Settings › Search, the
    // everything-search decisions, D13): one statement by the table's key.
    let (notes_shown, everything) = crate::search_settings::for_searcher(pool).await?;
    Ok(
        knobas_search::Searcher::declaring(pool.clone(), registry.descriptors())
            .await?
            .with_notes_shown(notes_shown)
            .with_everything(everything)
            .with_vouchers(VOUCHERS.clone())
            .planned_as_windows(knobas_db::embedded::plans_as_windows()),
    )
}

/// [`declare`] at bring-up, calling `progress` as it reads the items a
/// changed declaration owes again (#2980): the boot screen's bar.
///
/// # Errors
///
/// `internal` if the declarations cannot be written or an owed batch cannot
/// be read again.
pub async fn declare_rereading(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    progress: impl FnMut(knobas_search::Rereading),
) -> Result<(), IpcError> {
    knobas_search::Searcher::declaring_with(
        pool.clone(),
        registry.descriptors(),
        knobas_search::REREAD_BATCH,
        progress,
    )
    .await?;
    Ok(())
}

/// Store this process's declarations and build nothing else: [`searcher`]
/// for a command that wants the stored copy written (the census, `under:`,
/// the Docs spaces read it) and never searches, so it skips the
/// notes-visibility read the searcher makes (#1659).
///
/// # Errors
///
/// `internal` if the declarations cannot be written.
pub async fn declare(pool: &PgPool, registry: &dyn AdapterRegistry) -> Result<(), IpcError> {
    knobas_search::Searcher::declaring(pool.clone(), registry.descriptors()).await?;
    Ok(())
}

/// [`search`], against a pool and a registry.
///
/// # Errors
///
/// See [`search`].
pub async fn search_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    query: knobas_search::SearchQuery,
) -> Result<knobas_search::SearchResponse, IpcError> {
    Ok(searcher(pool, registry).await?.search(query).await?)
}

/// [`search_inner`] with the names `picker` holds joining the answer (the
/// fuzzy-search decisions, 2026-11-19): what the `search` command answers.
/// Dropping the `with_picker` call here is the launcher as it was.
///
/// # Errors
///
/// See [`search`].
pub async fn search_picked(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    picker: &knobas_search::picker::Picker,
    files: &knobas_files::FileIndex,
    query: knobas_search::SearchQuery,
) -> Result<knobas_search::SearchResponse, IpcError> {
    Ok(searcher(pool, registry)
        .await?
        .with_picker(picker.clone())
        // A repository found by its files under *Everything* (the
        // everything-search decisions, D8): an index that holds nothing
        // answers as before.
        .with_files(files.clone())
        .search(query)
        .await?)
}

/// [`launcher_home`], against a pool and a registry.
///
/// Three reads, deliberately not one: the board is `knobas-search`'s, the
/// health is stream F's and the queue depth is `knobas-core`'s, and no one of
/// those crates may learn about the others to save round trips that a local
/// socket answers in microseconds.
///
/// # Errors
///
/// See [`launcher_home`].
pub async fn launcher_home_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
) -> Result<LauncherHome, IpcError> {
    let board = searcher(pool, registry).await?.launcher_board().await?;
    let notes_shown = crate::capture::shown(pool).await?;
    Ok(LauncherHome {
        recent: board.recent,
        favourites: board.favourites,
        sources: knobas_sync::config::health_all(pool).await?,
        // Pending only -- see the field's own doc for why the other two open
        // states stay with `write_queue_counts`. `count(*)` is an `i64` and
        // the field is a `u32`: saturating, because a queue deep enough to
        // overflow one is a footer nobody is reading a number off any more.
        pending_writes: u32::try_from(knobas_core::write_queue::counts(pool).await?.pending)
            .unwrap_or(u32::MAX),
        notes_shown,
    })
}

/// [`filter_suggestions`], against a pool and a registry.
///
/// # Errors
///
/// See [`filter_suggestions`].
pub async fn filter_suggestions_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    under: &str,
    parents_only: bool,
) -> Result<knobas_search::FilterSuggestions, IpcError> {
    let searcher = searcher(pool, registry).await?;
    Ok(if parents_only {
        searcher.filter_parent_suggestions(under).await?
    } else {
        searcher.filter_suggestions(under).await?
    })
}

/// [`smart_lists`], against a pool and a registry.
///
/// # Errors
///
/// See [`smart_lists`].
pub async fn smart_lists_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
) -> Result<Vec<knobas_search::SmartListSummary>, IpcError> {
    Ok(searcher(pool, registry).await?.smart_lists().await?)
}

/// [`create_smart_list`], against a pool and a registry.
///
/// # Errors
///
/// See [`create_smart_list`].
pub async fn create_smart_list_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    label: &str,
    query: &str,
) -> Result<knobas_search::SmartListSummary, IpcError> {
    Ok(searcher(pool, registry)
        .await?
        .save_list(label, query)
        .await?)
}

/// [`rename_smart_list`], against a pool and a registry.
///
/// # Errors
///
/// See [`rename_smart_list`].
pub async fn rename_smart_list_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    id: &str,
    label: &str,
) -> Result<(), IpcError> {
    Ok(searcher(pool, registry)
        .await?
        .rename_list(id, label)
        .await?)
}

/// [`delete_smart_list`], against a pool and a registry.
///
/// # Errors
///
/// See [`delete_smart_list`].
pub async fn delete_smart_list_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    id: &str,
) -> Result<(), IpcError> {
    Ok(searcher(pool, registry).await?.delete_list(id).await?)
}

/// [`favourites`], against a pool and a registry.
///
/// # Errors
///
/// See [`favourites`].
pub async fn favourites_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
) -> Result<Vec<knobas_search::EntityRow>, IpcError> {
    Ok(searcher(pool, registry).await?.favourites().await?)
}

/// [`add_favourite`], against a pool and a registry.
///
/// # Errors
///
/// See [`add_favourite`].
pub async fn add_favourite_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    target: &knobas_search::FavouriteTarget,
) -> Result<(), IpcError> {
    Ok(searcher(pool, registry)
        .await?
        .add_favourite(target)
        .await?)
}

/// [`remove_favourite`], against a pool and a registry.
///
/// # Errors
///
/// See [`remove_favourite`].
pub async fn remove_favourite_inner(
    pool: &PgPool,
    registry: &dyn AdapterRegistry,
    target: &knobas_search::FavouriteTarget,
) -> Result<(), IpcError> {
    Ok(searcher(pool, registry)
        .await?
        .remove_favourite(target)
        .await?)
}

/// [`keys`], against a pool.
///
/// # Errors
///
/// See [`keys`].
pub async fn keys_inner(pool: &PgPool) -> Result<knobas_search::Keys, IpcError> {
    Ok(knobas_search::keys::read(pool).await?)
}

/// [`bind_list_key`], against a pool.
///
/// # Errors
///
/// See [`bind_list_key`].
pub async fn bind_list_key_inner(
    pool: &PgPool,
    list_id: &str,
    chord: Option<&str>,
) -> Result<(), IpcError> {
    Ok(knobas_search::keys::bind_list(pool, list_id, chord).await?)
}

/// [`bind_action_key`], against a pool.
///
/// # Errors
///
/// See [`bind_action_key`].
pub async fn bind_action_key_inner(
    pool: &PgPool,
    kind: &str,
    action_id: &str,
    chord: Option<&str>,
) -> Result<(), IpcError> {
    Ok(knobas_search::keys::bind_action(pool, kind, action_id, chord).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `LauncherHome.recent` and a room's rows are **one** TypeScript type over
    /// **two** Rust structs, so the two have to keep agreeing.
    ///
    /// `knobas_search::EntityRow` (stream E's, the search corpus) and
    /// `knobas_core::entity_list::EntityRow` (stream D's, a room line) were
    /// declared independently and serialize identically. The generated
    /// `LauncherHome` types `recent` with the room's declaration
    /// (`#[ts(as = ...)]`, #1329) rather than a second one, which is only
    /// honest while that holds -- and neither struct is declared from the
    /// other, so nothing but this notices the day one of them gains a field.
    ///
    /// **`path` is carried with a value, not left `None`** (#284). Both
    /// structs would serialize `None` to `"path": null` and the two objects
    /// would still be equal, so a `None` fixture would pass while one of the
    /// two had the field spelled differently or missing behind a
    /// `skip_serializing_if`. A value on both sides is what makes the
    /// comparison say something about the field this test was extended for.
    #[test]
    fn the_two_entity_rows_are_one_wire_shape() {
        let at = "2026-12-01T12:00:00Z"
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap();
        let path = Some("Engineering \u{203a} Payments".to_owned());
        // #666: a value, for `path`'s reason below.
        let state = Some(knobas_core::payload::StateChip {
            text: "FAILURE".to_owned(),
            tone: Some(knobas_core::tone::Tone::Err),
        });
        // #2452: a value, for `path`'s reason; it is skipped when absent.
        let cell = Some("Payments".to_owned());
        let search = serde_json::to_value(knobas_search::EntityRow {
            entity_id: "jira:PAY-231".to_owned(),
            kind: "ticket".to_owned(),
            source_id: "jira".to_owned(),
            title: "Retry failed SEPA payouts".to_owned(),
            updated_at: Some(at),
            synced_at: at,
            path: path.clone(),
            state: state.clone(),
            cell: cell.clone(),
        })
        .expect("serializes");
        let room = serde_json::to_value(knobas_core::entity_list::EntityRow {
            entity_id: "jira:PAY-231".to_owned(),
            kind: "ticket".to_owned(),
            source_id: "jira".to_owned(),
            title: "Retry failed SEPA payouts".to_owned(),
            updated_at: Some(at),
            synced_at: at,
            path,
            state,
            cell,
        })
        .expect("serializes");

        assert_eq!(
            search, room,
            "the two EntityRow structs no longer share a wire shape, so \
             `LauncherHome::recent` must stop borrowing the room's TypeScript type"
        );
        assert_eq!(
            search["path"], "Engineering \u{203a} Payments",
            "the ratified §10.8 field is on the wire under its own name"
        );
        assert_eq!(
            search["state"],
            serde_json::json!({ "text": "FAILURE", "tone": "err" }),
            "#666's field is on the wire under its own name, its tone lowercase"
        );
    }

    /// A search failure arrives as a code the frontend can branch on.
    ///
    /// The database arm is covered against a real closed pool in
    /// `tests/it/search_ipc.rs`; this pins the two that a caller can provoke, and
    /// pins them here because the `From` impl is the only decision this module
    /// makes.
    #[test]
    fn search_failures_keep_their_kind() {
        assert_eq!(
            IpcError::from(knobas_search::SearchError::Invalid("too long".into())).code,
            IpcErrorCode::Invalid
        );
        assert_eq!(
            IpcError::from(knobas_search::SearchError::UnknownList("nope".into())).code,
            IpcErrorCode::NotFound
        );
        assert_eq!(
            IpcError::from(knobas_search::SearchError::Db(sqlx::Error::PoolClosed)).code,
            IpcErrorCode::Internal
        );
    }
}

/// One row of a list a page holds, as [`fuzzy_rank`] ranks it: its index in
/// the list sent, whether it is held by its letters in order rather than in
/// one piece, and its matched letters as pairs of start and end in UTF-16
/// code units of the text sent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "search.ts")]
pub struct FuzzyRanked {
    pub index: u32,
    pub loose: bool,
    pub marks: Vec<u32>,
}

/// Most texts one [`fuzzy_rank`] reads: more repositories or spaces than an
/// installation holds, and about 30 kB a key at a thousand.
const MOST_RANKED: usize = 20_000;

/// A list a page holds, ranked by what was typed (the fuzzy-search
/// decisions, 2026-11-19, D12): the launcher's rules for names
/// (`knobas_search::picker::rank`), best first, with one difference: one to
/// three typed letters keep a row that holds them anywhere, as the page
/// filters always have. Code's repository filter and Docs' spaces filter
/// send the texts they hold and draw the rows in this order. Nothing for a
/// text the picker reads as nothing (`or`, left-out words only), and nothing
/// past [`MOST_RANKED`] texts or the launcher's length of typed text.
#[tauri::command]
#[must_use]
pub fn fuzzy_rank(text: String, haystacks: Vec<String>) -> Vec<FuzzyRanked> {
    if haystacks.len() > MOST_RANKED || text.chars().count() > 512 {
        return Vec::new();
    }
    knobas_search::picker::rank(&text, &haystacks)
        .into_iter()
        .map(|ranked| FuzzyRanked {
            index: ranked.index,
            loose: ranked.loose,
            marks: ranked.marks,
        })
        .collect()
}

/// The lists pages hold for ranking ([`fuzzy_hold`]), at most
/// [`knobas_search::picker::HeldLists::BOUND`] (32), in the app process for as
/// long as it runs.
static HELD: std::sync::LazyLock<std::sync::Mutex<knobas_search::picker::HeldLists>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

/// The live items that spare a source from being read whole on each `author:`
/// search ([`knobas_search::Vouchers`], #3118), in the app process for as long as
/// it runs: every command makes a searcher of its own ([`searcher`]).
static VOUCHERS: std::sync::LazyLock<knobas_search::Vouchers> =
    std::sync::LazyLock::new(knobas_search::Vouchers::default);

/// Holds a page's list for ranking (ux31, the API explorer's filter): its
/// texts are sent once, at open, and each key then sends only what was
/// typed ([`fuzzy_rank_held`]). Nothing past [`MOST_RANKED`] texts is held.
#[tauri::command]
pub fn fuzzy_hold(id: String, haystacks: Vec<String>) -> Result<(), IpcError> {
    if haystacks.len() > MOST_RANKED {
        return Err(IpcError::new(
            IpcErrorCode::Invalid,
            format!(
                "A list of {} texts is more than the {MOST_RANKED} knobas ranks.",
                haystacks.len()
            ),
        ));
    }
    HELD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .hold(id, haystacks);
    Ok(())
}

/// A held list ranked by `text`, as [`fuzzy_rank`] ranks the same texts.
/// `not_found` where the list is not held (dropped past the bound): the page
/// holds it again and asks again.
#[tauri::command]
pub fn fuzzy_rank_held(id: String, text: String) -> Result<Vec<FuzzyRanked>, IpcError> {
    if text.chars().count() > 512 {
        return Ok(Vec::new());
    }
    let ranked = knobas_search::picker::rank_held(&HELD, &id, &text)
        .ok_or_else(|| IpcError::new(IpcErrorCode::NotFound, format!("No list {id} is held.")))?;
    Ok(ranked
        .into_iter()
        .map(|ranked| FuzzyRanked {
            index: ranked.index,
            loose: ranked.loose,
            marks: ranked.marks,
        })
        .collect())
}

/// Drops a held list, when its page closes.
#[tauri::command]
pub fn fuzzy_drop(id: String) {
    HELD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .drop_list(&id);
}

#[cfg(test)]
mod fuzzy_rank_tests {
    use super::fuzzy_rank;

    #[test]
    fn a_list_is_ranked_by_the_pickers_rules() {
        let list = vec![
            "acme/auth-proxy".to_owned(),
            "acme/ADProxy".to_owned(),
            "acme/routing".to_owned(),
        ];
        let ranked = fuzzy_rank("proxy".to_owned(), list.clone());
        assert_eq!(ranked.iter().map(|r| r.index).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(ranked[1].marks, [7, 12]);
        // One letter, anywhere, as the page filters had it.
        assert_eq!(fuzzy_rank("u".to_owned(), list.clone()).len(), 2);
        assert!(fuzzy_rank("or".to_owned(), list).is_empty());
    }
}
