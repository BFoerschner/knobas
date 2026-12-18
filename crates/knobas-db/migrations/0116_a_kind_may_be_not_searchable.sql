-- 0116_a_kind_may_be_not_searchable.sql -- an item of a kind its adapter
-- declares not searchable gets no row in the search index, and a change of
-- the declaration takes the kind's rows out or writes them back (#3050,
-- spec #3047).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Björn's Orchestra instances hold about 300,000 items, 41 % kept messages
-- and 22 % kept traces, which he opens while debugging and never looks for.
-- Leaving them out at query time saved nothing: PostgreSQL fetched every
-- matching row and dropped it after (34,952 blocks with or without the
-- filter, 12,215 with the rows left out of the index). So the rows stay out
-- of the index.
--
-- ## The flag
--
-- `KindInfo::searchable` (`false` for such a kind, `knobas:adapter@1.20.0`)
-- reaches the database in the kind's declaration: `Searcher::declaring`
-- stores `"searchable": false` on the kind's entry of the adapter's
-- `sync.parent_declaration.payload_paths`, an entry of its own where the
-- kind declares no path. An item is not searchable where its source's
-- configured adapter says so of its kind (`sync.unsearchable_kinds`); an
-- item whose source has no configuration is searchable, as are every
-- built-in adapter's kinds.
--
-- ## What such an item gets
--
-- No row in `sync.item_search` (the words), none in `sync.item_initial` (the
-- first-letter index), no word in `sync.word`, and no note in
-- `sync.name_change`, so the picker never holds its name. Everything else
-- is as before: it is mirrored, parented, drawn, opened, linked, backed up
-- and expired as any item. The writers that leave it out:
--
-- * the triggers of `0084` (`item_search_inserted`, `item_search_changed`),
--   `0094` (`item_initial_inserted`, `item_initial_changed`), `0104`
--   (`words_inserted`, `words_changed`) and `0115` (the three notes);
-- * the fills behind the app: `0095`'s `fill_item_initial_beside` and
--   `mark_item_initial_whole` (which would wait for its rows for ever),
--   `0104`'s `fill_words_beside` and `0114`'s rewrite.
--
-- ## A declaration that changes
--
-- `0112`'s parts gain `search`, owed by the key `searchable`. A kind whose
-- flag changed owes each of its items `search`, which `sync.resolve_owed`
-- resolves a batch at a time behind the boot screen's count, as the other
-- parts (`sync.resolve_item_search`): an item no longer searchable loses
-- its rows, one searchable again gets them back as an insert writes them,
-- and the picker is told of each as of a change of the item. A word only
-- the items taken out held cannot be told from the others (`0100` keeps no
-- count), so taking any out empties the word list and unmarks it, and the
-- fill behind the app reads it again; until then the launcher corrects no
-- word, as before the list was first whole.
--
-- ## Cost
--
-- A probe of `knobas.source_config` and `sync.parent_declaration` (a row
-- each) per statement a sync writes. Nothing is rewritten here: no
-- declaration says `searchable` yet.

-- The kinds each source keeps out of search: its configured adapter's
-- entries that say `"searchable": false`.
create function sync.unsearchable_kinds()
returns table (source_id text, kind text)
language sql stable parallel safe as $fn$
  select sc.id, kp.p->>'kind'
    from knobas.source_config sc
    join sync.parent_declaration pd on pd.adapter_kind = sc.kind
   cross join lateral jsonb_array_elements(case when jsonb_typeof(pd.payload_paths) = 'array'
                                                then pd.payload_paths else '[]'::jsonb end) kp(p)
   where kp.p->'searchable' = 'false'::jsonb
$fn$;

-- Whether an item of `item_kind` in `item_source` is searchable.
create function sync.searchable(item_source text, item_kind text) returns boolean
language sql stable parallel safe as $fn$
  select not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = item_source and u.kind = item_kind)
$fn$;

-- `0084`'s two functions, writing no copy of an item not searchable, and
-- taking away the copy of one an update made so.
create or replace function sync.item_search_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.item_search (entity_id, fts, fts_a, kind, source_id, item_updated_at,
                                title_words, title_tail_words, key_words)
  select n.entity_id, n.fts, ts_filter(n.fts, '{a}'), n.kind, n.source_id, n.item_updated_at,
         n.title_words, n.title_tail_words, n.key_words
    from new_rows n
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = n.source_id and u.kind = n.kind)
      on conflict (entity_id) do update
     set fts = excluded.fts, fts_a = excluded.fts_a, kind = excluded.kind,
         source_id = excluded.source_id, item_updated_at = excluded.item_updated_at,
         title_words = excluded.title_words, title_tail_words = excluded.title_tail_words,
         key_words = excluded.key_words;
  return null;
