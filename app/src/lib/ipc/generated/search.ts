// Generated from the Rust types by ts-rs; do not edit. Regenerate with `cargo test -p knobas-app --lib ipc_mirror` (crates/knobas-app/src/ipc_mirror.rs).
import type { EntityRow, StateChip } from "./entity";
import type { CredentialHealth } from "./sources";

/**
 * An action's chord on one kind: the action is the Tab sheet's row with
 * that stable id (`launcher/sheet.ts`).
 */
export type ActionKey = { kind: string, chord: string, action_id: string, };

/**
 * How the rows of an answer were chosen among those that match.
 *
 * - `whole`: every match was read and ordered. A browse, and an answer that
 *   holds nothing, too.
 * - `names`: one to three typed letters, answered by the names a word of which
 *   begins with them: the names that begin with them first, then the newest.
 * - `newest`: more rows match than are ranked whole (2,000), so what the words
 *   name comes first, then each kind's newest. Better matches can be missing.
 *
 * Read off the way the search took, so a filter that comes to be answered
 * another way says so with no change here. It is the answer to the words as
 * typed, or as corrected where nobody wrote them. Rows of a word's longer forms
 * and of a typed key that join those don't say, and do where the words found
 * none. The picker's and the files' never do.
 */
export type AnswerOrder = "whole" | "names" | "newest";

/**
 * [`CARD_FIELDS`]: what a card can show (R-3.16).
 */
export type CardField = "type" | "signals" | "comments" | "assignee" | "epic" | "labels";

/**
 * **What *Everything* matches** beyond names and keys, a box each in
 * Settings › Search (the everything-search decisions, 2026-11-20, D13).
 * *Titles* matches names and keys whatever this says. A box filters what
 * the next key matches and changes nothing kept: everything stays synced
 * and indexed. A field left out on the wire is `true`, so every box starts
 * on and a later box reads as on from an older setting.
 */
export type EverythingMatches = { 
/**
 * A ticket's description and comments.
 */
ticket_text: boolean, 
/**
 * A pull request's description and comments.
 */
pr_text: boolean, 
/**
 * A Docs page's text and comments.
 */
page_text: boolean, 
/**
 * The end of each pipeline's last finished run's log.
 */
build_logs: boolean, 
/**
 * The names of a repository's files.
 */
file_names: boolean, 
/**
 * The text of a repository's files.
 */
file_text: boolean, };

/**
 * One place the words appear in a hit's text (#2431).
 */
export type Excerpt = { 
/**
 * Where in the row it sits, as the reader finds it there: a page's
 * section heading, `Heading` for that heading's own words,
 * `Comment by <name>`, a run log's `Log line <n>`, `Description` for a
 * ticket's or a pull request's own text (the everything-search
 * decisions, 2026-11-20, D10). `None` for text the index keeps no place
 * for (a page's lead, a note's text), for a comment's author line, whose
 * text says `Comment by <name>` itself (#2481), and for a page link's
 * line, whose text says `Links to <title> in <space>` itself (#2491).
 */
place: string | null, 
/**
 * The text around the words, the words flagged (raw source text, as
 * [`Segment`] says).
 */
segments: Array<Segment>, 
/**
 * The file it quotes, for a repository found by its files (the
 * everything-search decisions, 2026-11-20, D10): `place` is then
 * `<path>:<line>`, or the path where its name found it, and `segments`
 * the line or the path, the matched letters flagged.
 *
 * Added to a frozen type (§10.8): optional on the wire and left out when
 * absent.
 */
file?: FileAt, };

/**
 * What a favourite names: an entity (`knobas.entity.id`) or a saved list
 * (`knobas.smart_list.id`, the `list` hit's `entity_id`).
 *
 * On the wire `{ "entity": "<id>" }` or `{ "list": "<id>" }`.
 */
export type FavouriteTarget = { "entity": string } | { "list": string };

/**
 * One value a ticket key can take (#811).
 */
export type FieldSuggestion = { 
/**
 * The key as the grammar spells it, without the colon: `status`.
 */
key: string, 
/**
 * What the box completes the key with: `In Review`, `PAY`, `@me`.
 */
value: string, 
/**
 * What is drawn beside it: a project's name, `you` for `@me`, or empty.
 */
detail: string, };

/**
 * The file an excerpt quotes (D10, D11): its path in the repository, and
 * where its text holds the words, the line and the lines around it. A file
 * found by its name alone has no line.
 */
export type FileAt = { path: string, 
/**
 * The line's number, from 1.
 */
line: number | null, 
/**
 * The line before it, or empty.
 */
before: string, 
/**
 * The line after it, or empty.
 */
after: string, };

/**
 * How many of a repository's files hold the words (D10).
 */
export type FilesFound = { 
/**
 * Files whose text holds them.
 */
by_text: number, 
/**
 * Files whose path holds them.
 */
by_name: number, 
/**
 * The branch they are read on, the repository's default: what the pane
 * names (D11). Empty where it is not known.
 */
branch: string, };

