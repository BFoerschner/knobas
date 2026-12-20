-- 0125_the_items_a_refresh_brought_in.sql -- `sync.item_brought_in`, the items
-- a read by id brought into the mirror and no run has handed yet (#3183).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- A page created in knobas is read back by its id as soon as the write lands.
-- Confluence's search index may not list it yet, so the run after the write
-- doesn't meet it, and the source's stored position doesn't name it. A whole
-- walk in that time retired the page, though Confluence had it. And where
-- somebody deleted it before any run met it, nothing noticed.
--
-- ## What is stored
--
-- * `entity_id`: the item.
-- * `source_id`: its source, so a run finds its own.
-- * `at`: when the read brought it in, the last time if it left the mirror in
--   between. The sweep spares it for a day after.
-- * `asked_at`: when a run last asked the source for it by its id, answered or
--   not. Those never asked for are asked first, then the one asked longest ago.
--
-- ## When it is written
--
-- `knobas_sync::refresh` adds a row where the mirror held no live copy of the
-- item before the read and holds one after it. A run stamps the rows it asked
-- for and takes rows out as its last step (`knobas_sync::brought_in`): of the
-- items it handed, of those a day old the source answered for, and any a week
-- old. Only rows nobody holds: the key below makes a source being deleted take
-- its items' rows, and it then waits for the source's row, which the run holds
-- by then.
--
-- ## The first start
--
-- Writes no row: one empty table, and it is empty most of the time. A backup
-- never carries it (the `sync` schema is not in an archive, section 16.12).

create table sync.item_brought_in (
  entity_id text collate "C" primary key references sync.item (entity_id) on delete cascade,
  source_id text        not null,
  at        timestamptz not null default now(),
  asked_at  timestamptz
);