end
$fn$;

create or replace function sync.item_search_changed() returns trigger
language plpgsql as $fn$
begin
  if not sync.searchable(new.source_id, new.kind) then
    delete from sync.item_search where entity_id = new.entity_id;
    return null;
  end if;
  insert into sync.item_search (entity_id, fts, fts_a, kind, source_id, item_updated_at,
                                title_words, title_tail_words, key_words)
  values (new.entity_id, new.fts, ts_filter(new.fts, '{a}'), new.kind, new.source_id,
          new.item_updated_at, new.title_words, new.title_tail_words, new.key_words)
      on conflict (entity_id) do update
     set fts = excluded.fts, fts_a = excluded.fts_a, kind = excluded.kind,
         source_id = excluded.source_id, item_updated_at = excluded.item_updated_at,
         title_words = excluded.title_words, title_tail_words = excluded.title_tail_words,
         key_words = excluded.key_words;
  return null;
end
$fn$;

-- `0094`'s two functions, writing no row for an item not searchable.
create or replace function sync.item_initial_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
  select n.entity_id, x.initial, x.leads, n.kind, n.source_id, n.item_updated_at
    from new_rows n
   cross join lateral sync.name_prefixes(ts_filter(n.fts, '{a}'), n.title, n.kind,
                                         n.entity_id, n.key_cell) x
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = n.source_id and u.kind = n.kind)
      on conflict (entity_id, initial) do update
     set leads = excluded.leads, kind = excluded.kind, source_id = excluded.source_id,
         item_updated_at = excluded.item_updated_at;
  return null;
end
$fn$;

create or replace function sync.item_initial_changed() returns trigger
language plpgsql as $fn$
declare
  changed text[];
begin
  execute $q$
    select array_agg(n.entity_id)
      from new_rows n
      join old_rows o on o.entity_id = n.entity_id
     where (o.title, o.key_cell, o.kind, o.source_id, o.item_updated_at)
           is distinct from
           (n.title, n.key_cell, n.kind, n.source_id, n.item_updated_at)
  $q$ into changed;
  if changed is null then
    return null;
  end if;
  execute $q$
    delete from sync.item_initial x
     using unnest($1) c (entity_id)
     where x.entity_id = c.entity_id
  $q$ using changed;
  execute $q$
    insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
    select n.entity_id, x.initial, x.leads, n.kind, n.source_id, n.item_updated_at
      from unnest($1) c (entity_id)
      join new_rows n on n.entity_id = c.entity_id
     cross join lateral sync.name_prefixes(ts_filter(n.fts, '{a}'), n.title, n.kind,
                                           n.entity_id, n.key_cell) x
     where not exists (select from sync.unsearchable_kinds() u
                        where u.source_id = n.source_id and u.kind = n.kind)
  $q$ using changed;
  return null;
end
$fn$;

-- `0104`'s two functions, reading no word of an item not searchable.
create or replace function sync.words_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.word (word)
  select distinct w.w collate "C"
    from new_rows n
   cross join lateral sync.words_of(n.title, n.body_text) w(w)
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = n.source_id and u.kind = n.kind)
   order by w.w collate "C"
  on conflict do nothing;
  return null;
end
$fn$;

create or replace function sync.words_changed() returns trigger
language plpgsql as $fn$
begin
  execute $q$
    with changed as materialized (
      select n.title, n.body_text
        from new_rows n
        join old_rows o on o.entity_id = n.entity_id
       where o.fts is distinct from n.fts
         and not exists (select from sync.unsearchable_kinds() u
                          where u.source_id = n.source_id and u.kind = n.kind)
    )
    insert into sync.word (word)
    select distinct w.w collate "C"
      from changed c
     cross join lateral sync.words_of(c.title, c.body_text) w(w)
     order by w.w collate "C"
    on conflict do nothing
  $q$;
  return null;
end
$fn$;

-- `0115`'s three notes, for the items the picker holds: none for an item
-- not searchable, and an update says the item was held only where it was
-- searchable before it.
create or replace function sync.name_change_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.name_change (entity_id, was, was_updated_at)
  select n.entity_id, false, null
    from new_rows n
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = n.source_id and u.kind = n.kind);
  return null;
end
$fn$;

create or replace function sync.name_change_updated() returns trigger
language plpgsql as $fn$
declare
  was boolean := sync.searchable(old.source_id, old.kind);
begin
  if was or sync.searchable(new.source_id, new.kind) then
    insert into sync.name_change (entity_id, was, was_updated_at)
    values (old.entity_id, was, case when was then old.item_updated_at end);
  end if;
  return null;
end
$fn$;

create or replace function sync.name_change_deleted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.name_change (entity_id, was, was_updated_at)
  select o.entity_id, true, o.item_updated_at
    from old_rows o
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = o.source_id and u.kind = o.kind);
  return null;