/**
 * What the pane draws of the repository it shows (D11, `search_files`):
 * the first files the words find, each an excerpt as the answer's first is,
 * and how many there are.
 */
export type FilesInRepo = { 
/**
 * Up to eight: those the path found first, then the shortest path.
 */
files: Array<Excerpt>, by_text: number, by_name: number, 
/**
 * More files than `files` hold the words.
 */
more: boolean, 
/**
 * The branch, as [`FilesFound::branch`].
 */
branch: string, };

/**
 * The progress the pass reports at each repository's end, as `code:files`
 * carries it.
 */
export type FilesProgress = { source_id: string, 
/**
 * Repositories of the source whose files stand at their head.
 */
done: number, 
/**
 * Repositories of the source still owed a read.
 */
owed: number, 
/**
 * The file text kept, over every source, in bytes.
 */
text_bytes: number, };

/**
 * Whether a source's corpus can answer a filter at all.
 *
 * **These two are the whole of issue #141**: collapsing them is the defect
 * this type exists to remove. An `author:` query that comes back empty is
 * *honest* for an [`Answered`](FilterAnswer::Answered) source and
 * *unanswerable* for a [`NoValues`](FilterAnswer::NoValues) one, and nothing
 * on the wire said which until now.
 *
 * There is deliberately **no third variant** for a source that contributed no
 * rows to the query at all. Such a source is left out of
 * [`FilterCoverage::sources`] instead: whatever it is missing from the
 * results, the filter is not the reason, and a verdict on it would explain the
 * wrong absence.
 *
 * - `answered`: the source's corpus carries values this dimension matches
 *   on, so an empty result for it means nobody matched -- for `author:`,
 *   *nobody by that name*.
 * - `no_values`: the source put rows in this query's corpus and **not one of
 *   them** carries such a value -- *this source cannot be asked*. Measured on
 *   the corpus, not declared about the source: this is why issue #141 was
 *   ruled onto the response rather than onto the descriptor.
 *
 * Documented here and not on each variant for [`FilterDimension`]'s reason.
 */
export type FilterAnswer = "answered" | "no_values";

/**
 * What each source in a query's scope could do with **one** filter dimension.
 *
 * One entry per *reported* dimension, and a dimension is reported only when
 * the query actually filtered on it. Issue #141 scopes the behaviour to
 * [`FilterDimension::Author`]; the list shape is what makes a second dimension
 * an addition rather than a reshape.
 */
export type FilterCoverage = { dimension: FilterDimension, 
/**
 * Every source that put rows in this query's corpus, **ordered by id** --
 * the vocabulary's own order, which is the order the sources list shows.
 *
 * A configured source the query's `source:` or kind scope left with
 * nothing is **not** here, and that is not an omission: it contributed no
 * corpus, so this dimension is not why it is absent from the results.
 * Neither is a **disabled** source — the report's scope is the
 * vocabulary's, which reads enabled sources only. Since migration
 * `0012`, `sync.live_item` reads enabled sources only too, so a disabled
 * source's rows match nothing, and this report does not verdict it.
 */
sources: Array<SourceAnswer>, };

/**
 * A filter dimension whose coverage is reported.
 *
 * Deliberately an enum rather than a bare string: the wire vocabulary is
 * closed, so a UI that branches on it cannot be handed a word nobody defined.
 * Two variants since #595; a further dimension appends one (#141's entry in
 * §10.8).
 *
 * - `author` (since #141): `@jonas`, `author:jonas`, an author chip, or
 *   `@me` -- everything that ends up in the one `author = any(...)`
 *   predicate.
 * - `under` (ADR-0018, #595): `under:<name>`. Answered by a source some live
 *   item of which names a parent (measured on the corpus since #642); a
 *   source whose corpus names none -- an Uptime Kuma, whose metrics have no
 *   grouping, or a classic Jira with no Epic Link field configured -- has
 *   nothing the filter can match, and an empty `under:` there is not an
 *   empty repo. The second dimension #141's list shape was built for: an
 *   entry and a variant, nothing existing moved.
 *
 * The variants are documented here and not on each variant because the
 * generated TypeScript (`app/src/lib/ipc/generated/search.ts`) carries a
 * type's and a field's doc but not a variant's (#1325).
 */
export type FilterDimension = "author" | "under";

/**
 * The values the query box suggests after `kind:`, `source:` and `under:`
 * (#601, spec #591 stories 27-30).
 *
 * **Only values that exist right now**, so a picked suggestion never leads
 * to an empty result or an unknown token: the kinds the corpus has live rows
 * of, the enabled sources that have a live row, and the parents the
 * mirror and the estate declare. The kinds and sources are read once per
 * launcher opening and narrowed by the box; the parents are asked again per
 * keystroke of an `under:` value, by prefix (#761) and alone (#768).
 * Free-text keys (`author:`, `updated:`) get no suggestions and have no list
 * here.
 */
