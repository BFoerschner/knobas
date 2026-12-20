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
-- * `at`: when the read brought it in. The sweep spares it for a day after.
--
-- ## When it is written
--
-- `knobas_sync::refresh` adds a row where the mirror held no live copy of the
-- item before the read and holds one after it. A run takes out the rows of the
-- items it handed and those older than a day (`knobas_sync::brought_in`), after
-- its closing cursor update: before it, a source being deleted would wait for
-- the row through the key below, and the run for the source's row.
--
-- ## The first start
--
-- Writes no row: one empty table, and it is empty most of the time. A backup
-- never carries it (the `sync` schema is not in an archive, section 16.12).

create table sync.item_brought_in (
  entity_id text collate "C" primary key references sync.item (entity_id) on delete cascade,
  source_id text        not null,
  at        timestamptz not null default now()
);