end
$fn$;

-- `0095`'s fill, writing no row for an item not searchable, and its mark,
-- which waits for no such item's row.
create or replace function sync.fill_item_initial_beside(after text, n integer,
                                                         out last text, out skipped integer)
language plpgsql as $fn$
declare
  looked text[];
  batch text[];
  todo text[];
begin
  looked := array(select i.entity_id from sync.item i
                   where i.entity_id > coalesce(after, '')
                   order by i.entity_id limit n);
  skipped := 0;
  if cardinality(looked) = 0 then
    return;
  end if;
  batch := array(select i.entity_id from sync.item i
                  where i.entity_id = any (looked)
                  order by i.entity_id
                  for share skip locked);
  todo := array(select i.entity_id from sync.item i
                 where i.entity_id = any (batch)
                   and sync.searchable(i.source_id, i.kind)
                   and not exists (select from sync.item_initial x
                                    where x.entity_id = i.entity_id and x.initial = ''));
  if cardinality(todo) > 0 then
    delete from sync.item_initial x
     using unnest(todo) as t(id)
     where x.entity_id = t.id;
    insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
    select i.entity_id, p.initial, p.leads, i.kind, i.source_id, i.item_updated_at
      from unnest(todo) as t(id)
      join sync.item i on i.entity_id = t.id
      left join sync.item_search s on s.entity_id = i.entity_id
     cross join lateral sync.name_prefixes(coalesce(s.fts_a, ts_filter(i.fts, '{a}')), i.title,
                                           i.kind, i.entity_id, i.key_cell) p;
  end if;
  last := looked[cardinality(looked)];
  skipped := cardinality(looked) - cardinality(batch);
end
$fn$;

create or replace function sync.mark_item_initial_whole() returns boolean
language plpgsql as $fn$
begin
  if exists (select from sync.item i
              where not exists (select from sync.item_initial x
                                 where x.entity_id = i.entity_id and x.initial = '')
                and sync.searchable(i.source_id, i.kind)) then
    return false;
  end if;
  insert into sync.item_initial_whole default values on conflict do nothing;
  return true;
end
$fn$;

-- `0114`'s rewrite, passing over an item not searchable.
create or replace function sync.rewrite_item_initial_keys_beside(after text, n integer,
                                                                  out last text, out skipped integer)
language plpgsql as $fn$
declare
  looked text[];
  batch text[];
  todo text[];
begin
  looked := array(select i.entity_id from sync.item i
                   where i.entity_id > coalesce(after, '')
                   order by i.entity_id limit n);
  skipped := 0;
  if cardinality(looked) = 0 then
    return;
  end if;
  batch := array(select i.entity_id from sync.item i
                  where i.entity_id = any (looked)
                  order by i.entity_id
                  for share skip locked);
  todo := array(select i.entity_id
                  from sync.item i
                 cross join lateral sync.title_keys(i.title) k
                 where i.entity_id = any (batch)
                   and sync.searchable(i.source_id, i.kind)
                   and exists (select from unnest(k.vals) v (val)
                                where not exists (select from sync.item_initial x
                                                   where x.entity_id = i.entity_id
                                                     and x.initial = v.val)));
  if cardinality(todo) > 0 then
    delete from sync.item_initial x
     using unnest(todo) as t(id)
     where x.entity_id = t.id;
    insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
    select i.entity_id, p.initial, p.leads, i.kind, i.source_id, i.item_updated_at
      from unnest(todo) as t(id)
      join sync.item i on i.entity_id = t.id
      left join sync.item_search s on s.entity_id = i.entity_id
     cross join lateral sync.name_prefixes(coalesce(s.fts_a, ts_filter(i.fts, '{a}')), i.title,
                                           i.kind, i.entity_id, i.key_cell) p;
  end if;
  last := looked[cardinality(looked)];
  skipped := cardinality(looked) - cardinality(batch);
end
$fn$;

-- `0104`'s word fill, reading no word of an item not searchable.
create or replace function sync.fill_words_beside(n integer, out read integer, out held boolean)
language plpgsql as $fn$
declare
  after text;
  looked text[];
  locked text[];
  upto integer;
