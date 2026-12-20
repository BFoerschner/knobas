//! What a searchable relation looks like, in fragments the query builder can
//! splice.
//!
//! # Why this exists at all
//!
//! Two reasons, and the first one is safety. Every field of a [`Corpus`] is
//! `&'static str`, so the SQL [`crate::sql`] produces is a concatenation of
//! compile-time text and `$n` placeholders and nothing else. Nothing a user
//! typed, and nothing read out of the database, is ever spliced into it. That
//! invariant is what the runtime-SQL audit in [`crate::sql`] rests on; if a
//! field here ever becomes a `String`, that audit is void.
//!
//! The second reason is spec §4's *"asset search matches ancestor path names"*.
//! M1 has exactly one corpus, [`LIVE_ITEM`]. M4 adds a second whose
//! `headline_text` includes the asset's ancestor path, and the builder unions
//! them -- the parser, the grouping, the commands and the UI do not change. The
//! seam is here rather than in a `union` written by hand later, because a
//! second corpus bolted on afterwards is a second query, and a second query is
//! a second set of filters to keep in step.
//!
//! # The one rule for a new corpus
//!
//! Name its columns. The mirror's view carries a `tsvector` (`fts`), and
//! `select *` into a `FromRow` struct panics at runtime (interfaces §1). [`Corpus`]
//! makes that structural: the builder only ever emits the fragments listed
//! below, and `fts` is only ever *matched against*, never selected.
//!
//! # M4: the asset corpus (designed here, built in #428)
//!
//! **Built.** [`ASSET`] is below and is in [`ALL`]; migration `0017` carries
//! the column and the index this section sketched. The sketch is left as
//! written -- it is the argument for the shape, and one of its details did not
//! survive contact, recorded on [`ASSET`] itself: `source_id` is the constant
//! `'asset'` rather than an `imported_from` column the import (#439) has not
//! yet asked for. The sketch's `props_text` was deferred by `0017` and landed
//! with `0019` (#436), values-only and at the weight sketched here -- but not
//! in the two lines below: PostgreSQL forbids a generated column from
//! referencing another, so the real `fts` cannot read `props_text` and
//! recomputes its expression instead. `0019` carries that and the mitigation.
//!
//! Assets are a tree, and spec §4 requires "pve-02" to find the containers
//! *under* pve-02. The path therefore has to be part of the indexed text, and
//! the only place it can be maintained cheaply is the database:
//!
//! ```sql
//! -- migration 00NN (orchestrator), M4:
//! alter table knobas.asset
//!   add column path_text text not null default '',   -- ancestor names, root first
//!   add column fts tsvector generated always as (
//!     setweight(to_tsvector('english', coalesce(name, '')),      'A') ||
//!     setweight(to_tsvector('english', coalesce(path_text, '')), 'B') ||
//!     setweight(to_tsvector('english', coalesce(props_text, '')),'C')
//!   ) stored;                                        -- STORED: roadmap §4 gotcha 1
//! create index asset_fts_idx on knobas.asset using gin (fts);
//! ```
//!
//! `STORED` is not decoration. Roadmap §4 gotcha 1, verbatim: *"PG 18:
//! `GENERATED ALWAYS AS (...)` without `STORED` silently creates an
//! unindexable virtual column -- always write `STORED`."* A virtual `fts`
//! would take the `create index` above without complaint and then recompute
//! every row's tsvector on every keystroke.
//!
//! `path_text` is maintained by the asset store on move/rename (a subtree
//! update), not computed per query: a recursive CTE per keystroke is what makes
//! a 100 ms budget impossible. Weight B keeps an ancestor match below a name
//! match, so "pve-02" still ranks the hypervisor itself first and its
//! containers under it.
//!
//! (That is about *ranking* by ancestry on every keystroke. `under:` is the
//! other question -- which rows sit beneath a named asset -- and it does walk
//! `parent_id` per query, once per statement and only for a query that typed
//! `under:`: [`estate_subtree!`] says why that is the right trade there.)
//!
//! Then M4's whole search change is:
//!
//! ```ignore
//! pub(crate) const ASSET: Corpus = Corpus {
//!     relation: "knobas.asset a", entity_id: "a.id", kind: "'asset'",
//!     source_id: "coalesce(a.imported_from, 'asset')", title: "a.name",
//!     fts: "a.fts", headline_text: "a.name || ' — ' || a.path_text || ' — ' || a.props_text",
//!     author: None, updated_at: "a.updated_at", synced_at: "a.updated_at", scope: None,
//! };
//! ```
//!
//! plus adding it to the corpus list when the parse asked for assets. The
//! parser already emits `Prefix::Asset` and `kinds = ["asset"]` (M1), the
//! grouping already has `"asset"` in `GROUP_ORDER`, and the launcher already
//! renders a group it has never seen. Nothing else moves.
//!
//! That last sentence is a claim, and a claim of that shape is worth nothing
//! unasserted -- so [`NOTE`] is a **second corpus that actually runs**:
//! `knobas.note` is a different relation, a different id space, a different
//! text composition, and (the point) a corpus whose `kind` and `source_id` are
//! not columns at all. `tests/it/corpus_seam.rs` pushes it through the same
//! builder, the same grouping and the same snippet splitter as `sync.live_item`
//! and asserts that ranking interleaves across the two. If M4's asset corpus
//! needs a branch anywhere above [`crate::sql`], that test is where it will
//! show.

/// One searchable relation, described in fragments that are all `&'static str`.
///
/// The fields are the expressions the builder splices, not column names: each
/// one is qualified with the alias [`Self::relation`] introduces, so a corpus
/// can be a view, a join, or a table with a computed title. A ticket key's
/// ([`Self::fields`]) is the exception: it reads the row as `i`, which
/// `crate::sql` joins beside a relation that calls it something else.
pub struct Corpus {
    /// The `from` item, **including its alias** -- `"sync.live_item i"`.
    pub(crate) relation: &'static str,
    /// The stable entity id (`"i.entity_id"`), which is also what the detail
    /// stage joins back on.
    pub(crate) entity_id: &'static str,
    /// The entity kind results are grouped by (`"i.kind"`).
    pub(crate) kind: &'static str,
    /// Which source instance the row came from (`"i.source_id"`).
    pub(crate) source_id: &'static str,
    /// The row's title (`"i.title"`).
    pub(crate) title: &'static str,
    /// Whether a match is *named* what was typed (`q.words`), read from
    /// lexemes the relation stores, or `None` to lex [`Self::title`] per
    /// match through `crate::sql::NAMED`.
    ///
    /// The mirror stores them (migration `0056`, #1650): it is the corpus a
    /// common word matches most of, and lexing every matching title per
    /// keystroke was a fifth of the statement there. The stored
    /// comparison must be true exactly where `NAMED` over the same title is,
    /// which the migration's columns are written to be and
    /// `knobas-db`'s `zero_fifty_six_stores_what_the_launcher_lexed_per_match`
    /// pins. Read once per match, so it is a comparison and nothing heavier.
    pub(crate) named: Option<&'static str>,
    /// The indexed `tsvector`. **Matched against, never selected** -- reading
    /// one into a `FromRow` struct panics at runtime (interfaces §1).
    pub(crate) fts: &'static str,
    /// The stored `tsvector` of the row's weight-A lexemes, what *Titles*
    /// matches, or `None` for a corpus that keeps none: its `fts` is then
    /// filtered per match (`ts_filter(fts, '{a}')`).
    ///
    /// The mirror stores one (`sync.item_search.fts_a`, migration `0077`),
    /// with an index: it is the corpus a common word matches thousands of
    /// rows of, and filtering every matching vector to keep the rows the
    /// word names was most of a *Titles* keystroke. It must hold exactly
    /// `ts_filter(fts, '{a}')`, which the migration's triggers write and
    /// `tests/it/item_search.rs` pins.
    pub(crate) title_fts: Option<&'static str>,
    /// The text `ts_headline` quotes the excerpt from.
    ///
    /// Title *and* body: `fts` weights the title into the match, so a query
    /// that hits the title alone is a hit with nothing to quote from the body,
    /// and a headline over the body alone would then be an excerpt with no
    /// visible relation to what was searched for.
    pub(crate) headline_text: &'static str,
    /// The text a hit's excerpts are read from under *Everything* (#2431,
    /// [`crate::excerpt`]), selected for the page's rows only, or
    /// `null::text` for a corpus with no text beyond what the row shows.
    pub(crate) excerpt: &'static str,
    /// The number of [`Self::excerpt`]'s first line when that text is a run
    /// log, whose excerpts are its lines (`line <n>`), else `null::bigint`.
    pub(crate) excerpt_line: &'static str,
    /// The `tsvector` of the row another corpus answers for when it matches
    /// (`i.fts`), or `None`: a corpus that adds a second way to find a row
    /// another corpus holds, [`PIPELINE_LOG`], leaves out the rows that one
    /// already matched, so a pipeline is one hit.
    pub(crate) unless: Option<&'static str>,
    /// Whether a match here is a row of [`LIVE_ITEM`], drawn by its detail
    /// branch rather than one of its own (#2431): [`PIPELINE_LOG`]'s hits are
    /// live pipelines, and a second detail branch spelling the mirror's path
    /// and state again cost every keystroke about 3 ms of planning, over an
    /// empty table too (2,500 items, `just responsiveness-probe`).
    ///
    /// Such a corpus answers every filter as [`LIVE_ITEM`] does, over the same
    /// expressions of `i`, and holds an item once at most. So where there is no
    /// word it finds nothing the mirror does not, and a browse of both leaves
    /// it out (#3166).
    pub(crate) drawn_as_mirror: bool,
    /// The author column, if the corpus has one. `None` means the corpus can
    /// hold nothing of anybody's, so an author filter excludes it entirely
    /// rather than silently ignoring the filter.
    pub(crate) author: Option<&'static str>,
    /// When the *source* last changed the row (`"i.item_updated_at"`), which is
    /// what `updated:` filters and what browse mode orders by.
    pub(crate) updated_at: &'static str,
    /// When knobas last saw the row -- the per-row provenance §4 requires
    /// ("synced 4 min ago").
    pub(crate) synced_at: &'static str,
    /// Where a row sits **inside its source**, as one line, or `null::text`
    /// for a corpus whose rows sit nowhere (#284).
    ///
    /// One SQL expression, and which one is settled by where the answer lives
    /// -- there are two cases and no third (amended by #428; it read "the only
    /// one allowed here is `ancestor_path_read!`" while every corpus was a
    /// mirror corpus):
    ///
    /// 1. **A row mirrored from a source**: the path is a *payload* read, and
    ///    the only spelling allowed is
    ///    [`path_line_read!`](knobas_core::path_line_read) -- a second
    ///    spelling would be a second answer to "where is this", and the
    ///    launcher row and the detail panel both draw it. Since #596 that is
    ///    the parent chain the row's kind declares (ADR-0018), `owner/repo` for
    ///    a Gitea commit, a page's ancestors for Confluence (#599); since #646
    ///    nothing else, #284's undeclared ancestor read being retired.
    ///    ADR-0007: it misses to `null` for every kind that declares no parent.
    ///    It reads the declarations from `pd.d`, a relation [`crate::sql`]
    ///    joins into the detail stage for every corpus, as `ud` is for
    ///    `under:`.
    /// 2. **A row in a tree knobas owns**: the path is a *column* the store
    ///    maintains on create, rename and move, and the expression reads it.
    ///    [`ASSET`] is the first, over `knobas.asset.path_text`. There is no
    ///    payload to read and no `ancestors` to miss to `null`, so the macro
    ///    has nothing to expand here; what the macro's rule is protecting --
    ///    one answer to "where is this" -- is protected instead by the column
    ///    having one writer.
    pub(crate) path: &'static str,
    /// The row's state chip as `jsonb`, or `null::jsonb` for a corpus whose
    /// rows have none (#666). For the mirror it is
    /// [`declared_state!`](knobas_core::declared_state) over `pd.d`, the
    /// relation `path` reads, and nothing else: one answer to "what state is
    /// this in", as `path_line_read!` is one to "where is this".
    pub(crate) state: &'static str,
    /// The row's key cell as `text` (#2452), or `null::text` for a corpus
    /// whose rows have none. For the mirror it is the stored
    /// `sync.item.key_cell` (migration `0068`), resolved from the
    /// declarations when the row is written -- the same text `fts` holds at
    /// weight A, so what *Titles* matches and what the key column draws are
    /// one value.
    pub(crate) cell: &'static str,
    /// An extra `where` fragment scoping the corpus, for a relation that holds
    /// more than one kind of thing. `None` for [`LIVE_ITEM`].
    pub(crate) scope: Option<&'static str>,
    /// What `under:` matches, as a predicate over a row and a relation `ud`
    /// carrying the bound declarations (`ud.d`) and the lowercased values
    /// (`ud.v`), which [`crate::sql`] supplies -- or `None` for a corpus whose
    /// rows have no declared parent, which an `under:` query then excludes
    /// outright, as an author filter excludes a corpus with no author.
    ///
    /// For the mirror it is the two `knobas_core::payload` reads and nothing
    /// else (the deputy's ruling of 2026-10-11 on #594): the row sits beneath
    /// a parent answering to a value, or is that parent, mirrored. Since #627
    /// the database runs those reads when a row or a declaration changes and
    /// stores their answer in `sync.item_parent` (migration `0028`,
    /// ADR-0019), so the predicate is an index read on `lower(name)` and
    /// `ud.d` goes unread here. A stored row counts only while its item's
    /// source is configured with the adapter the row was resolved for --
    /// the join on `adapter_kind`, which `under::parent_names!` makes too.
    ///
    /// For the estate it is no payload read at all (#600): an asset's parent
    /// is its `parent_id` column and a route's is the asset exposing it
    /// (ADR-0014), so both read [`estate_subtree!`]'s walk over those columns.
    ///
    /// [`crate::sql::parent_positions`] asks these too, and the launcher skips
    /// its statement when that read finds nothing (#2495), so a fragment it
    /// does not ask loses rows. A new fragment, or a change to the mirror's,
    /// changes that read as well; `the_bounded_read_asks_every_under_fragment`
    /// fails until it does.
    pub(crate) under: Option<&'static str>,
    /// What each ticket key matches (#811), as a predicate over a row, the
    /// statement's [`FIELD_PATHS`] CTEs (`fp`, `lp`) and a relation `fd`
    /// carrying the values (`fd.v`, folded by the server, #1843) and `assigned:`'s window in
    /// days (`fd.n`), counted back from `fd.t` (#2924). A key with no entry here is a field this corpus's rows
    /// do not have: the condition fails on every row, and its negation holds
    /// on every row.
    ///
    /// For the mirror each is a declared payload read (ADR-0007, through
    /// `knobas_core::payload`'s macros, never a payload key named here), and
    /// a read that misses matches no value: see [`LIVE_ITEM_FIELDS`].
    pub(crate) fields: &'static [(crate::query::FieldKey, &'static str)],
    /// The keys a ticket's stored card answers, each as a predicate over the
    /// row's own card joined as `crd` (`knobas_core::card_join!`): what a
    /// statement that joins it asks in place of [`Self::fields`]' entry
    /// (`crate::sql`'s ids and a board's scan). Empty for a corpus with no
    /// card, and for one no statement joins a card beside.
    ///
    /// For the mirror, [`LIVE_ITEM_FIELDS_CARDED`].
    pub(crate) fields_carded: &'static [(crate::query::FieldKey, &'static str)],
    /// The same rows as a narrower relation the **match stage** can read in
    /// this corpus's place, or `None`: `crate::sql` matches, ranks and cuts
    /// through it when the query asks nothing the narrower relation does not
    /// hold, and draws the page's rows from this corpus either way.
    ///
    /// For [`LIVE_ITEM_FILLED`], [`LIVE_ITEM_MATCH`].
    pub(crate) matched: Option<&'static Corpus>,
}

