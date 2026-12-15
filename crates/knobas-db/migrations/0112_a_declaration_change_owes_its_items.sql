-- 0112_a_declaration_change_owes_its_items.sql -- a change to
-- `sync.parent_declaration` recomputes only the stored tables whose part of
-- the declarations changed, and records the items it owes, so the app can
-- work them off in batches it counts (#2980).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Björn's first start after an external adapter's new version stood on the
-- boot screen's *storing the adapters' declarations* for 3 min 25 s over
-- about 148,000 items, with nothing moving. Measured on the saved scale
-- database grown to 119,310 items (2026-12-15): one changed key in Jira's
-- declarations took 110.8 s in one statement. The table's triggers (`0063`'s,
-- `0068`'s, `0080`'s, `0109`'s) recomputed their tables for every item of
-- every kind the adapter declares, whatever had changed:
-- the item's parents (9.6 s over the 69,528 tickets), revisions (1.4 s),
-- projects (8.2 s), pipelines (0.9 s), fields (15.5 s), key cells (10.1 s),
-- reviewers (0.1 s) and mentions (19.2 s). The #745 review's 7.6 s at
-- 100,000 items was the parents alone, over 13,334 small seeded rows.
--
-- ## What changes
--
-- * **A part is recomputed only where its keys changed.** Each stored table
--   reads named keys of a kind's declaration, as its `*_adapters()` cut or
--   its resolver says: parents `parent`; revisions `revision`; projects
--   `project_key`, `project_name`, `project_path`; pipelines `frame`,
--   `pipeline`, `branch`; fields `sync.item_field_names()`; key cells
--   `frame`, `group_path`, `project_name`, `parent`, `monitor_type`;
--   reviewers `reviewers`; mentions `comments`, `mentions`, `created`. A
--   kind whose entries, cut to those keys, read the same before and after
--   owes that part nothing. A kind added or removed always differs (an
--   entry with none of the keys cuts to `{}`, not to nothing), because the
--   key cell picks a declaration by whether it exists. The kinds that are
--   owed are the part's `*_kinds_reached` over the changed kinds' old and
--   new entries, as before over all of them. So a new version that changes a
--   state word's tone, or a knobas that adds a declaration key no table
--   reads, recomputes nothing.
-- * **The items owed are recorded**, one row each in `sync.item_owed` with
--   the parts they owe, in the declaration's transaction and under its
--   exclusive key. `sync.resolve_owed(n)` takes the first `n` by id, under
--   the same key, resolves each part over its own ids with the resolvers
--   the item triggers use, and deletes their rows, in the caller's
--   transaction; `null` takes them all. A ticket whose parents it resolves
--   and that has a card gets its card written again (`0089` reads the card's
--   parents from `sync.item_parent`): a fill between the commit and the
--   batch wrote it from the parents of the old declarations.
-- * **The trigger resolves them at once**, as before, unless the writer set
--   `knobas.owe_declared` to `on` for its transaction:
--   `Searcher::declaring` does, commits, and calls `sync.resolve_owed` a
--   batch per transaction, counting them. A quit or a crash between batches
--   leaves the rows that are left, and the next `Searcher::declaring` sees
--   them and finishes them, whether or not the declarations changed again.
--   An item a sync writes meanwhile resolves itself against the new
--   declarations through its own trigger; if it is still owed it is resolved
--   once more, to the same rows.
-- * `0068`'s, `0080`'s and `0109`'s declaration triggers go: their parts are
--   this trigger's now. `0075`'s, `0081`'s and `0088`'s delete what the next
--   fill writes again and stay.
--
-- The lock is `0028`'s: the declaration trigger and each batch take
-- `(627, 0)` exclusive, the item triggers take it shared.

create table sync.item_owed (
  entity_id text collate "C" primary key
            references sync.item (entity_id) on delete cascade,
  parts     text[] not null
);

-- The stored tables a declaration change recomputes, in the order a batch
-- resolves them.
create function sync.declaration_parts() returns text[]
language sql immutable as $fn$
  select array['parents', 'revisions', 'projects', 'pipelines', 'fields',
               'key_cells', 'reviewers', 'mentions']
$fn$;

-- The keys of a kind's declaration one part reads.
create function sync.declaration_part_keys(part text) returns text[]
language sql immutable as $fn$
  select case part
    when 'parents'   then array['parent']
    when 'revisions' then array['revision']
    when 'projects'  then array['project_key', 'project_name', 'project_path']
    when 'pipelines' then array['frame', 'pipeline', 'branch']
    when 'fields'    then sync.item_field_names()
    when 'key_cells' then array['frame', 'group_path', 'project_name', 'parent', 'monitor_type']
    when 'reviewers' then array['reviewers']
    when 'mentions'  then array['comments', 'mentions', 'created']
  end
$fn$;

-- The kinds whose entries, cut to `keys`, differ between two declarations
-- of one adapter: present in one only, or holding other values at the keys.
create function sync.declared_kinds_changed(was jsonb, now jsonb, keys text[])
returns text[]
language sql immutable as $fn$
  with o as (
    select kp.p->>'kind' as kind,
           jsonb_agg(coalesce((select jsonb_object_agg(e.key, e.value)
                                 from jsonb_each(kp.p) as e
                                where e.key = any(keys)), '{}'::jsonb)
                     order by kp.ord) as cut
      from jsonb_array_elements(case when jsonb_typeof(was) = 'array'
                                     then was else '[]'::jsonb end)
           with ordinality as kp(p, ord)
     where jsonb_typeof(kp.p->'kind') = 'string'
     group by 1),
  n as (
    select kp.p->>'kind' as kind,
           jsonb_agg(coalesce((select jsonb_object_agg(e.key, e.value)
                                 from jsonb_each(kp.p) as e
                                where e.key = any(keys)), '{}'::jsonb)
                     order by kp.ord) as cut
      from jsonb_array_elements(case when jsonb_typeof(now) = 'array'
                                     then now else '[]'::jsonb end)
           with ordinality as kp(p, ord)
     where jsonb_typeof(kp.p->'kind') = 'string'
     group by 1)
  select coalesce(array_agg(coalesce(o.kind, n.kind)), '{}')
    from o full join n on n.kind = o.kind
   where o.cut is distinct from n.cut
$fn$;

-- A declaration's entries of these kinds, in their order.
create function sync.declared_entries_of(paths jsonb, kinds text[]) returns jsonb
language sql immutable as $fn$
  select coalesce(jsonb_agg(kp.p order by kp.ord), '[]'::jsonb)
    from jsonb_array_elements(case when jsonb_typeof(paths) = 'array'
                                   then paths else '[]'::jsonb end)
         with ordinality as kp(p, ord)
   where jsonb_typeof(kp.p->'kind') = 'string'
     and kp.p->>'kind' = any(kinds)
$fn$;

-- The kinds one part's declarations reach: each table's own function.
create function sync.declaration_part_reached(part text, paths jsonb) returns text[]
language sql immutable as $fn$
  select case part
    when 'parents'   then sync.parent_kinds_reached(paths)
    when 'revisions' then sync.revision_kinds_reached(paths)
    when 'projects'  then sync.project_kinds_reached(paths)
    when 'pipelines' then sync.pipeline_kinds_reached(paths)
    when 'fields'    then sync.field_kinds_reached(paths)
    when 'key_cells' then sync.declared_kinds(paths)
    when 'reviewers' then sync.reviewer_kinds_reached(paths)
    when 'mentions'  then sync.mention_kinds_reached(paths)
  end
$fn$;

-- The kinds one part owes when an adapter's declarations go from `was` to
-- `now` (`'[]'` for an adapter added or removed).
create function sync.declaration_part_owed(part text, was jsonb, now jsonb)
returns text[]
language sql immutable as $fn$
  select array(
    select unnest(sync.declaration_part_reached(part, sync.declared_entries_of(was, c.kinds)))
    union
    select unnest(sync.declaration_part_reached(part, sync.declared_entries_of(now, c.kinds))))
    from (select sync.declared_kinds_changed(was, now, sync.declaration_part_keys(part)) as kinds) c
$fn$;

-- Every part and kind one adapter's change owes.
create function sync.declaration_owed(was jsonb, now jsonb)
returns table (part text, kind text)
language sql immutable as $fn$
  select p.part, k.kind
    from unnest(sync.declaration_parts()) as p(part)
   cross join lateral unnest(sync.declaration_part_owed(p.part, was, now)) as k(kind)
$fn$;

-- Every item of `kinds[i]` owes `parts[i]`: one row an item, its parts
-- added to any it already owed.
create function sync.owe_items(parts text[], kinds text[]) returns void
language sql as $fn$
  insert into sync.item_owed (entity_id, parts)
  select i.entity_id, array_agg(distinct w.part order by w.part)
    from unnest(parts, kinds) as w(part, kind)
    join sync.item i on i.kind = w.kind
   group by i.entity_id
  on conflict (entity_id) do update
     set parts = array(select distinct p from unnest(sync.item_owed.parts || excluded.parts) as p
                        order by p)
   where not (excluded.parts <@ sync.item_owed.parts)
$fn$;

-- The first `batch` items owed (all of them for `null`), resolved and no
-- longer owed: how many there were, 0 when none was left.
create function sync.resolve_owed(batch integer) returns integer
language plpgsql as $fn$
declare
  taken      integer;
  parents    text[];
  revisions  text[];
  projects   text[];
  pipelines  text[];
  fields     text[];
  key_cells  text[];
  reviewers  text[];
  mentions   text[];
begin
  perform pg_advisory_xact_lock(627, 0);
  with gone as (
    delete from sync.item_owed o
     where o.entity_id in (select w.entity_id from sync.item_owed w
                            order by w.entity_id limit batch)
    returning o.entity_id, o.parts)
  select count(*)::integer,
         coalesce(array_agg(g.entity_id) filter (where 'parents'   = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'revisions' = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'projects'  = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'pipelines' = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'fields'    = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'key_cells' = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'reviewers' = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'mentions'  = any(g.parts)), '{}')
    into taken, parents, revisions, projects, pipelines, fields, key_cells, reviewers, mentions
    from gone g;
  if cardinality(parents)   > 0 then
    perform sync.resolve_item_parents(parents);
    -- A ticket's card reads its parents (`0089`'s `parent_text`), and a fill
    -- that ran between the declarations' commit and this batch wrote the
    -- card from the parents of the old: the fill writes only where no card
    -- is, so it is written again here, through the item triggers' resolver.
    -- A card the declarations' change dropped is the fill's, as before.
    perform sync.resolve_item_cards(array(select distinct c.entity_id from sync.item_card c
                                            where c.entity_id = any(parents)));
  end if;
  if cardinality(revisions) > 0 then perform sync.resolve_item_revisions(revisions); end if;
  if cardinality(projects)  > 0 then perform sync.resolve_item_projects(projects);   end if;
  if cardinality(pipelines) > 0 then perform sync.resolve_item_pipelines(pipelines); end if;
  if cardinality(fields)    > 0 then perform sync.resolve_item_fields(fields);       end if;
  if cardinality(key_cells) > 0 then
    -- `0068`'s `resolve_kind_key_cells`, over these ids.
    update sync.item i
       set key_cell = k.cell
      from (select x.entity_id, sync.key_cell_of(x.source_id, x.kind, x.payload) as cell
              from sync.item x
             where x.entity_id = any(key_cells)) k
     where i.entity_id = k.entity_id
       and i.key_cell is distinct from k.cell;
  end if;
  if cardinality(reviewers) > 0 then perform sync.resolve_item_reviewers(reviewers); end if;
  if cardinality(mentions)  > 0 then perform sync.resolve_item_mentions(mentions);   end if;
  return taken;