export type FilterSuggestions = { 
/**
 * Every kind with at least one row in the launcher's corpora, by id.
 */
kinds: Array<KindSuggestion>, 
/**
 * Every enabled source with at least one live row, ordered by id -- the
 * sources `source:` resolves that lead somewhere (#614).
 */
sources: Array<SourceSuggestion>, 
/**
 * The newest [`crate::PARENT_SUGGESTIONS`] names a parent answers to that
 * start with the prefix asked for, ignoring case, each with the parent's
 * kind, newest first (#761). A parent with two names (a Gitea repo's
 * `owner/name` and `name`) is listed once per name that has the prefix.
 */
parents: Array<ParentSuggestion>, 
/**
 * The values the ticket keys can take (#811): for each of `project:`,
 * `status:`, `issuetype:`, `priority:`, `assignee:` and `label:` the
 * most used [`crate::FIELD_SUGGESTIONS`] values the live mirror holds,
 * in the source's spelling; `assignee:`'s `@me` first; `sprint:`'s
 * `current` while a ticket is in an active sprint; `assigned:`'s
 * `today` and `week`. Read with the kinds and the sources, once per
 * opening, and empty from a parents-only read.
 */
fields: Array<FieldSuggestion>, };

/**
 * One row of a list a page holds, as [`fuzzy_rank`] ranks it: its index in
 * the list sent, whether it is held by its letters in order rather than in
 * one piece, and its matched letters as pairs of start and end in UTF-16
 * code units of the text sent.
 */
export type FuzzyRanked = { index: number, loose: boolean, marks: Array<number>, };

/**
 * A source and the kinds its adapter keeps out of search (#3050, #3051):
 * their items are mirrored and opened as any other, and never found.
 */
export type KeptOut = { 
/**
 * The source's display name.
 */
source: string, 
/**
 * The kinds' plural labels, in the adapter's order.
 */
kinds: Array<string>, };

/**
 * Every key bound: the lists' by chord, the actions' by kind then chord.
 */
export type Keys = { lists: Array<ListKey>, actions: Array<ActionKey>, };

/**
 * One kind `kind:` can name.
 */
export type KindSuggestion = { 
/**
 * The kind id, which is what the box completes `kind:` with.
 */
kind: string, 
/**
 * The catalog's label for it, which is what a result group says.
 */
label: string, };

/**
 * What an empty launcher box shows (interfaces §2.4).
 *
 * **The one DTO in this stream that composes two streams' data**, which is
 * why it lives in the command module rather than in `knobas-search`:
 * `recent` is the search crate's [`LauncherBoard`],
 * `sources` is stream F's [`CredentialHealth`], and `pending_writes` counts
 * stream G's write queue. `knobas-search` takes a `PgPool` and deliberately
 * depends on none of those crates.
 *
 * No lists since #2423 (spec #2419): a saved list is a `list` hit behind
 * `#l`, and the built-in ones are gone.
 *
 * [`LauncherBoard`]: knobas_search::LauncherBoard
 * [`CredentialHealth`]: knobas_sync::CredentialHealth
 */
export type LauncherHome = { 
/**
 * `knobas_search::EntityRow`, a *different Rust struct* from
 * `knobas_core::entity_list::EntityRow` with the same eight fields on
 * the wire. The shell has one type for both, the room's, which is the
 * truth about the JSON; `the_two_entity_rows_are_one_wire_shape` fails
 * if the two ever stop agreeing.
 */
recent: Array<EntityRow>, 
/**
 * What the reader favourited (#2428, spec #2419 stories 39 and 40),
 * in the order they were favourited, drawn above `recent` under one
 * heading: an entity as `recent` draws one, a saved list as its `list`
 * hit (kind and source `list`, its text as `path`, the refusal as
 * `state`). The rows of [`favourites`].
 */
favourites: Array<EntityRow>, 
/**
 * Stream F's credential health, read straight from `knobas.source_config`
 * -- **not** a second copy of the type (interfaces §2.2, open question
 * **E-Q5**, resolved: `knobas_sync::CredentialHealth` has merged, so the
 * planned field-identical stand-in is not needed).
 */
sources: Array<CredentialHealth>, 
/**
 * What the launcher's footer counts in *"mirror · N pending writes"*:
 * the writes knobas still owes a source and will send on its own.
 *
 * [`QueueCounts::pending`] alone, never the sum of the three open states.
 * A pending write asks the user for patience; a held or refused one asks
 * for a *decision*, and the status bar's badge is where those are put
 * (`QueueCounts`: "3 waiting" may never absorb a held write). Folding
 * them in would let this number fall to zero with nothing sent.
 *
 * [`QueueCounts::pending`]: knobas_core::write_queue::QueueCounts::pending
 */
pending_writes: number, 
/**
 * Whether *Show notes and quick capture* is on (#1036, R-13a.6): the one
 * read of `capture.notes_shown` the board's own searcher already made.
 * The launcher drops its `note:` syntax row and Help entry while this is
 * `false`, because typing the prefix then finds nothing.
 */
notes_shown: boolean, };

/**
 * One part of the source's query knobas left out, as the source spells it,
 * and why.
 */
