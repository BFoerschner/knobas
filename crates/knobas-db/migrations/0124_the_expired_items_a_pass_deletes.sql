-- 0124_the_expired_items_a_pass_deletes.sql -- two indexes, by which the pass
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
-- ## What it costs
--
-- The first is written when an item expires and when it goes. The second
-- gains an entry for each such item when its parent is first read, and none
-- for one that names no parent. The first start builds both before the window
-- opens: one read of `knobas.entity` and one of `sync.item_leaves_with`. No
-- table is rewritten.

create index entity_expired_idx on knobas.entity (id) where expired;

create index item_leaves_with_parent_idx on sync.item_leaves_with (parent_id)
  where parent_id is not null;
