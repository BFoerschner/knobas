-- 0124_the_expired_items_a_pass_deletes.sql -- four indexes, by which the pass
-- that deletes expired items finds them and what still needs them (#3138,
-- ADR-0068; Björn, 2026-12-20: "after an item is expired obviously it should
-- be deleted").
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- An expired item kept its two rows for good, and every search read all of
-- them. Beside 200,000 of them a word in one source cost 32,265 buffers,
-- against 10,241 without. The engine now deletes them behind the runs
-- (`knobas_sync::expired_rows`). This migration deletes nothing: what expired
-- before it goes the same way, in batches, after the first start.
--
-- ## What is stored
--
-- `entity_expired_idx`: the ids of the expired entities and no other. A pass
-- walks it once, in order. Those something of the reader's still names stay in
-- it, so a pass with nothing to do reads only them. `entity_withdrawn_idx`
-- (`0095`) holds every withdrawn entity, also the ones a sweep took, which no
-- pass may touch.
--
-- `item_leaves_with_parent_idx`: the items that leave with a parent, by that
-- parent. An expired parent stays while a live item names it, or no later run
-- would find that item. Without the index each batch read the whole table, one
-- row for every message an integration server keeps.
--
-- `block_entity_idx` and `heartbeat_entity_idx`: tracked and observed time, by
-- the item it was on. What the reader tracked time on keeps its item, and the
-- pass asks both tables for every batch. Neither had an index by the item, and
-- what is kept only grows. The other tables it asks have one already or hold a
-- handful of rows.
--
-- ## What it costs
--
-- The first is written when an item expires and when it goes. The second
-- gains an entry for each such item when its parent is first read, and none
-- for one that names no parent. The last two gain one for each block and each
-- observation, which is at most one in half a minute. The first start builds all
-- four before the window opens, with one read of each table. No table is
-- rewritten.

create index entity_expired_idx on knobas.entity (id) where expired;

create index item_leaves_with_parent_idx on sync.item_leaves_with (parent_id)
  where parent_id is not null;

create index block_entity_idx on knobas.block (entity_id) where entity_id is not null;

create index heartbeat_entity_idx on knobas.heartbeat (entity_id) where entity_id is not null;
