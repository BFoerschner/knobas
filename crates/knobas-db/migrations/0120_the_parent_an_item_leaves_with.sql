-- 0120_the_parent_an_item_leaves_with.sql -- `sync.item_leaves_with`, the
-- parent of each item whose kind declares that its items leave the mirror
-- with their parent, so a run finds the ones whose parent is gone without
-- reading a payload (#2855, ADR-0068; Björn, 2026-12-09: a migration is fine
-- when it buys speed).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- A kind may declare `leaves_with_parent`: after every run of its source,
-- knobas expires each live item of it whose parent expired or is a
-- tombstone. The parent is named by a key inside the item's payload. Such a
-- kind is the one with the most items and the largest payloads, the messages
-- an integration server keeps of its processes, and almost none of them
-- leave in a given run. Read from the payloads, 300,000 of them at 6 KB each
-- cost about 9 s in every run's transaction.
--
-- ## What is stored
--
-- One row per item of such a kind that a run has read while it was live:
--
-- * `parent_id`: its parent's entity id (`<source>:<key>`), null where the
--   item names none, so that it is not read again either.
-- * `read_at`: the item's `sync.item.changed_at` (`0113`) when it was read.
-- * `declared`: a hash of the parent declaration it was read by.
--
-- ## When it is written
--
-- The engine (`knobas_sync::expiry`) writes it after a run, in the run's
-- transaction, and nothing else does. It reads the payload of each live item
-- of the kind that has no row, or whose `read_at` or `declared` is not what
-- it would be now. `0113` moves `changed_at` on every write of an item's own
-- columns, whoever makes it, so no writer has to know of this table.
-- `read_at` is compared for being the same and never for being older:
-- `changed_at` is when the writing transaction began, so a later writer can
-- carry an earlier instant. The row of an item that left with its parent is
-- deleted as it leaves. One that left any other way keeps its row, which is
-- read only while the item is live.
--
-- ## No foreign key
--
-- A run may write the row of an item it did not write itself. With a key to
-- `sync.item`, deleting the source would take that item, wait on the run for
-- its row, and then deadlock with the run's closing cursor update, which
-- waits on the delete's lock on the source's row (#632's shape, as `0111`
-- says of its tables). So the delete takes a source's rows `skip locked`,
-- and the purge behind a run in flight takes the rest
-- (`knobas_sync::config`). Where the source goes and its items stay, there is
-- no purge, and a row a run held stays with its item. A row whose item is
-- gone makes nothing leave: the engine joins the item before it expires
-- anything.
--
-- ## The first start
--
-- Writes no row: one empty table. The first run of a source whose adapter
-- declares the flag reads each item of the kind once, in that run. A backup
-- never carries the table (the `sync` schema is not in an archive, section
-- 16.12), and the first run after a restore fills it again.

create table sync.item_leaves_with (
  entity_id text collate "C" primary key,
  source_id text        not null,
  kind      text        not null,
  parent_id text collate "C",
  read_at   timestamptz not null,
  declared  bigint      not null
);

create index item_leaves_with_source_kind_idx on sync.item_leaves_with (source_id, kind);
