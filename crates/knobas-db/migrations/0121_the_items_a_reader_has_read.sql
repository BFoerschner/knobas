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
-- one the mirror does not hold. The same is done where a kind is first read,
-- or by another declaration, for the marks no run could compare. And all marks
-- of a source go when it is removed with its items.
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
-- `sync.kind_count.items` less `knobas.item_read_count.items` of the same
-- hash.
--
-- `knobas.item_read_count` is how many marks share a hash, moved by the
-- triggers below with every statement that writes marks, so a count reads no
-- mark either, however many there are. Beside the marks in `knobas`, so a
-- backup carries the two together, and a restore, which loads both with the
-- triggers off, brings back the number it was. Every writer of marks holds the
-- advisory lock above, so none waits for another's row of it. A run that
-- walked its source whole counts that source's marks again, so a number that
-- is wrong for a reason nobody foresaw is right after the next full sync.
--
-- `sync.item_read_due` is the items whose kept row a transaction changed or
-- dropped, and those new to `sync.item_readable` that have a mark already.
-- The step that drops marks compares those alone, unless the run walked its
-- source whole or the kind is read for the first time, and empties it, so it
-- is empty wherever nothing is being written.
--
-- `sync.item_readable_paths` says by which declaration a kind's rows were
-- read. Written where `sync.kind_count` is, in the same transaction and under
-- the same lock, and filled once for a kind never read or declared otherwise,
-- before a run's own transaction. No foreign key, for `0111`'s reason.
--
-- ## The first start
--
-- Writes no row: five empty tables. The first run of a source whose adapter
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

create index item_read_source_idx on knobas.item_read (source_id, kind);

create table knobas.item_read_count (
  source_id text   not null,
  kind      text   not null,
  vals      bigint not null,
  items     bigint not null,
  primary key (source_id, kind, vals)
);

-- One function, four triggers: transition tables allow one event a trigger.
create function knobas.item_read_counted() returns trigger
language plpgsql as $fn$
begin
  if tg_op = 'TRUNCATE' then
    delete from knobas.item_read_count;
    return null;
  end if;
  if tg_op <> 'DELETE' then
    insert into knobas.item_read_count as c (source_id, kind, vals, items)
    select n.source_id, n.kind, n.vals, count(*)
      from new_rows n
     group by n.source_id, n.kind, n.vals
    on conflict (source_id, kind, vals) do update set items = c.items + excluded.items;
  end if;
  if tg_op <> 'INSERT' then
    update knobas.item_read_count c set items = c.items - o.items
      from (select r.source_id, r.kind, r.vals, count(*) as items
              from old_rows r
             group by r.source_id, r.kind, r.vals) o
     where c.source_id = o.source_id and c.kind = o.kind and c.vals = o.vals;
    delete from knobas.item_read_count c
     using (select distinct r.source_id, r.kind, r.vals from old_rows r) o
     where c.source_id = o.source_id and c.kind = o.kind and c.vals = o.vals
       and c.items <= 0;
  end if;
  return null;
end
$fn$;
create trigger item_read_counted_on_insert after insert on knobas.item_read
  referencing new table as new_rows
  for each statement execute function knobas.item_read_counted();
create trigger item_read_counted_on_update after update on knobas.item_read
  referencing old table as old_rows new table as new_rows
  for each statement execute function knobas.item_read_counted();
create trigger item_read_counted_on_delete after delete on knobas.item_read
  referencing old table as old_rows
  for each statement execute function knobas.item_read_counted();
create trigger item_read_counted_on_truncate after truncate on knobas.item_read
  for each statement execute function knobas.item_read_counted();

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

create table sync.item_read_due (
  source_id text not null,
  entity_id text collate "C" not null,
  primary key (source_id, entity_id)
);