export type LeftOut = { 
/**
 * The part, as the source's query spells it.
 */
clause: string, 
/**
 * Why knobas cannot test it, in the reader's words.
 */
reason: string, };

/**
 * [`LIST_COLUMNS`]: the list's columns (R-3.16); `key` is always one.
 */
export type ListColumn = "key" | "summary" | "status" | "priority" | "signals" | "assignee" | "updated" | "epic" | "labels";

/**
 * A saved list's chord, with what opening it needs: the list's name and its
 * text as saved.
 */
export type ListKey = { list_id: string, chord: string, label: string, text: string, };

/**
 * The list's header sort (R-3.6).
 */
export type ListSort = { column: ViewSortColumn, direction: "ascending" | "descending", };

/**
 * One name `under:` can scope by (ADR-0018).
 */
export type ParentSuggestion = { 
/**
 * The name the parent answers to, as its source spells it.
 */
name: string, 
/**
 * The parent's kind, so `payout-service · repo` and a same-named page can
 * be told apart. For a parent outside the mirror it is the kind its
 * children declare, which is why `ParentPath` carries one (#594).
 */
kind: string, };

/**
 * What the backend made of the raw text -- echoed back so the UI renders the
 * chips it inferred rather than guessing at the same grammar twice.
 */
export type ParsedQuery = { 
/**
 * The search terms with the grammar stripped out.
 */
text: string, prefix: Prefix | null, filters: SearchFilters, 
/**
 * `key:value` pairs the parser did not recognise, so the UI can say so
 * instead of silently ignoring them.
 */
unknown_tokens: Array<string>, 
/**
 * Typed `under:`, `kind:` and `type:` tokens that explain an empty answer: the
 * launcher leaves out the kind named, or everything beneath the name
 * (#2488, [`crate::frames`]). Not unknown, because the grammar and the
 * mirror both know them. Empty unless the launcher's answer is.
 */
left_out_tokens: Array<string>, 
/**
 * The text with a ticket key typed with a space or no separator read as
 * the key (`pay 123` as `PAY-123`, [`crate::typed_key`]), whose answer
 * leads: the launcher then lists the tickets first, as it does for a
 * key typed with its `-`. Added to a frozen type (§10.8): optional on
 * the wire and left out when nothing was read.
 */
keyed?: string, };

/**
 * The launcher's prefixes (§4): `>` `@` `t ` `note:` `asset:` `?`, and
 * `source:` for [`Prefix::Source`].
 *
 * `#` is no prefix since spec #2419 (#2420): `#t`, `#rl` and the other filter
 * letters are kind filters, which claim none, as `kind:` claims none; the
 * `ticket` variant went with the bare-key lookup it named. `/` for a source
 * went too, and `source:` is what claims `source` now. `list:` went with
 * #2423: a saved list is found behind `#l` and applied by its own text.
 */
export type Prefix = "action" | "person" | "source" | "time" | "note" | "asset" | "help";

/**
 * One condition: a key, *is* or *is not*, and values any of which it means.
 */
export type QueryCondition = { 
/**
 * The key it tests.
 */
key: QueryKey, 
/**
 * *Is not*: `-key:value` in the grammar.
 */
negated: boolean, 
/**
 * The values, any of which it means, as the grammar reads them.
 */
values: Array<string>, };

/**
 * A key of the search grammar a condition tests, as the grammar spells it
 * (`under:PAY-12`, `label:on-call`), #1208.
 *
 * - `project`: `project:PAY`.
 * - `status`: `status:Done`.
 * - `issuetype`: `issuetype:Bug`.
 * - `priority`: `priority:High`.
 * - `assignee`: `assignee:me` or an account.
 * - `under`: the tickets under an epic or parent.
 * - `label`: `label:on-call`.
 * - `sprint`: `current` is the active sprint.
 * - `has`: a knobas signal (`has:review`).
 * - `updated`: a window, `7d` or `2w`.
 * - `assigned`: assigned to me within a window.
 *
 * The keys are documented here and not on each variant because the
 * generated TypeScript (`app/src/lib/ipc/generated/search.ts`) carries a
 * type's and a field's doc but not a variant's (#1325).
 */
export type QueryKey = "project" | "status" | "issuetype" | "priority" | "assignee" | "under" | "label" | "sprint" | "has" | "updated" | "assigned";

/**
 * A saved view's query as knobas can test it, read into the search grammar
 * by its own source (#1208): the conditions, in the query's order, how many
 * of the query's parts they keep, and the parts left out.
 */
export type QueryTranslation = { 
/**
 * What a copy tests, in the query's order.
 */
conditions: Array<QueryCondition>, 
/**
 * How many of the query's parts the conditions keep: a part, not a
 * condition, since two parts may read into one condition.
 */
kept: number, 
/**
 * The parts it leaves out, in the query's order.
 */
left_out: Array<LeftOut>, };

/**
 * Results of one entity kind, with the display metadata the launcher renders
 * from (§3a: never a hardcoded kind list).
 */
