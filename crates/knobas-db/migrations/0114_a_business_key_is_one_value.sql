-- 0114_a_business_key_is_one_value.sql -- a business key's value is
-- written to `sync.item_initial` whole, and by its first characters, and
-- not by the first characters of every lexeme the parser cuts it into; and
-- the rows written before are rewritten behind the app (#3052, spec #3047).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- An Orchestra process is titled by its model and its business keys,
-- `itokeb frame · trace_id: 4eb1a580-253e-5727-8b6a-c890815b70e6,
-- extOrderId: ORD-2024-0001`, and its kept messages and trace by that
-- title after a word of their own. The `english` parser cuts the trace id
-- into eight lexemes (`4eb1a580-253e`, `4eb1a580`, `253e`, `5727`, `-8`,
-- `b6a-c890815b70e6`, `b6a`, `c890815b70e6`), and `sync.name_prefixes`
-- wrote each one's first one, two and three characters: about 29 rows an
-- item, 9 M rows and 1.45 GB with the index on a synthetic Orchestra
-- mirror of 302,000 items (2026-12-17). A business key's value is one
-- value, whatever its shape, a trace id no more than an order number: it
-- is found pasted, typed whole or by its start, and never by a piece
-- inside it (Björn, 2026-12-17).
--
-- ## What a business key is
--
-- knobas stores no business key of its own. An item's title carries them,
-- as the Orchestra adapter writes them and `docs/adapters/` asks an adapter
-- to: last, after the title's last ` · `, as `name: value` pairs
-- separated by `, ` (`sync.title_keys`). A name is one run of characters
-- with no space and no colon, and a value runs to the next comma; a value
-- may be empty. The text after the last ` · ` is a title's keys only where
-- every piece of it is such a pair, so `Payout · new scheduler` holds
-- none. Nothing is read of a value's shape. The key cell is not a business
-- key: it says where the item sits (a repository, a space, a scenario),
-- and its words are written as before.
--
-- ## What changes
--
-- * **`sync.name_prefixes`.** Each non-empty value of a title's keys is
--   one row whole, lower case, and one row for each of its first one, two
--   and three characters; none of them leads, since the keys come last.
--   The other rows are those of the title with the values taken out (the
--   names stay, so `trace_id: …` still gives `trace` and `id`): the
--   weight-A vector worked out again from it as `sync.item.fts` works it
--   out (`0072`), where the title holds a value; the stored vector as before
--   where it holds none. `sync.name_word_prefixes` is `0095`'s function
--   under a new name, the empty start's row included. Both triggers and the
--   fill call `sync.name_prefixes`, so they write the new rows from now on.
-- * **The rows written before are rewritten behind the app**
--   (`knobas_core::item_initial::fill`, after the fill of `0095`):
--   `sync.rewrite_item_initial_keys_beside` takes the next items past one,
--   and gives each whose title holds a value it has no row for all its rows
--   again, the ones it held taken away first. `sync.item_initial_keys_whole`
--   (one row) says it has passed over every item.
--
-- ## Why behind the app
--
-- Rewriting in one pass here would take every row of every such item away
-- and write most of them again before the window opens: tens of seconds on
-- a mirror of 300,000 Orchestra items. The long-words pass took such passes
-- out of `0093` and `0094` (2026-11-16, part two). And the table stays
-- marked whole (`sync.item_initial_whole`) while the rewrite runs: the rows
-- not yet rewritten answer as they did, a piece of a value finding it, so
-- the launcher never falls back to ranking every match, which for `trace`
-- on that mirror is seconds.
--
-- ## Cost
--
-- A split of the title's last part on each row a sync writes; a vector
-- worked out again for an item whose title holds a value. A mirror that
-- holds nothing yet is marked rewritten at once.

-- A title's business keys: `vals`, the distinct non-empty values, lower
-- case, and `bare`, the title with every value taken out and its names
-- kept. Both null where the title holds no keys.
create function sync.title_keys(title text, out vals text[], out bare text)
language sql immutable parallel safe as $fn$
  with t as (
    select coalesce(title, '') as title,
           split_part(coalesce(title, ''), ' · ', -1) as tail
  ), p as (
    select t.title, t.tail, x.ord,
           regexp_match(x.piece, '^\s*([^\s:]+):(?:\s+(.*?))?\s*$') as m
      from t, regexp_split_to_table(t.tail, ',') with ordinality as x(piece, ord)
     where strpos(t.title, ' · ') > 0
  )
  select case when count(*) > 0 and bool_and(p.m is not null) then
              coalesce(array_agg(distinct lower(btrim(p.m[2])))
                         filter (where nullif(btrim(p.m[2]), '') is not null), '{}') end,
         case when count(*) > 0 and bool_and(p.m is not null) then
              left(min(p.title), length(min(p.title)) - length(min(p.tail)))
              || string_agg(p.m[1] || ':', ', ' order by p.ord) end
    from p
$fn$;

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
  with k as materialized (
    select case when cardinality(t.vals) > 0 then t.vals end as vals,
           case when cardinality(t.vals) > 0 then t.bare end as bare
      from sync.title_keys(title) t
  )
  select r.initial, bool_or(r.leads)
    from (select p.initial, p.leads
            from k
           cross join lateral sync.name_word_prefixes(
                   case when k.vals is null then fts_a
                        else to_tsvector('english', k.bare) ||
                             case when strpos(k.bare, '/') > 0
                                  then to_tsvector('english', translate(k.bare, '/', ' '))
                                  else ''::tsvector end ||
                             case when kind = 'ticket'
                                  then to_tsvector('english', substr(entity_id, strpos(entity_id, ':') + 1))
                                  else ''::tsvector end ||
                             case when kind = 'pr'
                                  then to_tsvector('english', coalesce(substring(entity_id from '#([0-9]+)$'), ''))
                                  else ''::tsvector end ||
                             to_tsvector('english', coalesce(key_cell, '')) end,
                   coalesce(k.bare, title), kind, entity_id, key_cell) p
          union all
          select v.initial, false
            from k
           cross join unnest(k.vals) x (val)
           cross join lateral (select x.val
                               union
                               select left(x.val, n) from generate_series(1, 3) n
                                where length(x.val) > n) v (initial)) r
   group by r.initial
$fn$;

create table sync.item_initial_keys_whole (
  whole boolean primary key default true check (whole)
);
-- A mirror that holds nothing yet has nothing to rewrite.
insert into sync.item_initial_keys_whole (whole)
select true where not exists (select from sync.item);

-- The rewrite: the next `n` items past `after` (by id, bytewise), each one
-- whose title holds a business key's value it has no row for given all its
-- rows again, the ones it held taken away first. `0095`'s fill's shape:
-- `last` is the last item looked at, null when none is past `after`;
-- `skipped` how many of them a running sync held.
create function sync.rewrite_item_initial_keys_beside(after text, n integer,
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