begin
  select f.entity_id into after from sync.word_filled_to f;
  looked := array(select i.entity_id from sync.item i
                   where i.entity_id > coalesce(after, '')
                   order by i.entity_id limit n);
  read := 0;
  held := false;
  if cardinality(looked) = 0 then
    return;
  end if;
  locked := array(select i.entity_id from sync.item i
                   where i.entity_id = any (looked)
                   order by i.entity_id
                   for share skip locked);
  -- The items before the first one a sync holds.
  upto := 0;
  while upto < cardinality(looked) and upto < cardinality(locked)
        and looked[upto + 1] = locked[upto + 1] loop
    upto := upto + 1;
  end loop;
  held := upto < cardinality(looked);
  if upto = 0 then
    return;
  end if;
  insert into sync.word (word)
  select distinct w.w collate "C"
    from sync.item i
   cross join lateral sync.words_of(i.title, i.body_text) w(w)
   where i.entity_id = any (looked[1:upto])
     and sync.searchable(i.source_id, i.kind)
   order by w.w collate "C"
  on conflict do nothing;
  insert into sync.word_filled_to (entity_id) values (looked[upto])
  on conflict (one) do update set entity_id = excluded.entity_id;
  read := upto;
end
$fn$;

-- The `search` part: the items `ids` given the rows their flag asks for now.
-- One no longer searchable loses its copy and its first-letter rows; one
-- searchable again gets them as an insert writes them, and its words. The
-- picker is noted each item whose rows went or came, as of a change of it.
-- Taking any item out empties the word list and unmarks it, for the fill
-- behind the app to read again (`0100` keeps no count of who holds a word).
create function sync.resolve_item_search(ids text[]) returns void
language plpgsql as $fn$
declare
  gone text[];
  back text[];
begin
  with out_now as (
    select i.entity_id from sync.item i
     where i.entity_id = any (ids)
       and not sync.searchable(i.source_id, i.kind)),
  taken as (
    delete from sync.item_search x using out_now o
     where x.entity_id = o.entity_id
    returning x.entity_id)
  select coalesce(array_agg(t.entity_id), '{}') into gone from taken t;
  delete from sync.item_initial x
   using sync.item i
   where x.entity_id = i.entity_id
     and i.entity_id = any (ids)
     and not sync.searchable(i.source_id, i.kind);

  with written as (
    insert into sync.item_search (entity_id, fts, fts_a, kind, source_id, item_updated_at,
                                  title_words, title_tail_words, key_words)
    select i.entity_id, i.fts, ts_filter(i.fts, '{a}'), i.kind, i.source_id, i.item_updated_at,
           i.title_words, i.title_tail_words, i.key_words
      from sync.item i
     where i.entity_id = any (ids)
       and sync.searchable(i.source_id, i.kind)
    on conflict (entity_id) do nothing
    returning entity_id)
  select coalesce(array_agg(w.entity_id), '{}') into back from written w;
  insert into sync.item_initial (entity_id, initial, leads, kind, source_id, item_updated_at)
  select i.entity_id, p.initial, p.leads, i.kind, i.source_id, i.item_updated_at
    from sync.item i
   cross join lateral sync.name_prefixes(ts_filter(i.fts, '{a}'), i.title, i.kind,
                                         i.entity_id, i.key_cell) p
   where i.entity_id = any (back)
  on conflict (entity_id, initial) do nothing;
  insert into sync.word (word)
  select distinct w.w collate "C"
    from sync.item i
   cross join lateral sync.words_of(i.title, i.body_text) w(w)
   where i.entity_id = any (back)
   order by w.w collate "C"
  on conflict do nothing;

  if cardinality(gone) > 0 and exists (select from sync.word_whole) then
    delete from sync.word;
    delete from sync.word_whole;
    delete from sync.word_filled_to;
  end if;

  insert into sync.name_change (entity_id, was, was_updated_at)
  select i.entity_id, true, i.item_updated_at
    from sync.item i where i.entity_id = any (gone)
  union all
  select i.entity_id, false, null
    from sync.item i where i.entity_id = any (back);
end
$fn$;

-- `0112`'s parts, with `search` last.
create or replace function sync.declaration_parts() returns text[]
language sql immutable as $fn$
  select array['parents', 'revisions', 'projects', 'pipelines', 'fields',
               'key_cells', 'reviewers', 'mentions', 'search']
$fn$;

create or replace function sync.declaration_part_keys(part text) returns text[]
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
    when 'search'    then array['searchable']
  end
$fn$;

create or replace function sync.declaration_part_reached(part text, paths jsonb) returns text[]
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
    when 'search'    then sync.declared_kinds(paths)
  end
$fn$;

-- `0112`'s batch, resolving `search` last.
create or replace function sync.resolve_owed(batch integer) returns integer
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
  search     text[];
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
         coalesce(array_agg(g.entity_id) filter (where 'mentions'  = any(g.parts)), '{}'),
         coalesce(array_agg(g.entity_id) filter (where 'search'    = any(g.parts)), '{}')
    into taken, parents, revisions, projects, pipelines, fields, key_cells, reviewers, mentions,
         search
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
  if cardinality(search)    > 0 then perform sync.resolve_item_search(search);       end if;
  return taken;
end
$fn$;