export type ResultGroup = { kind: string, label: string, plural: string, monogram: string, 
/**
 * Matches of this kind, before `limit` was applied. For one, two or
 * three typed characters that names answer, and for a query more than
 * 2,000 rows hold, at most the rows a kind may contribute: see
 * [`SearchResponse::total`].
 */
total: number, hits: Array<SearchHit>, };

/**
 * What a ticket system says about one of its saved views (#877, #1273,
 * `sync.saved_view`): enough for the views pane and *View settings* to say
 * where it comes from.
 */
export type SavedViewSource = { 
/**
 * `board` or `filter`.
 */
kind: "board" | "filter", 
/**
 * The ticket system it comes from, as its group names it (`Jira`, #2032):
 * the kind's declared `system_name`, else the adapter's name, by
 * `knobas_sync::saved_views::declared`; the source's display name when its
 * adapter is not compiled in or declares no saved views. What the shell's
 * words about the view name: *Open in Jira*, *Jira decides which tickets*.
 */
system: string, 
/**
 * The board's type in the source's own word (Jira's `scrum`, `kanban`
 * or `simple`), read at the kind's declared `board_type`; `None` for a
 * filter or a kind that declares none.
 */
board_type: string | null, 
/**
 * The saved view's query in the source's own language, as the source
 * holds it (Jira's JQL); empty when its record carries none. Read from
 * `sync.saved_view.source_query`, which the projection fills from the
 * path the kind declares (`KindPaths::source_query`, #2050).
 */
source_query: string, 
/**
 * A Kanban board's sub-filter, read at the declared `sub_query`, or `None`.
 */
sub_query: string | null, 
/**
 * A Scrum board's active sprint, `{"id", "name", "end_date"}`, read at the
 * declared `sprint`, or `None`.
 */
sprint: { id: number, name: string, end_date: string | null, } | null, 
/**
 * When the last sync read it (RFC 3339).
 */
last_read: string, 
/**
 * Where the source shows it, or `None`.
 */
web_url: string | null, 
/**
 * *Hide from the list* (#878, R-3.25): it keeps syncing, and the views
 * pane draws it as one line at the bottom with *Show*.
 */
hidden: boolean, 
/**
 * Turned up after its source's first sync and not opened yet (#878,
 * R-3.20).
 */
new: boolean, 
/**
 * The tickets the source put on it that knobas does not have, per project the
 * source does not sync, most first (#879, R-3.23): the Tickets warn line
 * and *Boards and filters*' "and 9 in WEB, not synced" (#878, R-13a.2).
 * A missing ticket of a project the source syncs is a sync still to come.
 */
unsynced: Array<UnsyncedTickets>, 
/**
 * The key of the source's config that lists the projects it syncs, as
 * its adapter's saved views declare it (#2686, Jira's `projects`): the
 * list *Sync WEB too* adds a project to. `None` where the adapter
 * declares none, and then [`unsynced`](Self::unsynced) is empty. Off
 * the wire then.
 */
projects_key?: string, };

/**
 * The filters a query is narrowed by, whether typed inline or clicked.
 */
export type SearchFilters = { sources: Array<string>, kinds: Array<string>, updated_within_days: number | null, mine: boolean, 
/**
 * The people the query **named** -- `@jonas`, `author:jonas`, `owner:`,
 * `by:`, or an author chip (ruling **E-Q1**).
 *
 * A username as the source spells it, matched exactly, because that is
 * what `sync.item.author` holds and what `mine` already matches against.
 *
 * **What a source can answer depends on the source** (issue #106): a
 * TeamCity item carries an author only when a person pressed Run, which
 * on a real server is effectively never -- 100 of 100 of the newest
 * finished builds on JetBrains' public instance named no user. So an
 * author query narrowed to a corpus of builds legitimately comes back
 * empty, and that is the data being sparse rather than this filter being
 * broken. Ruled and left as it is on 2026-08-29; making the emptiness
 * visible in the response is a change to this frozen schema and is
 * Björn's call, not one taken here.
 *
 * [`Self::mine`] is a *separate* dimension and its resolved identity
 * never appears here: the echo is what the launcher redraws its chips
 * from, and putting usernames the user never typed into that row would
 * have the chips claim a filter nobody wrote.
 *
 * The one field here carrying `#[serde(default)]`, because it is the one
 * field that was **added** to a frozen struct (§10.8): a caller written
 * against the four-field shape sends no `authors`, and refusing its query
 * outright is a worse answer than reading the absence as "named nobody".
 * The generated TypeScript declares it required, so the launcher always
 * sends it -- the default is the wire being permissive, not the frontend
 * being allowed to forget.
 */
authors: Array<string>, };

/**
 * One result: a row, its rank, and where the words appear in its text.
 */
