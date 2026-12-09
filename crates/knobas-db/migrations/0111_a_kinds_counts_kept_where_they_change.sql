-- 0111_a_kinds_counts_kept_where_they_change.sql -- how many live items of
-- a kind hold each combination of values at its state and parent-key
-- paths, counted where the mirror changes instead of where it is read
-- (#2828; Björn, 2026-12-09: a migration is fine when it buys speed).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- The nav's counts (#2741) and the counts the rail drawn from the mirror is
-- handed (#2826) read every live payload of a kind each time they are
-- asked. On a mirror of 500,000 processes the rail's counts took 1.8 to
-- 2.3 s and the nav's count of the kind 1.2 s, where the rail's records
-- took 0.13 to 0.22 s. Read from here they are a few rows a kind.
--
-- ## What is stored
--
-- * `sync.kind_count_paths`: per source and kind, the payload paths its
--   count is grouped by (the state candidates' paths, then each parent
--   key's path where the parent is an object and where it is a chain), as a
--   JSON array of segment arrays. A reader whose kind declares other paths
--   counts it again under its own.
-- * `sync.kind_count`: per source and kind, one row per combination of
--   values at those paths: `vals` holds one element per path, `null` where
--   the item holds nothing there and `[value]` where it does, and `items`
--   how many live items hold that combination. Values, never tones: the
--   reader's tone for a word is applied when the count is read, so a tone
--   override changes the count without a recount.
--
-- ## When it is written
--
-- * **A run** that changed the mirror (rewrote an item, tombstoned or
--   expired one) counts its source's counted kinds again, in its own
--   transaction (`knobas_sync::kind_count`).
-- * **A refresh** and a direct write move the rows of the items they wrote
--   by what each held before and after, in their own transaction.
-- * **A read** that finds a kind of a source never counted, or counted
--   under other paths, counts it before it answers.
-- * Removing the source cascades. A backup rebuilds it, never carries it:
--   the `sync` schema is not in an archive (section 16.12).
--
-- ## What it costs
--
-- Nothing at the migration: two empty tables. A count is the statement the
-- readers ran before, once per changing run instead of once per read.

create table sync.kind_count_paths (
  source_id  text        not null references knobas.source_config (id) on delete cascade,
  kind       text        not null,
  paths      jsonb       not null,
  counted_at timestamptz not null default now(),
  primary key (source_id, kind),
  constraint kind_count_paths_array_chk check (jsonb_typeof(paths) = 'array')
);

create table sync.kind_count (
  source_id text   not null,
  kind      text   not null,
  vals      jsonb  not null,
  items     bigint not null,
  foreign key (source_id, kind) references sync.kind_count_paths (source_id, kind) on delete cascade
);

create index kind_count_source_kind_idx on sync.kind_count (source_id, kind);
