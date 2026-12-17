-- 0113_a_trace_id_is_one_value.sql -- a UUID-shaped token in a title or a
-- key is written to `sync.item_initial` once, whole, and not as the first
-- characters of every lexeme the parser cuts it into; and the rows written
-- before are rewritten behind the app (#3052, spec #3047).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Every Orchestra process, message and trace title holds
-- `trace_id: <uuid>`. The `english` parser cuts
-- `4eb1a580-253e-5727-8b6a-c890815b70e6` into eight lexemes
-- (`4eb1a580-253e`, `4eb1a580`, `253e`, `5727`, `-8`, `b6a-c890815b70e6`,
-- `b6a`, `c890815b70e6`), and `sync.name_prefixes` wrote each one's first
-- one, two and three characters: about 29 rows an item, 9 M rows and
-- 1.45 GB with the index on a synthetic Orchestra mirror of 302,000 items
-- (2026-12-17). Nobody types the first characters of a trace id to find
-- it; a trace id is pasted. Pasting it, or typing it whole, finds its item
-- off the words' index as before; its first characters no longer find it by
-- its name (Björn, 2026-12-17). Business keys are written as before.
--
-- ## What changes
--
-- * **`sync.name_prefixes`.** The UUIDs a title and a key cell hold
--   (`\m` 8-4-4-4-12 hex digits `\M`, any case) are each one row, lower
--   case, leading where the title or the key begins with it. The other
--   rows are those of the title and the key with the UUIDs taken out: the
--   weight-A vector worked out again from them as `sync.item.fts` works it
--   out (`0072`), where the item holds a UUID; the stored vector as before
--   where it holds none. `sync.name_word_prefixes` is `0095`'s function
--   under a new name, the empty start's row included. Both triggers and the
--   fill call `sync.name_prefixes`, so they write the new rows from now on.
-- * **The rows written before are rewritten behind the app**
--   (`knobas_core::item_initial::fill`, after the fill of `0095`):
--   `sync.rewrite_item_initial_uuids_beside` takes the next items past one,
--   and gives each that holds a UUID and has no row for it all its rows
--   again, the ones it held taken away first. `sync.item_initial_uuid_whole`
--   (one row) says it has passed over every item.
--
-- ## Why behind the app
--
-- Rewriting in one pass here would take every row of every such item away
-- and write a third of them again before the window opens: tens of
-- seconds on a mirror of 300,000 Orchestra items. The long-words pass took
-- such passes out of `0093` and `0094` (2026-11-16, part two). And the
-- table stays marked whole (`sync.item_initial_whole`) while the rewrite
-- runs: the rows not yet rewritten answer as they did, the trace id's
-- first characters finding it, so the launcher never falls back to ranking
-- every match, which for `trace` on that mirror is seconds.
--
-- ## Cost
--
-- One regular expression over the title and the key of each row a sync
-- writes; a vector worked out again for an item that holds a UUID. A
-- mirror that holds nothing yet is marked rewritten at once.

create function sync.name_word_prefixes(fts_a tsvector, title text, kind text, entity_id text, key_cell text)
returns table (initial text, leads boolean)
language sql immutable parallel safe as $fn$
  with l as materialized (
    select array(
      select left(o, n)
        from unnest(array[
          (select u.lexeme from unnest(fts_a) u order by u.positions[1], u.lexeme limit 1),
          case when strpos(coalesce(title, ''), '/') > 0 then
            (select u.lexeme
               from unnest(to_tsvector('english', split_part(title, '/', -1))) u
              order by u.positions[1], u.lexeme limit 1) end,
          case when kind = 'ticket' then
            (select u.lexeme
               from unnest(to_tsvector('english', substr(entity_id, strpos(entity_id, ':') + 1))) u
              order by u.positions[1], u.lexeme limit 1) end,
          case when kind = 'pr' then substring(entity_id from '#([0-9]+)$') end,
          (select u.lexeme
             from unnest(to_tsvector('english', coalesce(key_cell, ''))) u
            order by u.positions[1], u.lexeme limit 1)]) o,
             generate_series(1, 3) n
       where length(o) >= n) as of
  )
  select w.p, w.p = any (l.of)
    from l, (select distinct left(x, n) as p
               from unnest(tsvector_to_array(fts_a)) x, generate_series(1, 3) n
              where length(x) >= n
                and (n = 1 or left(x, 1) not in ('-', '+', '/'))) w
  union all
  select '', true
$fn$;

create or replace function sync.name_prefixes(fts_a tsvector, title text, kind text, entity_id text, key_cell text)
returns table (initial text, leads boolean)
language sql immutable parallel safe as $fn$
  with u as materialized (
    select array(select distinct lower(m[1])
                   from regexp_matches(coalesce(title, '') || ' ' || coalesce(key_cell, ''),
                                       '\m([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\M',
                                       'gi') m) as ids,
           regexp_replace(coalesce(title, ''),
                          '\m[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\M',
                          ' ', 'gi') as bare_title,
           regexp_replace(coalesce(key_cell, ''),
                          '\m[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\M',
                          ' ', 'gi') as bare_key
  )
  select p.initial, p.leads
    from u
   cross join lateral sync.name_word_prefixes(
           case when cardinality(u.ids) = 0 then fts_a
                else to_tsvector('english', u.bare_title) ||
                     case when strpos(u.bare_title, '/') > 0
                          then to_tsvector('english', translate(u.bare_title, '/', ' '))
                          else ''::tsvector end ||
                     case when kind = 'ticket'
                          then to_tsvector('english', substr(entity_id, strpos(entity_id, ':') + 1))
                          else ''::tsvector end ||
                     case when kind = 'pr'
                          then to_tsvector('english', coalesce(substring(entity_id from '#([0-9]+)$'), ''))
                          else ''::tsvector end ||
                     to_tsvector('english', u.bare_key) end,
           u.bare_title, kind, entity_id, u.bare_key) p
  union all
  select x.id, x.id in (lower(left(ltrim(coalesce(title, '')), 36)),
                        lower(left(ltrim(coalesce(key_cell, '')), 36)))
    from u, unnest(u.ids) x (id)
$fn$;

create table sync.item_initial_uuid_whole (
  whole boolean primary key default true check (whole)
);
-- A mirror that holds nothing yet has nothing to rewrite.
insert into sync.item_initial_uuid_whole (whole)
select true where not exists (select from sync.item);

-- The rewrite: the next `n` items past `after` (by id, bytewise), each one
-- that holds a UUID in its title or key and has no row for it given all its
-- rows again, the ones it held taken away first. `0095`'s fill's shape:
-- `last` is the last item looked at, null when none is past `after`;
-- `skipped` how many of them a running sync held.
create function sync.rewrite_item_initial_uuids_beside(after text, n integer,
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
                 cross join lateral (select lower(regexp_substr(
                          coalesce(i.title, '') || ' ' || coalesce(i.key_cell, ''),
                          '\m[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\M',
                          1, 1, 'i')) as id) u
                 where i.entity_id = any (batch)
                   and u.id is not null
                   and not exists (select from sync.item_initial x
                                    where x.entity_id = i.entity_id and x.initial = u.id));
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