export type SearchHit = { rank: number, 
/**
 * Empty from every command since 2026-11-12 (the query audit, PR
 * #2479). It held a `ts_headline` of the row, which no screen drew and
 * which cost a quarter of a common word's keystroke, so no command asks
 * its statement for one any more
 * ([`EffectiveFilters::headline`](crate::query::EffectiveFilters::headline)).
 * The field keeps its place on the wire, so a reader written before that
 * decodes a hit as it did. What a reader sees of the match is
 * [`Self::excerpts`].
 */
snippet: Array<Segment>, 
/**
 * Where the words appear in the row's text, each with its place
 * (#2431): what the launcher's preview draws under *Everything*, so the
 * preview is this list and no second read. Empty under *Titles*, for a
 * browse, and for a row with nothing to quote: a hit by its title, its
 * key, a property or a stem the excerpts' rule misses. Read from the
 * index: a page's section, comment and link marks
 * (`knobas_source::docs::indexed`), which quote a heading, an author or a
 * linked page that holds the words, a pipeline's stored latest run log
 * (migration `0067`), a ticket's, pull request's or note's text.
 */
excerpts: Array<Excerpt>, 
/**
 * The letters of [`EntityRow::title`] what was typed matched (the
 * fuzzy-search decisions, 2026-11-19, D9): pairs of start and end in
 * UTF-16 code units, ascending and never overlapping, which the launcher
 * paints over the title's text. Empty for a row only the words found,
 * and from a searcher with no picker.
 *
 * Added to a frozen type (§10.8): optional on the wire and left out when
 * empty, so a reader written before it decodes a hit as it did.
 */
marks?: Array<number>, 
/**
 * Under *Everything*, a repository's files that hold the words (the
 * everything-search decisions, 2026-11-20, D10): how many by their text
 * and how many by their names. The file it is shown by is its first
 * excerpt ([`Excerpt::file`]).
 *
 * Added to a frozen type (§10.8): optional on the wire and left out when
 * absent.
 */
files?: FilesFound, entity_id: string, kind: string, source_id: string, title: string, 
/**
 * When the source says the item changed, an RFC 3339 timestamp; `None`
 * if the source never dated the item.
 */
updated_at: string | null, 
/**
 * When knobas last saw it, an RFC 3339 timestamp -- the per-row
 * provenance §4 requires ("synced 4 min ago").
 */
synced_at: string, 
/**
 * Where this row sits **inside its source**, as one line -- a Confluence
 * page's ancestor path, `Engineering \u{203a} Payments` (#284, ratified
 * as a contract §10.8 exception under that ticket's criterion 5).
 *
 * Since #596 it is the **parent chain** the row's kind declares
 * (ADR-0018) -- `owner/repo` for a Gitea branch, pull request or commit
 * -- drawn by one SQL expression, `knobas_core::path_line_read!`, so the
 * launcher row and the detail panel cannot disagree about what a path
 * is. A page's chain is
 * its `ancestors`, which Confluence declares (#599, and #646 retired the
 * undeclared ancestor read). `None` for every row whose kind declares no
 * parent or whose declared parent misses: the ADR-0007 **miss**, so a
 * launcher row shows no path rather than a wrong one, and nothing
 * downstream has to ask what kind it is holding.
 *
 * `#[serde(default)]`, so a stored or piped row written before this
 * existed still decodes -- as a row that sits nowhere, which is the same
 * thing a miss says.
 */
path: string | null, 
/**
 * The item's state chip (#666) -- a pull request's `open` / `merged` /
 * `closed`, a build's `running` or outcome -- read by
 * `knobas_core::declared_state!` beside the path line. `None` for a kind
 * that declares no state, a value the declaration does not name, and
 * every row of a corpus knobas owns: the ADR-0007 **miss**.
 * `#[serde(default)]` for `path`'s reason.
 */
state: StateChip | null, 
/**
 * The row's key cell (#2452, spec #2419 story 19): what a person reads
 * beside the title to know where the thing sits -- a pull request's
 * repository, a page's space, a pipeline's project, a monitor's type.
 * Resolved from the kind's declarations when the row is written
 * (`sync.item.key_cell`, migration `0068`), and indexed at the title's
 * weight so *Titles* finds it (#2451). Absent for a ticket (its key is
 * its id), for a row whose declarations name none, and for every row of
 * a corpus knobas owns: the ADR-0007 **miss**, and the launcher falls
 * back to the path line, then the kind's word.
 *
 * Optional on the wire and left out when absent, so a reader written
 * before it, and a fixture that never sets it, read the same row.
 */
cell?: string, };

/**
 * What the launcher asks for: the raw box text, plus whatever the UI already
 * knows (chips the user clicked).
 */
export type SearchQuery = { 
/**
 * Exactly what is in the box, prefixes and all. **The backend parses it**
 * -- see the module docs.
 */
raw: string, limit: number, filters: SearchFilters, 
/**
 * *Titles* rather than *Everything* (spec #2419, #2430): match only what
 * a row shows, its title or its key (a ticket's key), never its body.
 * Every corpus indexes exactly those at weight A, so the engine matches
 * the A lexemes alone. Off answers as before, bodies included.
 *
 * The reader's choice, sent with every query from the launcher and never
 * stored with a saved list: a saved list answers as Everything.
 *
 * `#[serde(default)]` because it was **added** to a frozen struct
 * (§10.8), as [`SearchFilters::authors`] was: a caller written before it
 * sends none and is answered as Everything.
 */
titles: boolean, };