end
$fn$;

-- `0063`'s declaration trigger, restated: the same early return and the same
-- exclusive key, then each part's items owed by what changed, and resolved
-- here unless the writer owes them to its own batches.
create or replace function sync.parent_declaration_changed() returns trigger
language plpgsql as $fn$
declare
  parts text[];
  kinds text[];
begin
  if tg_op = 'INSERT' then
    if not exists (select from new_rows) then return null; end if;
  elsif tg_op = 'UPDATE' then
    if not exists (select from new_rows) then return null; end if;
  elsif tg_op = 'DELETE' then
    if not exists (select from old_rows) then return null; end if;
  end if;
  perform pg_advisory_xact_lock(627, 0);
  if tg_op = 'TRUNCATE' then
    select array_agg(p.part), array_agg(k.kind) into parts, kinds
      from unnest(sync.declaration_parts()) as p(part)
     cross join (select distinct i.kind from sync.item i) k;
  elsif tg_op = 'INSERT' then
    select array_agg(d.part), array_agg(d.kind) into parts, kinds
      from new_rows n
     cross join lateral sync.declaration_owed('[]'::jsonb, n.payload_paths) d;
  elsif tg_op = 'DELETE' then
    select array_agg(d.part), array_agg(d.kind) into parts, kinds
      from old_rows o
     cross join lateral sync.declaration_owed(o.payload_paths, '[]'::jsonb) d;
  else
    select array_agg(d.part), array_agg(d.kind) into parts, kinds
      from old_rows o
      full join new_rows n on n.adapter_kind = o.adapter_kind
     cross join lateral sync.declaration_owed(coalesce(o.payload_paths, '[]'::jsonb),
                                              coalesce(n.payload_paths, '[]'::jsonb)) d;
  end if;
  if cardinality(parts) > 0 then
    perform sync.owe_items(parts, kinds);
  end if;
  if coalesce(current_setting('knobas.owe_declared', true), '') <> 'on' then
    perform sync.resolve_owed(null);
  end if;
  return null;
end
$fn$;

drop trigger parent_declaration_key_cells_on_insert on sync.parent_declaration;
drop trigger parent_declaration_key_cells_on_update on sync.parent_declaration;
drop trigger parent_declaration_key_cells_on_delete on sync.parent_declaration;
drop trigger parent_declaration_key_cells_on_truncate on sync.parent_declaration;
drop function sync.parent_declaration_key_cells();

drop trigger parent_declaration_reviewers_on_insert on sync.parent_declaration;
drop trigger parent_declaration_reviewers_on_update on sync.parent_declaration;
drop trigger parent_declaration_reviewers_on_delete on sync.parent_declaration;
drop trigger parent_declaration_reviewers_on_truncate on sync.parent_declaration;
drop function sync.parent_declaration_reviewers();

drop trigger parent_declaration_mentions_on_insert on sync.parent_declaration;
drop trigger parent_declaration_mentions_on_update on sync.parent_declaration;
drop trigger parent_declaration_mentions_on_delete on sync.parent_declaration;
drop trigger parent_declaration_mentions_on_truncate on sync.parent_declaration;
drop function sync.parent_declaration_mentions();