impl Corpus {
    /// Whether the match stage reads this corpus's rows off a narrower
    /// relation ([`Self::matched`]): [`LIVE_ITEM_FILLED`] does, and it is how
    /// a caller tells which mirror [`mirror`] handed out.
    #[must_use]
    pub fn relation_is_narrowed(&self) -> bool {
        self.matched.is_some()
    }
}

/// One declared scalar field's candidates for every source and kind the
/// declarations name, as rows of `fp`.
macro_rules! field_paths {
    ($field:literal) => {
        concat!(
            "select i.source_id, i.kind, '",
            $field,
            "'::text as field, c.segs, c.ord from fk i cross join lateral ",
            knobas_core::declared_candidates!("i.d", $field),
            " c"
        )
    };
}
pub(crate) use field_paths;

/// The same for a declared list field, as rows of `lp`.
macro_rules! list_paths {
    ($field:literal) => {
        concat!(
            "select i.source_id, i.kind, '",
            $field,
            "'::text as field, c.at_segs, c.entry_segs from fk i cross join lateral ",
            knobas_core::declared_list_candidates!("i.d", $field),
            " c"
        )
    };
}
pub(crate) use list_paths;

/// The CTEs a statement with a ticket key carries (#811), after a CTE
/// `fdecl(d)` holding the bound declarations, which `crate::sql` writes:
/// every declared candidate of the fields the keys read, resolved **once a
/// statement** rather than walked per row -- the mini board's remedy (#753).
/// `fp (source_id, kind, field, segs, ord)` for the strings,
/// `lp (source_id, kind, field, at_segs, entry_segs)` for the lists.
///
/// Measured on 22,000 Jira-shaped tickets (#811), six runs each on a machine
/// at load 10 to 18: `status:Done` through `declared_string!` per row took
/// 171 to 202 ms; through these CTEs 122 to 146 ms, beside 152 to 155 ms for
/// the text query `payout`, which every row matched. A ticket key over the
/// whole mirror costs what a text query matching all of it does.
///
/// Which fixture that was is not in the tree (#1849): the figures above are
/// #811's own, on a Jira-only corpus whose generator was not kept, and no
/// fixture in the tree has a `payout` that every row holds. Read the text
/// query on the 22k responsiveness probe instead: `common` matches 17,625 of
/// its 23,500 items, 78 to 83 ms warm at machine load 6 to 12 (#1849).
macro_rules! field_paths_ctes {
    () => {
        concat!(
            "fk as materialized (select f.d, s.source_id, k.kind from fdecl f \
               cross join jsonb_each(case when jsonb_typeof(f.d) = 'object' then f.d \
                                          else '{}'::jsonb end) as s(source_id, kinds) \
               cross join lateral jsonb_object_keys(case when jsonb_typeof(s.kinds) = 'object' \
                                          then s.kinds else '{}'::jsonb end) as k(kind)),\n",
            // Each declared source and kind whose field the database stores,
            // with the candidates it stores it under: `knobas_core::stored_under!`
            // asked once a pair, not once a row ([`stored_field_in!`]).
            "fsu as materialized (select fk.source_id, fk.kind, x.field, \
                    fk.d #> array[fk.source_id, fk.kind, x.field] as paths \
               from fk cross join (values ('project_key'), ('project_name'), ('status_name'), ('assignee')) as x(field) \
              where (fk.kind, fk.d #> array[fk.source_id, fk.kind, x.field]) in \
                    (select kp.p->>'kind', kp.p->x.field from sync.parent_declaration spd \
                      cross join lateral jsonb_array_elements(case when jsonb_typeof(spd.payload_paths) = 'array' \
                                                                   then spd.payload_paths else '[]'::jsonb end) as kp(p) \
                      where jsonb_typeof(kp.p->x.field) = 'array' and jsonb_array_length(kp.p->x.field) > 0)),\n",
            "fp as materialized (",
            $crate::corpus::field_paths!("project_key"),
            " union all ",
            $crate::corpus::field_paths!("project_name"),
            " union all ",
            $crate::corpus::field_paths!("status_name"),
            " union all ",
            $crate::corpus::field_paths!("issue_type"),
            " union all ",
            $crate::corpus::field_paths!("priority"),
            " union all ",
            $crate::corpus::field_paths!("assignee"),
            "),\nlp as materialized (",
            $crate::corpus::list_paths!("labels"),
            " union all ",
            $crate::corpus::list_paths!("sprint_state"),
            "),\n",
            // The stored cards (`sync.item_card`, migration `0075`) read under
            // the key these declarations give each source, as
            // `knobas_core::card_keys!` computes it: what `priority:`,
            // `issuetype:`, `label:` and `sprint:` are asked of
            // ([`card_text_in!`], [`card_list_has!`]). A statement whose keys
            // read no card never runs either.
            "fcard as materialized (select d.source_id, sync.card_key(f.d -> d.source_id) as k \
               from fdecl f cross join jsonb_object_keys(case when jsonb_typeof(f.d) = 'object' \
                                          then f.d else '{}'::jsonb end) as d(source_id)),\n",
            "fcards as materialized (select c.entity_id, c.priority, c.issue_type, c.labels, \
                    c.sprint_active \
               from sync.item_card c join fcard on fcard.source_id = c.source_id \
                and fcard.k = c.paths_key)"
        )
    };
}
pub(crate) use field_paths_ctes;

/// The same CTEs, as text.
pub(crate) const FIELD_PATHS: &str = field_paths_ctes!();

/// A row's declared string for one field, through `fp`.
macro_rules! field_of {
    ($field:literal) => {
        knobas_core::first_string_of!(concat!(
            "(select fp.segs, fp.ord from fp where fp.source_id = i.source_id \
              and fp.kind = i.kind and fp.field = '",
            $field,
            "')"
        ))
    };
}
pub(crate) use field_of;

/// [`field_of!`], read off `sync.item_field` where the database stored the
/// field for the declarations the statement binds (#2184,
/// `knobas_core::stored_string!`): a probe by the row's id rather than a
/// walk of its payload, with the same answer. What the keys read before they
/// were asked as sets ([`stored_field_in!`]), kept for the reference the
/// tests hold those to ([`LIVE_ITEM_FIELDS_PROBED`]).
#[cfg(any(test, feature = "test-util"))]
macro_rules! stored_field_of {
    ($field:literal) => {
        knobas_core::stored_string!(
            "(select fdecl.d from fdecl)",
            $field,
            $crate::corpus::field_of!($field)
        )
    };
}

/// A walk of the row's payload, `$walk`, made through the row's primary key
/// (the broad-keys pass, 2026-11-13): a probe that rebinds `i` to the same
/// row, which is what the payload macros read, `o.eid` being the row's id
/// (`crate::sql` joins `o` beside every relation a ticket key is asked of).
/// The same value, read only where a key's stored half does not answer.
///
/// **So the statement's own scan reads no payload.** A key's walk named
/// `i.payload` in the scan's filter, and a scan that needs a heap column is
/// no index-only scan: `-project:` over 23,000 tickets read each ticket's
/// row to walk none of them, 25,000 pages and 29 ms where
/// `item_ticket_brief_idx` (migration `0074`) holds what the scan reads in
/// 1,150, and the board's scan could not take the key's predicate without
/// becoming that read.
macro_rules! walked {
    ($($walk:tt)+) => {
        concat!(
            "(select ",
            $($walk)+,
            " from sync.item i where i.entity_id = o.eid)"
        )
    };
}

