-- 0113_when_the_mirror_last_changed.sql -- when each mirrored item and each
-- source last changed, kept where the mirror is written, and the index a
-- page's draw reads each kind's newest records by (spec #3047, #3054,
-- #3055; Björn, 2026-12-09: a migration is fine when it buys speed).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Before every navigation an adapter page's draw asked when the source's
-- items last changed by scanning every item of the source joined to its
-- entity, and then read each kind's newest records ordered by an
-- expression no index held. A run stamps every item it sees
-- (`synced_at`, migration `0064`), so that scan's answer moved with every
-- run whether or not anything changed, and a page's held answer was set
-- aside after nearly every run.
--
-- ## What is stored
--
-- * `sync.item.changed_at`: when the row was last written with something
--   new. Set by `item_changed` on every update that writes one of the
--   row's own columns, and by the default on insert; a stamp of
--   `synced_at` alone leaves it, so it stays a heap-only update. Rows
--   already held take this migration's instant: none of them is known to
--   be older, and a held answer read before it gives way once.
-- * `sync.source_changed`: per source, when a run or a refresh last wrote,
--   tombstoned or expired one of its items, written by the sync engine in
--   the transaction that did (`knobas_sync::source_changed`). Read in one
--   probe. Every source that holds items starts at this migration's
--   instant.
-- * `item_kind_newest_idx`: a source's items of one kind, newest first by
--   the item's own instant and else when the sync last wrote it, the order
--   the draw hands them in. No index holds `synced_at`.

alter table sync.item add column changed_at timestamptz not null default now();

create function sync.item_changed() returns trigger
language plpgsql as $$
begin
  new.changed_at := now();
  return new;
end
$$;

create trigger item_changed
  before update of source_id, kind, title, body_text, author, item_updated_at, payload, web_url
  on sync.item
  for each row execute function sync.item_changed();

create index item_kind_newest_idx
  on sync.item (source_id, kind, (coalesce(item_updated_at, changed_at)) desc, entity_id);

create table sync.source_changed (
  source_id  text primary key,
  changed_at timestamptz not null
);

insert into sync.source_changed (source_id, changed_at)
select distinct source_id, now() from sync.item;