/**
 * One answered query.
 */
export type SearchResponse = { interpreted: ParsedQuery, groups: Array<ResultGroup>, 
/**
 * Matches across every kind, before `limit` was applied. For one, two
 * or three typed characters that names answer, and for a query more
 * than 2,000 rows hold, the rows the answer holds: such an answer reads
 * each kind's first rows and counts no match (the one-letter pass,
 * 2026-11-15, the two-letters pass and the long-words pass,
 * 2026-11-16).
 */
total: number, took_ms: number, 
/**
 * Which sources could answer the filters this query narrowed by, for the
 * dimensions where "could not" is a thing that happens (issue #141).
 *
 * **Empty means there was nobody to report on**: no reportable dimension
 * was filtered on -- the ordinary case, and why an ordinary keystroke pays
 * nothing for this -- or no source put rows in this query's corpus, which
 * is a scope that matched nothing rather than a filter that could not be
 * answered. A dimension that *was* filtered on is here with **every**
 * contributing source listed, whatever each answered, so a reader can tell
 * "measured, and they all answered" from "not measured". A list pruned to
 * the failures could not.
 *
 * `#[serde(default)]` for the same reason [`SearchFilters::authors`]
 * carries it: this field was **added** to a frozen struct (§10.8), and a
 * peer that sends no `coverage` means "nothing to report" rather than a
 * response worth refusing. The generated TypeScript declares it required,
 * and the backend always sends it.
 */
coverage: Array<FilterCoverage>, 
/**
 * How the rows were chosen, for a reader who can't tell from the page
 * (#3119): every match weighed, or the newest of more than that.
 *
 * `#[serde(default)]` for `coverage`'s reason: added to a frozen struct
 * (§10.8), and a peer that sends none weighed every match.
 */
order: AnswerOrder, };

/**
 * What Settings › Search draws: the boxes, and beside each how much of the
 * mirror it covers.
 */
export type SearchSettings = { 
/**
 * The boxes.
 */
everything: EverythingMatches, 
/**
 * The tickets whose description and comments the first box covers.
 */
tickets: number, 
/**
 * The pull requests the second covers.
 */
pull_requests: number, 
/**
 * The Docs pages the third covers.
 */
pages: number, 
/**
 * The pipelines whose last finished run's log the fourth covers.
 */
pipelines: number, 
/**
 * The files the index holds, found by their names.
 */
files: number, 
/**
 * The files whose text it holds.
 */
text_files: number, 
/**
 * *Keep at most*: the file text kept on this computer, in MB; `0` is
 * *None* (`knobas_sync::code_files::FILES_KEPT_KEY`).
 */
kept_mb: number, 
/**
 * The file text kept now, in bytes.
 */
text_bytes: number, 
/**
 * The mirrored repositories whose files stand at their head.
 */
repositories_read: number, 
/**
 * The mirrored repositories.
 */
repositories: number, 
/**
 * The files whose text is not read, by rule (`LeftOut::word`), over
 * every repository.
 */
left_out: { [key in string]: number }, 
/**
 * Each configured source whose adapter keeps kinds out of search
 * (#3051, `KindInfo::searchable`), by its name; none for a source that
 * keeps every kind in.
 */
kept_out: Array<KeptOut>, };

/**
 * A run of excerpt text, and whether it is part of the match.
 *
 * **XSS-unsafe: `text` is raw source text** -- whatever a person typed into
 * a ticket, `<script>` included. Render it as text (`{segment.text}`), never
 * with `{@html}`; the highlighting is the `hit` flag, and no markup crosses
 * the bridge (roadmap §4 gotcha 7).
 */
export type Segment = { text: string, hit: boolean, };

/**
 * One saved list as `smart_lists` and `create_smart_list` answer it
 * (interfaces §2.4): Settings reads whether any exist, and *Save as list*
 * reads back the row it made.
 *
 * One kind of list since #2423: the built-in ones are gone, so nothing tells
 * a saved list from another, and nothing badges one (`changed` and `saved`
 * went with them). In the launcher a list is a `list` hit, found behind `#l`.
 * Nor does it count what a list holds: nothing draws the number, and reading
 * it was a search a list (#3110).
 */
export type SmartListSummary = { 
/**
 * The slug [`create`] made; what rename and delete take, and the `list`
 * hit's entity id.
 */
id: string, label: string, 
/**
 * The query the list stands for, or the reason it needs attention.
 */
description: string, 
/**
 * The saved query cannot be run by today's grammar (#506, story 60).
 * [`Self::description`] then carries [`NEEDS_ATTENTION`] and the rule that
 * refused it.
 */
needs_attention: boolean, };

/**
 * One source, and what it could do with the dimension it is listed under.
 */