/// [`walked!`] for a walk that yields rows (`$walk`, a list of the payload)
/// tested by `$test`, a predicate over `l.value`: whether one passes.
macro_rules! walked_has {
    ($test:literal, $($walk:tt)+) => {
        concat!(
            "exists (select 1 from sync.item i cross join lateral ",
            $($walk)+,
            " l where i.entity_id = o.eid and ",
            $test,
            ")"
        )
    };
}

/// Whether the declarations name a path for `$field` of the row's source and kind,
/// off `$paths`, the CTE that holds them: `fp` for a string, `lp` for a list
/// ([`field_paths_ctes!`]). Asked before a payload is read: a row whose kind
/// declares none is a miss without being opened (#3110).
macro_rules! declares {
    ($paths:literal, $field:literal) => {
        concat!(
            "(i.source_id, i.kind) in (select dp.source_id, dp.kind from ",
            $paths,
            " dp where dp.field = '",
            $field,
            "')"
        )
    };
}

/// Whether a row's stored string for `$field` is one of the values (`fd.v`),
/// asked **as a set**: the stored rows that hold a value are read once a
/// statement, through `item_field_value_idx` (migration `0078`), and each
/// row is tested against them, where [`stored_field_of!`] probed
/// `sync.item_field` once per row and key (the query audit of 2026-11-12:
/// 23,176 probes and 61 ms for `status:` on 20,000 Jira tickets, 242 ms for
/// `project:`).
///
/// **The same answer.** The candidates the statement's declarations give
/// the row's source and kind for the field are `fsu`'s `paths` for that
/// pair ([`field_paths_ctes!`]), and `fsu` holds exactly the pairs whose
/// candidates the stored declarations hold ([`knobas_core::stored_under!`]'s
/// test, asked of each pair once). For such a row the database keeps a row
/// under those candidates (`stored_under!` says why), so membership in the
/// set is the stored value's test: the set pairs each stored row with the
/// source and kind whose candidates it was stored under. Where the pair is
/// not in `fsu`, nothing is stored and the row walks its payload, as
/// [`stored_field_of!`] did, **where the declarations name a path to walk**
/// (`fp`). A row whose kind declares none is a miss without being read (#3110):
/// `status:` over the search copy read each page's and build's row of
/// `sync.item` to find no path there.
///
/// **Asked of the pair, not of the row's paths** (the broad-filters pass,
/// 2026-11-13): the test was `(i.kind, <paths>) in (...)` and then
/// `(i.entity_id, <paths>) in (...)`, a record holding a jsonb hashed per
/// row and per test, about 18 ms of each over 23,000 tickets. `-project:`
/// asks four of them: 51 ms to 26 for its statement, the same rows.
/// `tests/it/ticket_keys.rs` holds it to the row-by-row read under stored
/// declarations and under ones the database never stored.
macro_rules! stored_field_in {
    ($field:literal, $paths:literal) => {
        concat!(
            "(case when (i.source_id, i.kind) in (select su.source_id, su.kind from fsu su where su.field = '",
            $field,
            "') then (i.entity_id, i.source_id, i.kind) in (select f.entity_id, su.source_id, su.kind \
               from sync.item_field f join fsu su on su.field = '",
            $field,
            "' and su.paths = f.paths where f.field = '",
            $field,
            "' and lower(f.value) = any(fd.v)) \
              when ",
            declares!("fp", $field),
            " then lower(",
            walked!($crate::corpus::field_of!($field)),
            ") = any(fd.v) end)"
        )
    };
}

/// Whether a ticket's `$column` of its stored card is one of the values
/// (`fd.v`), asked as a set of the cards [`FIELD_PATHS`]' `fcards` holds, and
/// `$walk`, the payload read the key made before, for a row with no card
/// under the bound declarations: not filled yet, or a source whose declarations
/// the database did not store. `$column` is the declared field's name too, and a
/// row whose kind declares no path for it is a miss without being read.
///
/// A card's column is the payload macro's answer under those declarations
/// (`knobas-app`'s `tests/it/item_card.rs`), so the two halves agree. The
/// walk decompressed every ticket's payload: 988 ms for `priority:` on
/// 20,000 Jira tickets (2026-11-12).
macro_rules! card_text_in {
    ($column:literal, $($walk:tt)+) => {
        concat!(
            "(case when i.entity_id in (select fc.entity_id from fcards fc) \
              then i.entity_id in (select fc.entity_id from fcards fc where lower(fc.",
            $column,
            ") = any(fd.v)) \
              when ",
            declares!("fp", $column),
            " then lower(",
            walked!($($walk)+),
            ") = any(fd.v) end)"
        )
    };
}

/// Whether one of a ticket's `$column`, a list of its stored card, passes
/// `$test` (a predicate over `l.value`), asked as a set of the cards
/// [`FIELD_PATHS`]' `fcards` holds, and the same test over `$walk`, the
/// payload's list the key read before, for a row with no card under the
/// bound declarations ([`card_text_in!`] says which rows those are).
///
/// A card's list is every value `knobas_core::declared_list!` yields, in its
/// order (`knobas-app`'s `tests/it/item_card.rs`), so the two halves agree.
macro_rules! card_list_has {
    ($column:literal, $test:literal, $($walk:tt)+) => {
        concat!(
            "(case when i.entity_id in (select fc.entity_id from fcards fc) \
              then i.entity_id in (select fc.entity_id from fcards fc \
                where exists (select 1 from unnest(fc.",
            $column,
            ") as l(value) where ",
            $test,
            ")) \
              when ",
            declares!("lp", $column),
            " then ",
            walked_has!($test, $($walk)+),
            " end)"
        )
    };
}

/// A row's declared list values for one field, through `lp`.
macro_rules! list_of {
    ($field:literal) => {
        knobas_core::list_values_of!(concat!(
            "(select lp.at_segs, lp.entry_segs from lp where lp.source_id = i.source_id \
              and lp.kind = i.kind and lp.field = '",
            $field,
            "')"
        ))
    };
}
pub(crate) use list_of;

/// The mirror's ticket keys (#811), each the field its source declares.
///
/// **Which way each fails, stated (ADR-0007 requirement 3)**: a row whose
/// source declares no such path, or whose record misses it, yields `null`,
/// which `crate::sql` reads as *does not match*. So a miss is left out of
/// `status:Done` and kept by `-status:Done`: absence, never a wrong value.
/// Pinned by `knobas-search`'s `tests/it/ticket_keys.rs`.
///
/// `project:` also matches any project of the chain stored beside the item
/// (`sync.item_project.path`, #1019), with `under:`'s adapter check: a parent
/// project takes in its subprojects, as a link-set pattern's does.
///
/// Every comparison is on `lower(...)` against values the statement
/// folds with the same `lower()` (#1843): Jira's status, type, priority and project names are
/// case-insensitive in JQL, and so are its usernames.
pub(crate) const LIVE_ITEM_FIELDS: &[(crate::query::FieldKey, &str)] = {
    use crate::query::FieldKey;
    &[
        // The chain's rows are read once a statement too: an empty chain,
        // which every project without a parent has, holds no project.
        (
            FieldKey::Project,
            concat!(
                "(",
                stored_field_in!(
                    "project_key",
                    "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'project_key'])"
                ),
                " or ",
                stored_field_in!(
                    "project_name",
                    "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'project_name'])"
                ),
                " or i.entity_id in (select ip.entity_id from sync.item_project ip \
                   join knobas.source_config s on s.id = ip.source_id and s.kind = ip.adapter_kind \
                   where ip.path <> '[]'::jsonb and ",
                knobas_core::project_chain_has!("ip.path", "fd.v"),
                "))"
            ),
        ),
        (
            FieldKey::Status,
            stored_field_in!(
                "status_name",
                "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'status_name'])"
            ),
        ),
        (
            FieldKey::IssueType,
            card_text_in!("issue_type", field_of!("issue_type")),
        ),
        (
            FieldKey::Priority,
            card_text_in!("priority", field_of!("priority")),
        ),
        (
            FieldKey::Assignee,
            stored_field_in!(
                "assignee",
                "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'assignee'])"
            ),
        ),
        // A card's labels are `declared_list!`'s values (`item_card.rs`).
        (
            FieldKey::Label,
            card_list_has!("labels", "lower(l.value) = any(fd.v)", list_of!("labels")),
        ),
        // Whether one of its sprints is active is the card's own answer
        // (`sprint_active`, migration `0082`), the test below computed when
        // the ticket was written: the walk of every ticket's payload this
        // key made was 390 ms on 20,000 Jira tickets.
        (
            FieldKey::Sprint,
            concat!(
                "(case when i.entity_id in (select fc.entity_id from fcards fc) \
                  then i.entity_id in (select fc.entity_id from fcards fc where fc.sprint_active) \
                  when ",
                declares!("lp", "sprint_state"),
                " then ",
                walked_has!("lower(l.value) = 'active'", list_of!("sprint_state")),
                " end)"
            ),
        ),
        (
            FieldKey::Assigned,
            concat!(
                "(",
                stored_field_in!(
                    "assignee",
                    "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'assignee'])"
                ),
                " and i.item_updated_at >= fd.t - make_interval(days => fd.n))"
            ),
        ),
        // The cards' own reader (#815), so `has:` admits exactly the tickets
        // whose cards show the signal: `fd.u` is the user, lowercased, and
        // `fd.v` the kinds, which also pick the links walked (#939); the user
        // narrows `review-for-me`'s pull requests before the walk (#1148).
        (
            FieldKey::Has,
            concat!(
                "i.entity_id in (select sg.tid from ",
                knobas_core::ticket_signals!(
                    "(select fdecl.d from fdecl)",
                    "fd.u",
                    knobas_core::signal_ends!("(select fdecl.d from fdecl)", "fd.u", "fd.v"),
                    "fd.v"
                ),
                " sg where sg.kind = any(fd.v))"
            ),
        ),
    ]
};

/// Whether the row's stored card, joined as `crd`, holds one of the values
/// (`fd.v`) in `$column`, and `$unstored`, the key's predicate where no card
/// is joined ([`LIVE_ITEM_FIELDS`]' entry), for a row with none under the
/// bound declarations: not a ticket, not filled yet, a source whose
/// declarations the database did not store.
///
/// **The same answer as the set-shaped key.** `crd` is the card under the key
/// the statement's declarations give the row's source
/// (`knobas_core::card_join!`), the card [`FIELD_PATHS`]' `fcards` holds for
/// the row, and a card's column is the payload macro's answer under those
/// declarations (`knobas-app`'s `tests/it/item_card.rs`), which for the
/// status and the assignee is the value `sync.item_field` stores under the
/// same candidates (`tests/it/item_field.rs`). A card whose column is null
/// yields null, which `crate::sql` reads as *does not match*, as a set
/// without the row does.
///
/// **Why a second shape** (the broad-keys pass, 2026-11-13). The ids and a
/// board's scan join each ticket's card already. Asked as a set beside it,
/// `-priority:` read every card a second time into `fcards` and hashed it
/// twice, 14 ms of the board's 59 over 23,000 tickets; off the joined row it
/// is one comparison a ticket.
macro_rules! carded_text_in {
    ($column:literal, $($unstored:tt)+) => {
        concat!(
            "(case when crd.entity_id is not null then lower(crd.",
            $column,
            ") = any(fd.v) else ",
            $($unstored)+,
            " end)"
        )
    };
}

