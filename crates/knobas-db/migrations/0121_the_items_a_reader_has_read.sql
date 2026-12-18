-- 0121_the_items_a_reader_has_read.sql -- the marks a reader's items of an
-- adapter's page carry (#3020, ADR-0073), and what the mirror keeps of each
-- item that can carry one, so no count and no list of the unread ones reads a
-- payload (Björn, 2026-12-09: a migration is fine when it buys speed).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## What a mark is
--
-- One row of `knobas.item_read` says the reader has read an item, and what
-- they saw: `state`, what the item held at its kind's state paths, and
-- `finished`, its finished instant as written, where the kind declares one.
-- Nothing is sent to the source. An item with no row is unread, where its
-- kind declares the tone its state draws. `read_at` is the press's instant:
-- one press writes one instant, and *Undo* names it, so it takes back the
-- rows of that press and none written since.
--
-- In `knobas`, so a backup carries it. Both values are text as the record
-- says them, so a mirror filled anew after a restore is compared with the
-- marks it finds.
--
-- ## When a mark goes
--
-- At the end of a refresh, of a direct write and of a run that changed
-- something or walked the source whole, after its network work and just before
-- it commits (`knobas_sync::item_read::settle`): the mark of an item that now
-- holds another state or another finished instant, of one that became another
-- kind, of one that is a tombstone, expired or not, and, after a full sync, of
-- one the mirror does not hold.
--
-- That step and every press take one advisory lock of the source's, so a mark
-- is written either before it, and compared, or after the commit, and then of
-- what the reader saw alone: a press that waited marks no item that changed
-- while it did. The step is the last thing in
-- the run's transaction: a run stays open across its network work (contract
-- section 10.6(c)), and a press never waits for that.
--
-- ## No foreign key
--
-- `0098`'s reason, and #632's: a key to the entity would make a press wait
-- for the run that holds the item's row.
--
-- ## What is kept of each item
--
-- `sync.item_readable` has one row per live item of a kind that declares
-- what can be read: the two values a mark is compared by, and `vals`, the
-- hash of its values at the paths the kind is counted by
-- (`sync.kind_count.vals`, `0111`). The unread items of a tone and a parent
-- are then the rows of a few hashes with no mark, and the number of them is
-- `sync.kind_count.items` less the marks of the same hash, which
-- `item_read_counted_idx` answers alone.
--
-- `sync.item_readable_paths` says by which declaration a kind's rows were
-- read. Written where `sync.kind_count` is, in the same transaction and under
-- the same lock, and filled once for a kind never read or declared otherwise,
-- before a run's own transaction. No foreign key, for `0111`'s reason.
--
-- ## The first start
--
-- Writes no row: three empty tables. The first run of a source whose adapter
-- declares the tones reads each item of the kind once. No item is marked, so
-- the first count is the count the page showed before.

create table knobas.item_read (
  entity_id text collate "C" primary key,
  source_id text        not null,
  kind      text        not null,
  read_at   timestamptz not null default now(),
  state     text        not null,
  finished  text,
  vals      bigint      not null
);

create index item_read_counted_idx on knobas.item_read (source_id, kind, vals);

create table sync.item_readable_paths (
  source_id text  not null,
  kind      text  not null,
  declared  jsonb not null,
  primary key (source_id, kind)
);

create table sync.item_readable (
  entity_id text collate "C" primary key,
  source_id text   not null,
  kind      text   not null,
  state     text   not null,
  finished  text,
  vals      bigint not null
);

create index item_readable_vals_idx on sync.item_readable (source_id, kind, vals) include (entity_id);