export type SourceAnswer = { 
/**
 * The configured instance id, which is also `SearchHit.source_id`.
 */
source_id: string, 
/**
 * The name the sources list shows. Carried rather than looked up: the
 * launcher has `CredentialHealth` per source and that DTO has no name in
 * it, so a UI that had to say *Buildserver* would otherwise print an id.
 */
display_name: string, answer: FilterAnswer, };

/**
 * One source `source:` can name.
 */
export type SourceSuggestion = { 
/**
 * The instance id, which is what the box completes `source:` with: an
 * exact id resolves to that instance and nothing else.
 */
id: string, 
/**
 * The name the sources list shows.
 */
display_name: string, };

/**
 * One ticket view as stored.
 */
export type TicketView = { 
/**
 * A slug: `#/tickets/<id>` opens the view.
 */
id: string, name: string, 
/**
 * *Mine*, *Team*, *Epics*, *Projects* or a group somebody typed.
 */
group: string, 
/**
 * Where the view sits in the list; lower first.
 */
position: number, 
/**
 * The conditions as search text, exactly as saved; empty is every ticket.
 */
query: string, 
/**
 * `board` or `list`.
 */
layout: "board" | "list", 
/**
 * The board's columns; empty is one column per status.
 */
columns: Array<ViewColumn>, lanes: ViewLanes, card_fields: Array<CardField>, list_columns: Array<ListColumn>, 
/**
 * `None` is newest first.
 */
list_sort: ListSort | null, 
/**
 * *Show every ticket when the view opens* (ux18, migration `0097`): no
 * column, lane or list cut. The reader's, a view from a ticket system's
 * too.
 */
show_all: boolean, 
/**
 * The saved view (a board or filter, `sync.saved_view`'s entity id) a
 * view from a ticket system shows (#877; named for the role by #1245);
 * `None` on a view somebody made.
 */
saved_view: string | null, };

/**
 * What `save_ticket_view` takes: a view, with the id and position left to
 * the save when it is a new one.
 */
export type TicketViewDraft = { 
/**
 * `None` makes a new view with an id from its name; an id saves over that
 * view, or puts a deleted one back (*Undo*).
 */
id: string | null, name: string, group: string, 
/**
 * `None` keeps a saved view where it is and puts a new one last.
 */
position: number | null, query: string, layout: "board" | "list", columns: Array<ViewColumn>, lanes: ViewLanes, card_fields: Array<CardField>, list_columns: Array<ListColumn>, list_sort: ListSort | null, 
/**
 * *Show every ticket when the view opens* (ux18); off when left out.
 */
show_all: boolean, saved_view: string | null, };

/**
 * One row of the views pane: the view, and what its text reads as today.
 */
export type TicketViewRow = { 
/**
 * How many tickets the text admits; `None` when the grammar could not
 * read it.
 */
count: number | null, 
/**
 * The part of the text the grammar could not read, or `None`.
 */
unreadable: string | null, 
/**
 * What the source says about the saved view a view shows (#877, #1273),
 * or `None` on a view somebody made.
 */
saved_view_source: SavedViewSource | null, 
/**
 * A slug: `#/tickets/<id>` opens the view.
 */
id: string, name: string, 
/**
 * *Mine*, *Team*, *Epics*, *Projects* or a group somebody typed.
 */
group: string, 
/**
 * Where the view sits in the list; lower first.
 */
position: number, 
/**
 * The conditions as search text, exactly as saved; empty is every ticket.
 */
query: string, 
/**
 * `board` or `list`.
 */
layout: "board" | "list", 
/**
 * The board's columns; empty is one column per status.
 */
columns: Array<ViewColumn>, lanes: ViewLanes, card_fields: Array<CardField>, list_columns: Array<ListColumn>, 
/**
 * `None` is newest first.
 */
list_sort: ListSort | null, 
/**
 * *Show every ticket when the view opens* (ux18, migration `0097`): no
 * column, lane or list cut. The reader's, a view from a ticket system's
 * too.
 */
show_all: boolean, 
/**
 * The saved view (a board or filter, `sync.saved_view`'s entity id) a
 * view from a ticket system shows (#877; named for the role by #1245);
 * `None` on a view somebody made.
 */
saved_view: string | null, };

/**
 * How many tickets on a saved view are in one project the source does not
 * sync (#879, R-3.23).
 */
export type UnsyncedTickets = { 
/**
 * The project key, read off the ticket key (`WEB-5` → `WEB`).
 */
project: string, count: number, };

/**
 * One ticket board column: its name, the statuses on it, and an optional
 * *At most* (R-3.15).
 */
export type ViewColumn = { name: string, statuses: Array<string>, 
/**
 * *At most*, or `None`.
 */
limit: number | null, };

/**
 * [`LANES`]: what a ticket board's lanes split by (R-3.5).
 */
export type ViewLanes = "none" | "epic" | "assignee" | "priority" | "issuetype" | "label";

/**
 * [`SORT_COLUMNS`]: what a list header sorts by (R-3.6).
 */
export type ViewSortColumn = "key" | "summary" | "status" | "priority" | "assignee" | "updated";