/// The mirror's ticket keys a stored card answers, over the row's own card
/// (`crd`): [`LIVE_ITEM_FIELDS`]' entries for the same keys, each read off
/// the joined card where the row has one and as that entry reads it where
/// not. `project:` is not among them: a card holds no project.
/// `tests/it/ticket_keys.rs` holds every one to its row-by-row read.
pub(crate) const LIVE_ITEM_FIELDS_CARDED: &[(crate::query::FieldKey, &str)] = {
    use crate::query::FieldKey;
    &[
        (
            FieldKey::Status,
            carded_text_in!(
                "status",
                stored_field_in!(
                    "status_name",
                    "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'status_name'])"
                )
            ),
        ),
        (
            FieldKey::IssueType,
            carded_text_in!(
                "issue_type",
                card_text_in!("issue_type", field_of!("issue_type"))
            ),
        ),
        (
            FieldKey::Priority,
            carded_text_in!("priority", card_text_in!("priority", field_of!("priority"))),
        ),
        (
            FieldKey::Assignee,
            carded_text_in!(
                "assignee",
                stored_field_in!(
                    "assignee",
                    "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'assignee'])"
                )
            ),
        ),
        (
            FieldKey::Label,
            concat!(
                "(case when crd.entity_id is not null \
                  then exists (select 1 from unnest(crd.labels) as l(value) \
                                where lower(l.value) = any(fd.v)) else ",
                card_list_has!("labels", "lower(l.value) = any(fd.v)", list_of!("labels")),
                " end)"
            ),
        ),
        (
            FieldKey::Sprint,
            concat!(
                "(case when crd.entity_id is not null then crd.sprint_active else \
                  (case when i.entity_id in (select fc.entity_id from fcards fc) \
                  then i.entity_id in (select fc.entity_id from fcards fc where fc.sprint_active) \
                  when ",
                declares!("lp", "sprint_state"),
                " then ",
                walked_has!("lower(l.value) = 'active'", list_of!("sprint_state")),
                " end) end)"
            ),
        ),
        (
            FieldKey::Assigned,
            concat!(
                "(",
                carded_text_in!(
                    "assignee",
                    stored_field_in!(
                        "assignee",
                        "((select fdecl.d from fdecl)::jsonb #> array[i.source_id, i.kind, 'assignee'])"
                    )
                ),
                " and i.item_updated_at >= fd.t - make_interval(days => fd.n))"
            ),
        ),
    ]
};

/// The mirror's ticket keys over a statement that reads the cards alone
/// (`knobas_core::mini_board::CardsStatement::carded`, migration `0089`):
/// every row is a ticket with its card `crd`, so each key is
/// [`LIVE_ITEM_FIELDS_CARDED`]' card half, with no walk behind it for a row
/// with none.
///
/// `project:` reads the card's project too (`project_key`, `project_name`,
/// `knobas_core::declared_string!` under the card's declarations, the value
/// [`LIVE_ITEM_FIELDS`]' stored set holds for the same paths) beside the
/// chain [`LIVE_ITEM_FIELDS`] reads. `tests/it/board_narrowed.rs` holds every
/// key to the board of the ids, every card stored.
pub(crate) const LIVE_ITEM_FIELDS_CARD_ONLY: &[(crate::query::FieldKey, &str)] = {
    use crate::query::FieldKey;
    &[
        (
            FieldKey::Project,
            concat!(
                "(lower(crd.project_key) = any(fd.v) or lower(crd.project_name) = any(fd.v) \
                  or i.entity_id in (select ip.entity_id from sync.item_project ip \
                   join knobas.source_config s on s.id = ip.source_id and s.kind = ip.adapter_kind \
                   where ip.path <> '[]'::jsonb and ",
                knobas_core::project_chain_has!("ip.path", "fd.v"),
                "))"
            ),
        ),
        (FieldKey::Status, "lower(crd.status) = any(fd.v)"),
        (FieldKey::IssueType, "lower(crd.issue_type) = any(fd.v)"),
        (FieldKey::Priority, "lower(crd.priority) = any(fd.v)"),
        (FieldKey::Assignee, "lower(crd.assignee) = any(fd.v)"),
        (
            FieldKey::Label,
            "exists (select 1 from unnest(crd.labels) as l(value) where lower(l.value) = any(fd.v))",
        ),
        (FieldKey::Sprint, "crd.sprint_active"),
        (
            FieldKey::Assigned,
            "(lower(crd.assignee) = any(fd.v) \
              and i.item_updated_at >= fd.t - make_interval(days => fd.n))",
        ),
        (
            FieldKey::Has,
            concat!(
                "i.entity_id in (select sg.tid from ",
                knobas_core::ticket_signals!(
                    "(select fdecl.d from fdecl)",
                    "fd.u",
                    knobas_core::signal_ends!("(select fdecl.d from fdecl)", "fd.u", "fd.v"),
                    "fd.v"
                ),
                " sg where sg.kind = any(fd.v))"
            ),
        ),
    ]
};

/// The eight keys [`LIVE_ITEM_FIELDS`] asks as sets, as they read before the
/// query audit of 2026-11-12 and, for `sprint:`, before migration `0082`: a
/// probe of `sync.item_field` or a walk of the payload for every row and
/// key. No search reads them.
/// `tests/it/ticket_key_sets.rs` holds each set-shaped key's answer to its
/// answer here ([`LIVE_ITEM_PROBED`]).
#[cfg(any(test, feature = "test-util"))]
pub(crate) const LIVE_ITEM_FIELDS_PROBED: &[(crate::query::FieldKey, &str)] = {
    use crate::query::FieldKey;
    &[
        (
            FieldKey::Project,
            concat!(
                "(lower(",
                stored_field_of!("project_key"),
                ") = any(fd.v) or lower(",
                stored_field_of!("project_name"),
                ") = any(fd.v) or exists (select 1 from sync.item_project ip \
                   join knobas.source_config s on s.id = ip.source_id and s.kind = ip.adapter_kind \
                   where ip.entity_id = i.entity_id and ",
                knobas_core::project_chain_has!("ip.path", "fd.v"),
                "))"
            ),
        ),
        (
            FieldKey::Status,
            concat!("lower(", stored_field_of!("status_name"), ") = any(fd.v)"),
        ),
        (
            FieldKey::IssueType,
            concat!("lower(", field_of!("issue_type"), ") = any(fd.v)"),
        ),
        (
            FieldKey::Priority,
            concat!("lower(", field_of!("priority"), ") = any(fd.v)"),
        ),
        (
            FieldKey::Assignee,
            concat!("lower(", stored_field_of!("assignee"), ") = any(fd.v)"),
        ),
        (
            FieldKey::Label,
            concat!(
                "exists (select 1 from ",
                list_of!("labels"),
                " l where lower(l.value) = any(fd.v))"
            ),
        ),
        // The walk `sprint:` made of every ticket before its card held
        // the sprints' states.
        (
            FieldKey::Sprint,
            concat!(
                "exists (select 1 from ",
                list_of!("sprint_state"),
                " l where lower(l.value) = 'active')"
            ),
        ),
        (
            FieldKey::Assigned,
            concat!(
                "(lower(",
                stored_field_of!("assignee"),
                ") = any(fd.v) and i.item_updated_at >= fd.t - make_interval(days => fd.n))"
            ),
        ),
    ]
};

/// The ids of every asset `under:` names and of every asset beneath one, at
/// any depth: a parenthesised subquery over `ud.v`, the lowercased values.
///
/// **Walked down from the named assets, per query, over `parent_id`** -- the
/// column ADR-0014 makes an asset's parent, and the one a move writes. Not
/// over `path_text`: that is a line of *names* for a reader, two siblings may
/// share a name, and a name in it says nothing about which asset it was. And
/// not kept anywhere: a move changes what this returns on the next keystroke
/// because there is nothing to go stale.
///
/// An asset answers to its **name**, exactly and ignoring case (spec #591),
/// and the walk starts *at* it, so the asset itself is in the set -- as the
/// mirror returns a parent it holds. `union`, not `union all`: the store
/// refuses a move that makes a cycle, and this terminates even if a row ever
/// got one some other way. It reads `ud.v` and nothing of the outer row, so
/// it is one walk per statement and not one per asset. Measured on
/// `testing::seed_estate`'s upper bound (3,303 assets, 1,500 routes) with a
/// site named by `under:`: all 1,601 rows of its subtree in 13 ms at p90, and
/// 18 ms with a word beside the filter (#600).
///
/// What an asset answers to is spelled twice, here and in
/// the asset arm of `crate::under`'s `parent_names!`, through which
/// `sql::parent_positions` reports a value no asset is called as an unknown token. Change
/// one and the other must follow.
macro_rules! estate_subtree {
    () => {
        concat!(
            "(with recursive sub(id) as (",
            "select x.id from knobas.asset x where lower(x.name) = any(ud.v)",
            " union select c.id from knobas.asset c join sub on c.parent_id = sub.id",
            ") select sub.id from sub)"
        )
    };
}

/// The Builds frame a mirrored row's kind declares (`pipeline`, `run`), or
/// null; `$decl` holds the declarations and the row is `i`.
macro_rules! mirror_frame {
    ($decl:literal) => {
        concat!(
            "(",
            $decl,
            "::jsonb #>> array[i.source_id, i.kind, 'frame'])"
        )
    };
}

/// A mirrored row's path line (#2422): a pipeline's chain of groups, its
/// project and the projects above it joined by ` › ` as the Builds view and
/// a set's member row draw it (`group_path`), else the parent chain its kind
/// declares (`knobas_core::path_line_read!`), the line every other row draws.
#[macro_export]
#[doc(hidden)]
macro_rules! mirror_path {
    ($decl:literal) => {
        concat!(
            "(case when ",
            $crate::corpus::mirror_frame!($decl),
            " = 'pipeline' then coalesce((select string_agg(btrim(e.elem #>> c.entry_segs), \
             ' \u{203a} ' order by e.ord) from ",
            knobas_core::declared_list_candidates!($decl, "group_path"),
            " c cross join lateral jsonb_array_elements(case when jsonb_typeof(i.payload #> c.at_segs) \
             = 'array' then i.payload #> c.at_segs else '[]'::jsonb end) with ordinality as e(elem, ord) \
             where jsonb_typeof(e.elem #> c.entry_segs) = 'string' \
               and nullif(btrim(e.elem #>> c.entry_segs), '') is not null), ",
            knobas_core::path_line_read!($decl),
            ") else ",
            knobas_core::path_line_read!($decl),
            " end)"
        )
    };
}

