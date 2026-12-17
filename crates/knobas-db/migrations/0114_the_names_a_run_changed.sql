-- 0114_the_names_a_run_changed.sql -- each item a write adds, renames,
-- moves, redates or removes is noted in `sync.name_change`, so the
-- launcher's picker reads again only the items a run changed (#3053, spec
-- #3047).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- The picker (`knobas_search::picker`, the fuzzy-search decisions,
-- 2026-11-19, D3) holds every name of the mirror and its words, and read
-- them all again after every sync run that wrote something: 250 to 470 ms
-- on a mirror of 300,000 Orchestra items, about every 75 s with four
-- instances on five-minute runs. A run writes tens of items.
--
-- ## What is stored
--
-- One row a change: the item, whether it was there before the change
-- (`was`), and its date before it (`was_updated_at`), which is where the
-- picker holds it in its newest-first order. Written by three triggers on
-- `sync.item`: an insert, an update of the title, kind, source, date or body
-- (what the picker holds and what the words are read from), and a delete,
-- cascades included. The stamp of `synced_at` a run gives every item it saw
-- changes none of those columns, so it fires no trigger and writes nothing.
--
-- ## Who reads it
--
-- The app's one picker. Each read is made in one snapshot (`repeatable
-- read`) and keeps it: the next read takes the rows its own snapshot sees
-- and the kept one did not (`pg_visible_in_snapshot` of the row's
-- transaction, `xid`), so a run that commits while a read is made is read
-- by the next one, whatever order its rows were numbered in. After each
-- read the rows its snapshot sees are deleted. So the table holds what
-- changed since the last read, and nothing at rest.

create table sync.name_change (
  seq            bigint generated always as identity primary key,
  xid            xid8 not null default pg_current_xact_id(),
  entity_id      text not null,
  was            boolean not null,
  was_updated_at timestamptz
);

create function sync.name_change_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.name_change (entity_id, was, was_updated_at)
  select n.entity_id, false, null from new_rows n;
  return null;
end
$fn$;
create trigger name_change_on_insert after insert on sync.item
  referencing new table as new_rows
  for each statement execute function sync.name_change_inserted();

create function sync.name_change_updated() returns trigger
language plpgsql as $fn$
begin
  insert into sync.name_change (entity_id, was, was_updated_at)
  values (old.entity_id, true, old.item_updated_at);
  return null;
end
$fn$;
create trigger name_change_on_update
  after update of title, kind, source_id, item_updated_at, body_text on sync.item
  for each row
  when ((old.title, old.kind, old.source_id, old.item_updated_at, old.body_text)
        is distinct from
        (new.title, new.kind, new.source_id, new.item_updated_at, new.body_text))
  execute function sync.name_change_updated();

create function sync.name_change_deleted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.name_change (entity_id, was, was_updated_at)
  select o.entity_id, true, o.item_updated_at from old_rows o;
  return null;
end
$fn$;
create trigger name_change_on_delete after delete on sync.item
  referencing old table as old_rows
  for each statement execute function sync.name_change_deleted();
