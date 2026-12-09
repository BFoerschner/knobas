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
-- * **Every batch of items** a run, a refresh or a direct write writes
--   moves the rows by what its items held before and after, in the
--   writer's transaction (`knobas_sync::kind_count`); so does an item that
--   expires after a run, and a refresh's tombstone.
-- * **A run whose sweep tombstoned** items nobody handed counts its
--   source's counted kinds again, in its transaction: it walked the source
--   whole, so the count costs what it read anyway.
-- * **A run, before its own transaction**, counts each kind its pages
--   draw or its nav counts that has no count under its paths (#2830), so a
--   read during the run finds it stored and never waits out the run.
-- * **A read** that finds a kind of a source never counted, or counted
--   under other paths, counts it before it answers.
-- * Removing the source deletes its rows (`knobas_sync::config::delete`),
--   and the purge a run in flight leaves behind deletes them again once that
--   run settles.
-- * A backup never carries them: the `sync` schema is not in an archive
--   (section 16.12). After a restore, the first run or read of each kind
--   counts it again.
--
-- ## No foreign keys
--
-- A run moves these rows inside its transaction, which stays open across
-- its network work (contract section 10.6(c)). A key to the source's row,
-- or from a count to its paths row, would make deleting the source wait on
-- that run's row locks, and then deadlock with the run's closing cursor
-- update, which waits on the delete's lock on the source's row (#632's
-- shape, found in #2828's review). So nothing cascades: the delete takes
-- the rows no run holds, `skip locked`, as it takes the mirror's.
--
-- ## What it costs
--
-- Nothing at the migration: two empty tables. A batch's move is the
-- readers' old statement over the batch's items, before and after; a
-- whole count is that statement over the kind, once per sweeping run
-- instead of once per read.

create table sync.kind_count_paths (
  source_id  text        not null,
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
  items     bigint not null
);

create index kind_count_source_kind_idx on sync.kind_count (source_id, kind);