/// A mirrored row's state (#2422): a pipeline's is its newest run's, read
/// from the head of its range of `sync.item_pipeline` as the Builds view and
/// a set's member rows read it (`knobas_core::newest_runs!`), and its own
/// declared state when it has no run that carries one; every other row's is
/// its own (`knobas_core::declared_state!`).
#[macro_export]
#[doc(hidden)]
macro_rules! mirror_state {
    ($decl:literal) => {
        concat!(
            "(case when ",
            $crate::corpus::mirror_frame!($decl),
            " = 'pipeline' then coalesce((select st.state from (select i.source_id, ",
            knobas_core::declared_string!($decl, "pipeline"),
            " as pkey, (select sc.kind from knobas.source_config sc where sc.id = i.source_id) \
             as adapter_kind) pl cross join lateral (select ",
            knobas_core::declared_state!($decl),
            " as state from ",
            knobas_core::newest_runs!("pl", "1"),
            " n join sync.item i on i.entity_id = n.entity_id) st), ",
            knobas_core::declared_state!($decl),
            ") else ",
            knobas_core::declared_state!($decl),
            " end)"
        )
    };
}
/// A walk of the row `i`'s payload, `$walk`, answered from its stored list
/// row where it has one (`sync.item_row`, migration `0081`): `$column` of
/// the row under the key the declarations `$decl` give `i`'s source and
/// kind (`sync.row_key`, as `knobas_core::row_keys!` computes it a
/// statement), and `$walk` itself where there is none -- an item not filled
/// yet, declarations the database never stored. A stored column is the
/// payload macro's answer under that key (`knobas-app`'s
/// `tests/it/item_row.rs`), so the two halves agree.
///
/// A subquery probed by the row's id, one row always: the detail stage
/// draws a page of fifty, and each walk was 0.13 ms and 0.18 ms a row for
/// the path and the state. The key is `knobas_core::row_key_of!`, the
/// function's text and not a call of it, so the statement keeps its
/// parallel match stage.
macro_rules! stored_row_or {
    ($decl:literal, $column:literal, $($walk:tt)+) => {
        concat!(
            "(select case when rw.entity_id is null then ",
            $($walk)+,
            " else rw.",
            $column,
            " end from (select ",
            $decl,
            "::jsonb #> array[i.source_id, i.kind] as declared) rk \
               left join sync.item_row rw on rw.entity_id = i.entity_id \
                and rw.paths_key = ",
            knobas_core::row_key_of!("rk.declared"),
            ")"
        )
    };
}

/// [`mirror_path!`], with the row's own path line read off its stored list
/// row where it has one ([`stored_row_or!`]): what the launcher's detail
/// stage reads. A pipeline's chain of groups is still its payload's, a
/// handful of rows a page.
macro_rules! mirror_path_stored {
    ($decl:literal) => {
        concat!(
            "(case when ",
            $crate::corpus::mirror_frame!($decl),
            " = 'pipeline' then coalesce((select string_agg(btrim(e.elem #>> c.entry_segs), \
             ' \u{203a} ' order by e.ord) from ",
            knobas_core::declared_list_candidates!($decl, "group_path"),
            " c cross join lateral jsonb_array_elements(case when jsonb_typeof(i.payload #> c.at_segs) \
             = 'array' then i.payload #> c.at_segs else '[]'::jsonb end) with ordinality as e(elem, ord) \
             where jsonb_typeof(e.elem #> c.entry_segs) = 'string' \
               and nullif(btrim(e.elem #>> c.entry_segs), '') is not null), ",
            stored_row_or!($decl, "path", knobas_core::path_line_read!($decl)),
            ") else ",
            stored_row_or!($decl, "path", knobas_core::path_line_read!($decl)),
            " end)"
        )
    };
}

/// [`mirror_state!`], with each declared state read off the stored list row
/// of the item it is of, the row's own or its pipeline's newest run's,
/// where that item has one ([`stored_row_or!`]).
macro_rules! mirror_state_stored {
    ($decl:literal) => {
        concat!(
            "(case when ",
            $crate::corpus::mirror_frame!($decl),
            " = 'pipeline' then coalesce((select st.state from (select i.source_id, ",
            knobas_core::declared_string!($decl, "pipeline"),
            " as pkey, (select sc.kind from knobas.source_config sc where sc.id = i.source_id) \
             as adapter_kind) pl cross join lateral (select ",
            stored_row_or!($decl, "state", knobas_core::declared_state!($decl)),
            " as state from ",
            knobas_core::newest_runs!("pl", "1"),
            " n join sync.item i on i.entity_id = n.entity_id) st), ",
            stored_row_or!($decl, "state", knobas_core::declared_state!($decl)),
            ") else ",
            stored_row_or!($decl, "state", knobas_core::declared_state!($decl)),
            " end)"
        )
    };
}

pub(crate) use mirror_frame;

/// The synced mirror: M1's only corpus.
///
/// **`sync.live_item`, never `sync.item`.** Migration `0002` made the tombstone
/// filter structural precisely so that no query has to remember the join to
/// `knobas.entity`; reading the base table would put items a source deleted
/// back in the launcher. Migration `0012` put the *disabled-source* filter in
/// the same place for the same reason (issue #202), so reading the base table
/// now also puts back items from a source the user switched off.
pub const LIVE_ITEM: Corpus = Corpus {
    relation: "sync.live_item i join sync.item_search sx on sx.entity_id = i.entity_id",
    entity_id: "i.entity_id",
    kind: "i.kind",
    source_id: "i.source_id",
    title: "i.title",
    // Three names, stored by `0056`: the title, the text after its last `/`
    // (#621, null without one), and a ticket's key (#1174), the id past its
    // namespace as `0048` indexes it and `sql::ids_sql` reads it --
    // `jira:PAY-231` is `PAY-231`, null for every other kind. The key is why
    // `PAY-231` ranks the ticket PAY-231 above PAY-2310, which matches the
    // same words with its last one as a prefix. A null half is "not named by
    // it", which `coalesce` makes false before `named desc` can sort it first.
    named: Some(
        "coalesce(i.title_words = q.words or i.title_tail_words = q.words \
         or i.key_words = q.words, false)",
    ),
    // The row's vector and its weight-A half, from the narrow table that
    // keeps a copy of each (`sync.item_search`, migration `0077`): the match
    // and the rank read the value `sync.item.fts` holds, without fetching it
    // from beside the payload and the body.
    fts: "sx.fts",
    title_fts: Some("sx.fts_a"),
    // The words alone: a page's Docs-search marks never reach an excerpt (#860).
    headline_text: concat!(
        "i.title || ' — ' || ",
        knobas_core::body_text_shown!("i.body_text")
    ),
    // A pipeline's preview is its stored latest run log (#2431, `0067`),
    // every other row's its body, the Docs marks kept for the places.
    excerpt: "coalesce((select pl.body from sync.pipeline_log pl where pl.pipeline_id = i.entity_id), i.body_text)",
    excerpt_line: "(select pl.first_line from sync.pipeline_log pl where pl.pipeline_id = i.entity_id)",
    unless: None,
    drawn_as_mirror: false,
    author: Some("i.author"),
    updated_at: "i.item_updated_at",
    synced_at: "i.synced_at",
    // The page's path lines and state chips, off each row's stored list row
    // where it has one (`sync.item_row`, migration `0081`): fifty walks of a
    // payload a keystroke otherwise, about 15 ms of it.
    path: mirror_path_stored!("pd.d"),
    state: mirror_state_stored!("pd.d"),
    cell: "i.key_cell",
    scope: None,
    under: Some(
        "i.entity_id in (select ip.entity_id from sync.item_parent ip \
          join sync.item x on x.entity_id = ip.entity_id \
          join knobas.source_config s on s.id = x.source_id and s.kind = ip.adapter_kind \
          where lower(ip.name) = any(ud.v))",
    ),
    fields: LIVE_ITEM_FIELDS,
    fields_carded: LIVE_ITEM_FIELDS_CARDED,
    matched: None,
};

/// The mirror as a ticket board that reads the cards alone sees it
/// (`knobas_core::mini_board::CardsStatement::carded`, migration `0089`):
/// [`LIVE_ITEM`], its row `i` the card's (id, source, kind, title, date) and
/// its card `crd`, its keys [`LIVE_ITEM_FIELDS_CARD_ONLY`] and its author,
/// which no card holds, read off the mirror row by its key where `by:` asks.
/// Only `crate::sql::board_sql` reads it.
pub(crate) const LIVE_ITEM_CARD: Corpus = Corpus {
    author: Some("(select ax.author from sync.item ax where ax.entity_id = i.entity_id)"),
    fields: LIVE_ITEM_FIELDS_CARD_ONLY,
    fields_carded: LIVE_ITEM_FIELDS_CARD_ONLY,
    ..LIVE_ITEM
};

/// The mirror for the launcher's **match stage** (the broad-keys pass,
/// 2026-11-13): `sync.item_search` and nothing else. Each matched row's kind,
/// source, date and the words it is named by are columns beside its vector
/// (migration `0084`), and a row is live when it is not one of the withdrawn
/// entities and its source is not switched off, both read once a statement:
/// `sync.live_item`'s two tests, as `knobas_core::live_by_exclusion!` spells
/// them.
///
/// One letter under *Everything* matched 35,232 of 39,770 rows and fetched
/// each one's row of `sync.item` and of `knobas.entity` by its key, 3 µs of
/// the 7 a match cost.
///
/// **Only of a mirror whose every copy holds the six columns.** A copy
/// written before `0084` holds none until the fill reaches it, and read here
/// its row would have no kind and match nothing. [`mirror`] says which the
/// database is, and hands out [`LIVE_ITEM_FILLED`] or [`LIVE_ITEM`].
///
/// **The author** is a column of the copy since migration `0122`, read here
/// only of a mirror whose every copy holds its item's ([`Stored::authors`]):
/// until then [`mirror`] hands out [`LIVE_ITEM_FILLED_UNAUTHORED`].
///
/// **The ticket keys** are [`LIVE_ITEM_FIELDS`] (#3110). Each tests a row's id,
/// source, kind and date, which the copy holds, against the values the database
/// stored, read once a statement. `crate::sql` hands them the copy's row as `i`,
/// the name they read it by. Only a row whose kind declares the key's path and
/// that has no stored value under these declarations is read in `sync.item`.
///
/// **What it cannot answer.** It has no title text and no parents, so a query
/// with `name:`, `under:` or `reach:` is matched through [`LIVE_ITEM`]'s own
/// relation, as before (`crate::sql`'s match stage decides).
pub const LIVE_ITEM_MATCH: Corpus = Corpus {
    relation: "sync.item_search sx",
    entity_id: "sx.entity_id",
    kind: "sx.kind",
    source_id: "sx.source_id",
    title: "null::text",
    named: Some(
        "coalesce(sx.title_words = q.words or sx.title_tail_words = q.words \
         or sx.key_words = q.words, false)",
    ),
    fts: "sx.fts",
    title_fts: Some("sx.fts_a"),
    headline_text: "null::text",
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: Some("sx.author"),
    updated_at: "sx.item_updated_at",
    synced_at: "null::timestamptz",
    path: "null::text",
    state: "null::jsonb",
    cell: "null::text",
    scope: Some(knobas_core::live_by_exclusion!("sx")),
    under: None,
    fields: LIVE_ITEM_FIELDS,
    fields_carded: &[],
    matched: None,
};

/// The mirror for **a word's first characters** (one, the one-letter pass,
/// 2026-11-15; two and three, the two-letters pass, 2026-11-16):
/// `sync.item_initial` (migrations `0093` and `0094`), one row for each
/// first character, first two and first three of the words a mirror row is
/// named by, in the order such an answer is given in.
/// `crate::sql::letter_sql` reads each kind's first rows off its index and
/// stops, so its liveness is two probes a row read
/// (`knobas_core::live_by_key!`) and no set built for the statement.
///
/// **What it cannot answer.** It holds a row's kind, source and date and no
/// more, not the author [`LIVE_ITEM_MATCH`] has: a query with `by:`, `name:`,
/// `under:`, `reach:` or a ticket key is not asked of it.
pub const LIVE_ITEM_INITIAL: Corpus = Corpus {
    relation: "sync.item_initial sx",
    // The stored characters hold neither.
    author: None,
    fields: &[],
    scope: Some(knobas_core::live_by_key!("sx")),
    ..LIVE_ITEM_MATCH
};

/// A mirror row **a walk of its kind's newest rows tests** (the long-words
/// pass, 2026-11-16; `crate::sql::broad_sql`): the search copy read by its
/// key for each row the empty start's index gives (`sync.item_initial`,
/// migration `0095`). The walk stops at a kind's tenth match, so its
/// liveness is two probes a row that matched (`knobas_core::live_by_key!`)
/// and no set built for the statement, as [`LIVE_ITEM_INITIAL`]'s is.
pub const LIVE_ITEM_WALKED: Corpus = Corpus {
    scope: Some(knobas_core::live_by_key!("sx")),
    // No walk is made with a ticket key (`crate::sql`'s `asks_narrowly`).
    fields: &[],
    ..LIVE_ITEM_MATCH
};

/// A mirror row **the picker chose** (the fuzzy-search decisions,
/// 2026-11-19, D8; `crate::sql::picked_sql`): `sync.item` read by its key,
/// live by two probes a row (`knobas_core::live_by_key!`), every filter
/// answered off the row itself as [`LIVE_ITEM`] answers it. No `fts`: the
/// picker's names are the match.
pub(crate) const LIVE_ITEM_PICKED: Corpus = Corpus {
    relation: "sync.item i",
    scope: Some(knobas_core::live_by_key!("i")),
    matched: None,
    ..LIVE_ITEM
};

/// The mirror for **a browse**, a filter and no word (#3150): a row of `sync.item`,
/// with no join the planner could choose. Every filter is asked of the row as
/// [`LIVE_ITEM`] asks it. Its scope:
///
/// * It is not one of the withdrawn entities, and its source is not switched off
///   (`knobas_core::live_by_exclusion!`).
/// * Its source does not keep its kind out of search. Nothing else would leave it
///   out: such an item has no search copy (migration `0116`), so a relation that
///   joins the copy never holds it.
/// * Its source has a configuration, or it has a copy. A source removed with its
///   items kept has no declaration that names it any more, and the items it kept
///   out have no copy still. They alone are asked for one, and under an `or` the
///   planner can't make a join of it. One case is left: a source added again under
///   the id of a removed one, by an adapter that keeps no such kind out. The old
///   items are then counted and not drawn, until a sync changes their words.
///
/// The withdrawn entities, the sources and the kinds are each a set read once a
/// statement.
///
/// Through [`LIVE_ITEM`]'s relation each item was joined to its copy and to its
/// entity. The planner chose both joins by the size of their files, and on a mirror
/// that had held expired items it probed an index of each for every item: about
/// 190,000 buffers for `in:tc`, 26,668 rows, where this reads 5,500.
///
/// **What it cannot survive** (Fable's ruling of 2026-12-20, #3150): `sync.item`
/// with no page marked all visible, in a file that held far more items than it does.
/// No index then answers alone, and the planner reads the whole table, 50,000
/// buffers for 100,000 items that were 300,000. A pass that deleted expired items
/// leaves it so until its vacuum. A full sync, which stamps every row, leaves it so
/// until enough rows are dead for a vacuum to come due, and the searches after the
/// sync clear the dead ones away (#3172). A browse with a ticket key few items hold reads up to two and a half
/// times there what it read through [`LIVE_ITEM`].
///
/// **What a browse of few items pays** is the set of withdrawn entities, read whole
/// as soon as one row is asked whether it is live. For an author with 33 items that
/// is more than the probes it replaced: after such a pass 1,403 buffers for 1,217,
/// and 3,036 for 1,345 before its vacuum. Beside 200,000 expired items, until the
/// pass deletes them, it is 2,000 for 1,278, and 45 ms for 11. The set is what to
/// make cheaper if sources ever withdraw that many, not one filter.
///
/// Its words ([`Corpus::fts`], [`Corpus::named`]) are [`LIVE_ITEM`]'s and name a
/// relation that is not here: only a statement with no word may read it.
pub(crate) const LIVE_ITEM_BROWSED: Corpus = Corpus {
    relation: "sync.item i",
    scope: Some(concat!(
        knobas_core::live_by_exclusion!("i"),
        "
         and (i.source_id, i.kind) not in (select u.source_id, u.kind
                                             from sync.unsearchable_kinds() u
                                            where u.kind is not null)
         and (i.source_id in (select c.id from knobas.source_config c)
              or exists (select from sync.item_search sx where sx.entity_id = i.entity_id))"
    )),
    ..LIVE_ITEM
};

/// [`LIVE_ITEM`] on a mirror whose every search copy holds its six columns
/// (migration `0084`): the same rows, its match stage read off the copy alone
/// ([`LIVE_ITEM_MATCH`]). What [`mirror`] hands out once every copy holds its
/// author too (`0122`).
pub const LIVE_ITEM_FILLED: Corpus = Corpus {
    matched: Some(&LIVE_ITEM_MATCH),
    ..LIVE_ITEM
};

/// [`LIVE_ITEM_FILLED`] while the copies' authors are not all filled (migration
/// `0122`), and for authors who wrote [`Written::Few`] items: the same, but a
/// query with an author is matched through [`LIVE_ITEM`]'s own relation.
pub const LIVE_ITEM_FILLED_UNAUTHORED: Corpus = Corpus {
    matched: Some(&LIVE_ITEM_MATCH_UNAUTHORED),
    ..LIVE_ITEM
};

/// [`LIVE_ITEM_MATCH`] for a search that does not ask the copy for an author
/// ([`LIVE_ITEM_FILLED_UNAUTHORED`] says when).
const LIVE_ITEM_MATCH_UNAUTHORED: Corpus = Corpus {
    author: None,
    ..LIVE_ITEM_MATCH
};

/// The mirror as a search reads it on this database now: [`LIVE_ITEM_FILLED`]
/// where every row of `sync.item_search` holds its six columns and its author,
/// [`LIVE_ITEM_FILLED_UNAUTHORED`] while the authors are still to fill, and
/// [`LIVE_ITEM`], the read before `0084`, while a row written before that
/// migration is still unfilled (bring-up fills both in the background,
/// `knobas_core::item_search::fill`).
///
/// One probe of `item_search_unfilled_idx`, which holds the unfilled rows
/// and so, on a filled mirror, nothing, and one of the authors' mark. **A row
/// never goes back**: the triggers write all seven with every copy they write, so a mirror
/// found filled stays filled, and a statement built on this answer reads a
/// mirror at least as filled as the one asked.
///
/// # Errors
///
/// [`sqlx::Error`] if the probe fails.
pub async fn mirror(pool: &sqlx::PgPool) -> Result<&'static Corpus, sqlx::Error> {
    Ok(stored(pool).await?.mirror)
}

/// What the database holds of the mirror's stored reads, as a search finds
/// it now: one round trip, three probes.
#[derive(Clone, Copy)]
pub struct Stored {
    /// The mirror as the match stage reads it: [`mirror`]'s answer.
    pub mirror: &'static Corpus,
    /// Whether every item has its rows of `sync.item_initial`, the first
    /// characters of its names and its row under none (migrations `0093` to
    /// `0095`): the table is marked whole. Bring-up fills it in the
    /// background (`knobas_core::item_initial::fill`), and until it has, a
    /// word's first characters and a word many rows hold are ranked as they
    /// were before `0093`. **No item goes back**: the triggers write a new
    /// item's rows with it, so a table found whole stays whole.
    pub names: bool,
    /// Whether a search with an author may ask the copy for it: every copy holds
    /// its item's (migration `0122`), the fill behind the app having passed and
    /// marked the table (`knobas_core::item_search::fill`). Until it has, and for
    /// authors who wrote little ([`Self::by_their_items`]), such a search reads the
    /// mirror's own rows. **No copy goes back**: every writer
    /// of the copy writes the author.
    pub authors: bool,
}

impl Stored {
    /// Whether the launcher's bounded reads may run: every search copy
    /// filled, which they match through, and every item's first characters
    /// stored, which they are ordered by.
    #[must_use]
    pub fn whole(&self) -> bool {
        self.names && self.mirror.relation_is_narrowed()
    }

    /// The same mirror for a search whose authors wrote few items: read as it is
    /// before its copies hold an author.
    #[must_use]
    pub fn by_their_items(self) -> Self {
        Self {
            mirror: if self.mirror.relation_is_narrowed() {
                &LIVE_ITEM_FILLED_UNAUTHORED
            } else {
                self.mirror
            },
            authors: false,
            ..self
        }
    }
}

/// [`Stored`] of this database now.
///
/// # Errors
///
/// [`sqlx::Error`] if the probe fails.
pub async fn stored(pool: &sqlx::PgPool) -> Result<Stored, sqlx::Error> {
    let (unfilled, names, authors): (bool, bool, bool) = sqlx::query_as(
        "select exists (select from sync.item_search where kind is null), \
                exists (select from sync.item_initial_whole), \
                exists (select from sync.item_search_author_whole)",
    )
    .fetch_one(pool)
    .await?;
    Ok(Stored {
        mirror: if unfilled {
            &LIVE_ITEM
        } else if authors {
            &LIVE_ITEM_FILLED
        } else {
            &LIVE_ITEM_FILLED_UNAUTHORED
        },
        names,
        authors,
    })
}

/// What the named authors' own items say of how a search with them is read
/// (#3110).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// No item is theirs, a name nobody has: the answer is empty.
    Nothing,
    /// No more than the bound: the mirror's own rows answer, where the planner
    /// can start from the authors' items (`item_author_idx`).
    Few,
    /// More than the bound: the search copy answers, off the word's index.
    Many,
}

/// The most items the named authors can have written together and still be read off
/// the mirror ([`Written::Few`]). More are asked of the search copy.
///
/// Up to here the mirror's read is the cheaper one for every word but the rarest,
/// and this is the most the count costs for each name, where no vacuum has marked
/// the items' pages since they were written (Fable's ruling of 2026-12-19, with the numbers in
/// `docs/decisions/2026-12-18-a-word-with-an-author.md`). **It decides a cost and
/// no answer**, as long as it is no more than [`crate::sql::RANKED_WHOLE`]: up to
/// that many matches are ranked whole off either.
pub const WRITTEN_FEW: u32 = 500;
const _: () = assert!(WRITTEN_FEW <= crate::sql::RANKED_WHOLE);

/// How many items the names in `$1` wrote, each counted no further than one past
/// `$2`: [`written`]'s read, entries of `item_author_idx` and nothing else.
///
/// **The two comparisons and the `order by` are what keep it there.** As
/// `author = any(...)` the planner takes `@me`, a third of the rows, for a table
/// scan that would meet its limit soon. An equality makes the order redundant and
/// drops it. A range does not, and the index alone gives it without reading
/// everything first (`crate::coverage`'s walk has the same reason).
///
/// **The limit is a subquery so that the planner does not see its size.** The
/// name is not known to it either, so it expects a fixed 0.5 % of the table in
/// the range: 500 rows of 100,000. Beside a limit of 501 in the open that is a
/// read with nothing to cut, and on pages a sync had just written it took every
/// row the author has and sorted them, 16,694 buffers for `@me`. Of a limit it
/// can't read it expects a tenth of the rows, whatever the table holds, and
/// only a walk of the index in order gives a tenth for less than the whole.
pub const WRITTEN_SQL: &str = "\
select count(*) from unnest($1::text[]) a(name) \
 cross join lateral (select from sync.item i \
                      where i.author >= a.name and i.author <= a.name \
                      order by i.author limit (select $2::bigint + 1)) own";

/// How much `authors` wrote, counted no further than one past `bound`.
///
/// The search copy holds the author and no index of it, so it is read from the
/// word's rows: right for `@me`, whose items are a large part of the mirror, and
/// 12,000 buffers for a mistyped name beside a word 5,000 rows hold, where that
/// name's own items, none, took 2,200 (#3110). **Few items are few matches**: a
/// query can hold no more rows than its authors wrote, so within
/// [`WRITTEN_FEW`] it is ranked whole by ruling 2 of 2026-11-16, off the mirror as
/// off the copy, with the same answer.
///
/// # Errors
///
/// [`sqlx::Error`] if the read fails.
pub async fn written(
    pool: &sqlx::PgPool,
    authors: &[String],
    bound: u32,
) -> Result<Written, sqlx::Error> {
    let counted: i64 = sqlx::query_scalar(WRITTEN_SQL)
        .bind(authors)
        .bind(i64::from(bound))
        .fetch_one(pool)
        .await?;
    Ok(match counted {
        0 => Written::Nothing,
        n if n <= i64::from(bound) => Written::Few,
        _ => Written::Many,
    })
}

/// [`LIVE_ITEM`] as it read the mirror before migration `0077`: the row's
/// own `sync.item.fts` for the match and the rank, filtered per match under
/// *Titles*, and each drawn row's path line and state walked out of its
/// payload, as they were before the detail stage took `sync.item_row`. No
/// search reads it. `tests/it/item_search.rs` holds [`LIVE_ITEM`]'s answers
/// to its answers, and `tests/it/state_chip.rs` its drawn rows to its.
#[cfg(any(test, feature = "test-util"))]
pub const LIVE_ITEM_UNSTORED: Corpus = Corpus {
    relation: "sync.live_item i",
    fts: "i.fts",
    title_fts: None,
    path: mirror_path!("pd.d"),
    state: mirror_state!("pd.d"),
    matched: None,
    ..LIVE_ITEM
};

/// [`LIVE_ITEM`] with its ticket keys read row by row
/// ([`LIVE_ITEM_FIELDS_PROBED`]), the reference `sql::ids_sql_probed` builds
/// over. No search reads it.
#[cfg(any(test, feature = "test-util"))]
pub const LIVE_ITEM_PROBED: Corpus = Corpus {
    fields: LIVE_ITEM_FIELDS_PROBED,
    fields_carded: &[],
    matched: None,
    ..LIVE_ITEM
};

/// Notes: the corpus of the first kind knobas **owns** rather than mirrors.
///
/// Written for M1 as the M4 asset corpus in miniature and shipped in M2 (#46)
/// once there was a write path behind it. It stands in for M4's assets
/// precisely because of what it is *not*: its `kind` and `source_id` are not
/// columns but constants, its ids live in their own namespace, and its
/// `headline_text` composes two columns that are not the row's title. A corpus
/// that needed the builder to grow a branch would need it for one of exactly
/// those reasons -- and this one needed none, which is what
/// `tests/it/corpus_seam.rs` runs rather than asserts.
///
/// **The excerpt is markdown source.** `body_md` is what the user typed,
/// `[[refs]]` and `#` headings included, and [`crate::snippet`] hands it on as
/// [`Segment`](crate::types::Segment) text with a `hit` flag. That is the
/// standing rule, not a note-specific one: the renderer prints `segment.text`
/// as text and never as markup (roadmap §4 gotcha 7). Notes make it harder to
/// forget, because markdown in a search row *looks* like something to render.
///
/// No `scope`. A deleted note's `knobas.note` row is gone
/// (`knobas_core::note::delete` removes the body and tombstones the entity), so
/// there is nothing to filter out -- unlike the mirror, where the row survives
/// its tombstone and `sync.live_item` is what hides it.
pub const NOTE: Corpus = Corpus {
    relation: "knobas.note n",
    entity_id: "n.id",
    kind: "'note'",
    source_id: "'note'",
    title: "n.title",
    named: None,
    fts: "n.fts",
    title_fts: None,
    headline_text: "n.title || ' — ' || n.body_md",
    // A note is the user's own; there is no author column and no author to
    // filter by, so an author filter must exclude this corpus entirely rather
    // than be silently dropped for it.
    excerpt: "n.body_md",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "n.updated_at",
    // A local table is never behind itself: what knobas holds *is* the source.
    synced_at: "n.updated_at",
    // A note sits nowhere: it is knobas' own, it has no source to be nested
    // inside, and there is no payload to read ancestors out of. `null::text`
    // and not an empty string -- absence is the ADR-0007 miss, and an empty
    // string would draw an empty path line on every note in the launcher.
    path: "null::text",
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    // A note is knobas' own and sits inside nothing (see `path`), so it is
    // beneath no parent `under:` could name.
    under: None,
    // Knobas' own rows carry none of a ticket's fields.
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// Assets: the estate, and the corpus this module's own docs designed (#428).
///
/// The design above is built here almost verbatim, and the two places it is
/// *not* are worth naming.
///
/// **`path` is a column, not a payload read.** [`Corpus::path`] says the only
/// expression allowed there is `path_line_read!`, and that rule is about
/// records whose ancestry is buried in an adapter's payload (ADR-0007). An
/// asset's ancestry is `knobas.asset.parent_id` -- knobas' own tree, kept by
/// knobas' own store -- so `path_text` *is* the answer that read approximates
/// elsewhere, maintained on create, rename and move by
/// `knobas_app::assets`. `nullif` because a root asset sits nowhere, and
/// absence is the miss ADR-0007 asks for: an empty string would draw an empty
/// path line under every site in the launcher.
///
/// **`props_text` is the decision `0017` deferred, made by `0019` (#436).**
/// `0017` left the column out because *"what a search for '8080' should mean is
/// a decision"*, and #436's *"searching a hostname property finds the VM"* is
/// what asks it. The answer is in the migration in full: the property
/// **values** are indexed and the **keys** are not, at weight C -- below the
/// name and below the ancestor path -- so `vm-db-01` and `8080` find the one
/// row that carries them while `hostname` and `ports`, which are schema and
/// stand on every asset of a type, find nothing. The column is *generated*
/// rather than store-maintained, which `path_text` cannot be: an ancestor path
/// needs a recursive CTE, a property bag is a column of the same row.
///
/// It joins `headline_text` as well as the index, and that pairing is the rule
/// [`Corpus::headline_text`] states rather than a second decision: a hit
/// matched on a property with nothing quotable in the excerpt is a row whose
/// reason for being there is invisible.
///
/// No `scope`, for [`NOTE`]'s reason: a deleted asset's row is gone, so there
/// is nothing to filter out. No `author` either -- an asset's `owner` is who is
/// responsible for a machine, not who wrote a sentence, and folding it into
/// `author:` would make `author:me` answer with somebody's servers.
pub const ASSET: Corpus = Corpus {
    relation: "knobas.asset a",
    entity_id: "a.id",
    kind: "'asset'",
    source_id: "'asset'",
    title: "a.name",
    named: None,
    fts: "a.fts",
    title_fts: None,
    headline_text: "a.name || ' — ' || a.path_text || ' — ' || a.props_text",
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "a.updated_at",
    // A local table is never behind itself: what knobas holds *is* the source.
    synced_at: "a.updated_at",
    path: "nullif(a.path_text, '')",
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    // Knobas' own rows declare no parent through a payload: an asset's parent
    // is its `parent_id` column (ADR-0014), read directly (#600).
    under: Some(concat!("a.id in ", estate_subtree!())),
    // Knobas' own rows carry none of a ticket's fields.
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// Routes: what an asset is reachable at, and the second corpus of the estate
/// (#432).
///
/// **The relation is a join, and that is the whole design.** A route sits
/// where the asset exposing it sits, and that path is already maintained on
/// `knobas.asset.path_text` by one writer (`knobas_app::assets`). Reading it
/// through this join rather than keeping a `path_text` of its own on
/// `knobas.route` is what keeps the number of writers of "where is this" at
/// one: a second copy would have to be rewritten by every asset rename and
/// every move, and the day it was not, a route would report a host that no
/// longer exists. [`Corpus`]' own docs allow it in as many words -- *"a corpus
/// can be a view, a join, or a table with a computed title"*.
///
/// The consequence is deliberate rather than an oversight, and it is the one
/// place this corpus differs from [`ASSET`]: a route is **shown** with its
/// path and **matched** on its own name and URL, while "hel1" finds the
/// *assets* under `hel1` and not every route exposed anywhere beneath it. That
/// is the right answer for a launcher row: a query that named a host and came
/// back with thirty routes it holds would have buried the host.
///
/// **How much of a URL is actually reachable, measured (#436).** `0018` says
/// *"`to_tsvector` lexes a URL into its host and path, so 'kuma' and '8111'
/// find the routes that carry them"*. That is true of the estate's own URLs
/// and not true in general, and the line between the two is worth having
/// written down, because it is not where anybody would guess:
///
/// | URL | lexemes |
/// |---|---|
/// | `http://127.0.0.1:8111/` | `127.0.0.1`, `8111` |
/// | `http://gitea:3000/` | `gitea`, `3000` |
/// | `http://127.0.0.1:33001/dashboard` | `127.0.0.1`, `33001/dashboard` |
/// | `https://kuma.example.test:3001/dashboard` | `kuma.example.test:3001/dashboard`, `kuma.example.test:3001`, `/dashboard` |
///
/// So it is the **path** that fuses things together, not the port: a URL that
/// ends at `/` gives the port as a lexeme of its own, which is why every one
/// of the six routes in `testenv/estate.json` is findable by the port
/// that tells it apart (ADR-0013 -- the real container is the witness, and it
/// was asked). A URL with a path folds the port into `33001/dashboard`, and a
/// *named* host with a port is one lexeme whole. Those two are reachable only
/// while the last word is still being typed, when
/// [`Parsed::prefix_last_term`](crate::Parsed) makes the query a prefix --
/// which means a hit that vanishes on the space bar -- and a path segment
/// (`dashboard`) is not reachable at any stage.
///
/// **Not fixed here, deliberately.** #436 asks that a route be found by its
/// URL, and on the estate that exists it is. Widening what `0018`'s `fts`
/// indexes is a change to a surface ratified the day before and it belongs to
/// a ticket that says so; `tests/it/corpus_seam.rs` runs both the positive and
/// the two negatives, so the boundary is a fact the next reader inherits
/// rather than one they have to measure again.
///
/// `path` is the exposing asset's own path **plus its name**, which is where
/// the route sits -- one level deeper than the asset's own answer, for the
/// reason `knobas_app::assets`' `path_below` composes the same two halves for
/// a child. No `nullif`: a route exposed by a root asset still sits *on that
/// asset*, so the path is never empty.
///
/// No `author` and no `scope`, for [`NOTE`]'s reasons: a route is knobas' own
/// and holds nothing of anybody's, and a deleted route's row is gone rather
/// than tombstoned in place.
pub const ROUTE: Corpus = Corpus {
    relation: "knobas.route r join knobas.asset ra on ra.id = r.asset_id",
    entity_id: "r.id",
    kind: "'route'",
    source_id: "'route'",
    title: "r.name",
    named: None,
    fts: "r.fts",
    title_fts: None,
    headline_text: "r.name || ' — ' || r.url",
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "r.updated_at",
    // A local table is never behind itself: what knobas holds *is* the source.
    synced_at: "r.updated_at",
    path: "case when ra.path_text = '' then ra.name else ra.path_text || ' / ' || ra.name end",
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    // A route's parent is the asset exposing it (ADR-0014): it is beneath
    // whatever that asset is beneath, and beneath the asset itself (#600).
    under: Some(concat!("r.asset_id in ", estate_subtree!())),
    // Knobas' own rows carry none of a ticket's fields.
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// A saved ticket view (#2422, `knobas.ticket_view`, migration `0035`): the
/// launcher's kind `view`, found by its name (weight A, so *Titles* finds it)
/// and by its group and its conditions (weight B). Its path line is the group
/// and the conditions as saved, `Team · #t status:open`, the group alone for a
/// view of every ticket; the row's key cell reads the group off its front.
///
/// The `tsvector` is computed in the relation and not stored: the table holds
/// a reader's views, tens of rows, and a column would be a migration for a
/// scan of a page. A view is no entity (`0035`: nothing links to one), so its
/// id is its own, the slug its address `#/tickets/<id>` carries.
pub const VIEW: Corpus = Corpus {
    relation: "(select tv.id, tv.name, tv.view_group, tv.query, tv.updated_at, \
               setweight(to_tsvector('english', tv.name), 'A') || \
               setweight(to_tsvector('english', tv.view_group), 'B') || \
               setweight(to_tsvector('english', tv.query), 'B') as fts \
               from knobas.ticket_view tv) v",
    entity_id: "v.id",
    kind: "'view'",
    source_id: "'view'",
    title: "v.name",
    named: None,
    fts: "v.fts",
    title_fts: None,
    headline_text: "v.name || ' — ' || v.view_group || ' — ' || v.query",
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "v.updated_at",
    synced_at: "v.updated_at",
    path: "v.view_group || coalesce(' · ' || nullif(btrim(v.query), ''), '')",
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    under: None,
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// A link set (#2422, `knobas.link_set`, migration `0039`): the launcher's
/// kind `set`, found by its name (weight A) and its description (weight B).
/// Its path line counts what it is: its fixed members, its patterns, and the
/// live tickets its rules apply to now, `2 items · 1 pattern · 4 tickets`,
/// the count the Sets page's *Tickets now* column draws, by the same walk
/// (`knobas_core::link_set_rule_tickets!`). The walk runs for the rows a page
/// shows and no others, since `path` is read in the detail stage.
///
/// Computed in the relation for [`VIEW`]'s reason; a set is no entity either,
/// and its id is the slug its address `#/sets/<id>` carries.
pub const SET: Corpus = Corpus {
    relation: "(select ls.id, ls.name, ls.description, ls.updated_at, \
               setweight(to_tsvector('english', ls.name), 'A') || \
               setweight(to_tsvector('english', ls.description), 'B') as fts \
               from knobas.link_set ls) s",
    entity_id: "s.id",
    kind: "'set'",
    source_id: "'set'",
    title: "s.name",
    named: None,
    fts: "s.fts",
    title_fts: None,
    headline_text: "s.name || ' — ' || s.description",
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "s.updated_at",
    synced_at: "s.updated_at",
    path: concat!(
        "(select concat_ws(' · ', ",
        "c.items || case when c.items = 1 then ' item' else ' items' end, ",
        "c.patterns || case when c.patterns = 1 then ' pattern' else ' patterns' end, ",
        "c.tickets || case when c.tickets = 1 then ' ticket' else ' tickets' end) ",
        "from (select ",
        "(select count(*) from knobas.link_set_member lm \
          where lm.set_id = s.id and lm.entity_id is not null) as items, ",
        "(select count(*) from knobas.link_set_member lm \
          where lm.set_id = s.id and lm.query is not null) as patterns, ",
        "(with recursive rules(n, rule, kind, value) as (",
        "select 0, lr.position, lr.kind, lr.value from knobas.link_set_rule lr \
         where lr.set_id = s.id), ",
        knobas_core::link_set_rule_tickets!(),
        " select count(distinct li.entity_id) from rule_ticket rt \
          join sync.live_item li on li.entity_id = rt.id and li.kind = 'ticket') as tickets",
        ") c)"
    ),
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    under: None,
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// The lists a reader saved (#2423, spec #2419 story 13), as kind `list`:
/// what `#l` answers.
///
/// A list is no entity -- it has no `knobas.entity` row and no address -- so
/// its id is the slug `rename_smart_list` and `delete_smart_list` take, and the
/// kind tells it from anything else's id. Its **path line is its own text**,
/// the query Enter puts back into the box; `state` is filled after the
/// statement, by `Searcher::search`, for a text today's grammar refuses
/// (`saved::check`).
///
/// No migration and no index: `fts` is computed in the derived table, the
/// name at weight A (what *Titles* reads) and the text at B, because the
/// table holds at most [`crate::saved::MAX_SAVED_LISTS`] rows.
pub const SAVED_LIST: Corpus = Corpus {
    relation: "(select s.id, s.label, s.query, s.updated_at, \
                setweight(to_tsvector('english', s.label), 'A') || \
                setweight(to_tsvector('english', s.query), 'B') as fts \
                from knobas.smart_list s) l",
    entity_id: "l.id",
    kind: "'list'",
    source_id: "'list'",
    title: "l.label",
    named: None,
    fts: "l.fts",
    title_fts: None,
    headline_text: "l.label || ' — ' || l.query",
    // The reader's own, as a note is.
    excerpt: "null::text",
    excerpt_line: "null::bigint",
    unless: None,
    drawn_as_mirror: false,
    author: None,
    updated_at: "l.updated_at",
    synced_at: "l.updated_at",
    path: "l.query",
    state: "null::jsonb",
    cell: "null::text",
    scope: None,
    under: None,
    fields: &[],
    fields_carded: &[],
    matched: None,
};

/// A pipeline found by its latest run log (#2431, spec #2419): the words a
/// build printed answer the pipeline, never the run (#2422 keeps runs out of
/// the launcher). One row per pipeline in `sync.pipeline_log` (migration
/// `0067`, written by `knobas_sync::pipeline_logs`), joined to the pipeline's
/// live row, so the hit is the pipeline as [`LIVE_ITEM`] draws it: its name,
/// its chain of groups, its newest run's state.
///
/// **One hit per pipeline.** A pipeline whose own row matches is
/// [`LIVE_ITEM`]'s, and this corpus leaves it out (`unless`); its excerpts
/// are still the log's, because [`LIVE_ITEM`]'s `excerpt` reads the stored
/// log first. **Never of a kind its source keeps out of search** (#3166): such a
/// pipeline has no search copy (migration `0116`), which the relation joins for
/// that alone. **Never under *Titles*:** the log is lexed with no weight, so
/// the weight-A filter matches nothing here.
pub const PIPELINE_LOG: Corpus = Corpus {
    relation: "sync.pipeline_log pl join sync.live_item i on i.entity_id = pl.pipeline_id \
               join sync.item_search sx on sx.entity_id = pl.pipeline_id",
    entity_id: "i.entity_id",
    kind: "i.kind",
    source_id: "i.source_id",
    title: "i.title",
    // Its own row did not match (`unless`), so it is not named what was typed.
    named: Some("false"),
    fts: "pl.fts",
    title_fts: None,
    headline_text: "i.title || ' — ' || pl.body",
    excerpt: "pl.body",
    excerpt_line: "pl.first_line",
    unless: Some("i.fts"),
    drawn_as_mirror: true,
    author: Some("i.author"),
    updated_at: "i.item_updated_at",
    synced_at: "i.synced_at",
    path: mirror_path!("pd.d"),
    state: mirror_state!("pd.d"),
    cell: LIVE_ITEM.cell,
    scope: None,
    under: LIVE_ITEM.under,
    fields: LIVE_ITEM_FIELDS,
    // Its rows are pipelines, which have no card.
    fields_carded: &[],
    matched: None,
};

/// Every corpus the launcher searches.
///
/// One list, so a corpus cannot be added to the crate and forgotten by the
/// query. Which rows each one contributes is decided by the *filters*, not by
/// membership here: `note:` sets `kinds = ["note"]`, which the mirror's branch
/// cannot match; a `source:` chip names configured sources, which
/// [`NOTE`]'s constant `'note'` is not; and an author filter excludes a corpus
/// with no author column outright. Two things leave [`PIPELINE_LOG`] out: a
/// setting or a scope ([`searched`]), and a search with no word
/// ([`Corpus::drawn_as_mirror`]).
pub const ALL: &[&Corpus] = &[
    &LIVE_ITEM,
    &NOTE,
    &ASSET,
    &ROUTE,
    &VIEW,
    &SET,
    &SAVED_LIST,
    &PIPELINE_LOG,
];

/// [`ALL`] without [`NOTE`]: what the launcher searches while *Show notes and
/// quick capture* is off (#940, R-13a.6). The note data and commands stay
/// (D10); only the search leaves them out.
pub const WITHOUT_NOTES: &[&Corpus] = &[
    &LIVE_ITEM,
    &ASSET,
    &ROUTE,
    &VIEW,
    &SET,
    &SAVED_LIST,
    &PIPELINE_LOG,
];

/// The corpora a launcher search unions: `corpora`, less [`PIPELINE_LOG`]
/// under *Titles* (#2431), where a run log, never on screen, can match
/// nothing and would only cost the statement a branch, and where *Build
/// logs* is cleared in Settings › Search (`logs` false; the everything-search
/// decisions, D13). Compared by relation: a `const` has no one address, so
/// `std::ptr::eq` would miss it.
#[must_use]
pub fn searched(corpora: &[&'static Corpus], titles: bool, logs: bool) -> Vec<&'static Corpus> {
    corpora
        .iter()
        .copied()
        .filter(|c| !((titles || !logs) && c.relation == PIPELINE_LOG.relation))
        .collect()
}

/// What a mirror row's excerpt reads where no run log is (D13): its body,
/// the Docs marks kept for the places, as [`LIVE_ITEM`]'s excerpt reads it
/// for every row but a pipeline.
pub const LIVE_ITEM_BODY: &str = "i.body_text";

/// `corpora` with the mirror read as `mirror` reads it ([`mirror`]'s
/// answer): [`LIVE_ITEM`]'s place taken by it, every other corpus as it is.
#[must_use]
pub fn with_mirror(corpora: Vec<&'static Corpus>, mirror: &'static Corpus) -> Vec<&'static Corpus> {
    corpora
        .into_iter()
        .map(|c| {
            if c.relation == LIVE_ITEM.relation && c.unless.is_none() {
                mirror
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_leaves_the_run_logs_out_and_everything_keeps_them() {
        let has_logs =
            |corpora: &[&Corpus]| corpora.iter().any(|c| c.relation == PIPELINE_LOG.relation);
        assert!(has_logs(&searched(ALL, false, true)));
        assert!(has_logs(&searched(WITHOUT_NOTES, false, true)));
        assert!(!has_logs(&searched(ALL, true, true)));
        assert!(!has_logs(&searched(WITHOUT_NOTES, true, true)));
        assert_eq!(searched(ALL, true, true).len(), ALL.len() - 1);
        // *Build logs* cleared (D13): the log is left out under Everything too.
        assert!(!has_logs(&searched(ALL, false, false)));
        assert_eq!(searched(ALL, false, false).len(), ALL.len() - 1);
    }
}
