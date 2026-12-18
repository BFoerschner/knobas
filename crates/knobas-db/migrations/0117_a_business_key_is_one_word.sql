-- 0117_a_business_key_is_one_word.sql -- a business key's value is one
-- word of `sync.item.fts`, and of its copy in `sync.item_search`, as it is
-- one row of `sync.item_initial` (`0114`); the typed text is read so that
-- a value's every start finds it; and the vectors written before are
-- rewritten behind the app (#3063, spec #3047).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Björn's ruling of 2026-12-18: a business key's value is one word in the
-- full-text column and in the picker, just as it is in the first-letter
-- index. Typing a piece inside a value finds nothing, whatever the parser
-- would cut it into, and a value is found pasted, typed whole or by its
-- start, under *Titles* and *Everything*. The `english` parser cut the
-- trace id `4eb1a580-253e-5727-8b6a-c890815b70e6` into eight lexemes, so
-- `c890` and `253e` found it, and `ORD_2024_0001` into three, so `2024`
-- found it. And a start that ends inside one of those lexemes missed:
-- `4eb1a580-25` is lexed `'4eb1a580' <-> '-25'` on the query side, which
-- no row's lexemes match, so starts of 10 to 12 and of 25 to 35 characters
-- found nothing.
--
-- ## What changes
--
-- * **`sync.item_vector`**: what `fts` holds. For a title without business
--   keys (`sync.title_keys`), `0072`'s expression, unchanged. For one with
--   keys, the same expression over the title with its values taken out
--   (`bare`), and each value one lexeme at weight A, lower case, as the
--   first-letter index writes it. The body is read the same way: where it
--   says a value of the title's keys (not inside a longer run of letters
--   and digits, case aside), that place is taken out of the text and the
--   value is one lexeme at weight B. A value only the body holds is text.
-- * **`fts` is no longer a generated column** (`drop expression`, which
--   changes the catalogue and writes no row). Two triggers before a write
--   store `sync.item_vector` in it: every insert, and an update that
--   changed one of the five columns it is worked out from. They are named
--   to fire after `item_key_cell`, which sets the key cell on an insert.
-- * **`item_search_on_update`** (`0077`) fired `after update of fts`, which
--   PostgreSQL counts for a generated column when a column it is worked out
--   from is updated, and for a plain one only when `fts` itself is set. It
--   is made again over those five columns and `fts`, with the same `when`.
-- * **`sync.typed_query`**: the typed text as the launcher's words read it.
--   Each token is `websearch_to_tsquery` of it, as before, or that or the
--   token itself as one lexeme, lower case, where the parser reads it as
--   anything else: so `4eb1a580-25` is `'4eb1a580' <-> '-25' |
--   '4eb1a580-25'`, the last token's both a prefix while it is typed. A
--   text the parser reads as the token itself everywhere, or holding a
--   quote or `or`, is `websearch_to_tsquery` of it whole, as before. A
--   token left out (`-word`) is left out as before. A text of two tokens
--   and more, none left out, is also the whole text as one lexeme, so a
--   value with a space (`smith, john`) is found pasted and begun.
-- * **`sync.title_keys`** (`0114`): a comma ends a value only where what
--   follows it starts a pair, so a value may hold one (the spec's early
--   review); `0114`'s rewrite of the first-letter rows runs again.
--
-- ## The rewrite, behind the app
--
-- `set expression` rewrites `sync.item` and rebuilds `item_fts_idx` before
-- the window opens: 6.9 s at 100,000 rows on `0027`'s measurement, longer
-- on a mirror of 300,000 Orchestra items, where every title holds a key. A
-- first start after an upgrade writes no row
-- (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, part two). So the
-- column keeps the vectors it holds, and `sync.rewrite_item_vector_keys_beside`
-- stores the new one of every item whose title has a ` · ` and whose vector
-- differs, a batch at a time (`knobas_core::item_search::fill`, after the
-- search copies' fill), each update writing the search copy through its
-- trigger. `sync.item_vector_keys_whole` (one row) says it has passed over
-- every item; a mirror that holds nothing yet is marked at once. Until an
-- item is rewritten, it answers as it did: a piece of a value still finds
-- it, and a start of 10 to 12 characters does not.
--
-- ## Cost
--
-- A write of an item whose title holds keys splits the title's last part,
-- and reads the body once for each value and once more where it says one.
-- An item without keys is written as before. Numbers are in the PR.

-- `0114`'s keys, with a comma ending a value only where what follows it
-- starts a pair (`name:` and a space or the end): `customer: Smith, John,
-- ref: K-1` holds the values `smith, john` and `k-1`. `0114` split the part
-- at every comma, so a value holding one left a piece that was no pair,
-- and the whole part was no keys: whether a value was one word hung on its
-- shape (the spec's early review). The first piece must start a pair.
create or replace function sync.title_keys(title text, out vals text[], out bare text)
language sql immutable parallel safe as $fn$
  with t as (
    select coalesce(title, '') as title,
           split_part(coalesce(title, ''), ' · ', -1) as tail
  ), x as (
    select t.title, t.tail, x.ord, x.piece,
           x.piece ~ '^\s*[^\s:]+:(\s|$)' as starts
      from t, regexp_split_to_table(t.tail, ',') with ordinality as x(piece, ord)
     where strpos(t.title, ' · ') > 0
  ), g as (
    select x.title, x.tail, x.ord, x.piece,
           count(*) filter (where x.starts) over (order by x.ord) as pair
      from x
  ), p as (
    select min(g.title) as title, min(g.tail) as tail, g.pair,
           regexp_match(string_agg(g.piece, ',' order by g.ord),
                        '^\s*([^\s:]+):(?:\s+(.*?))?\s*$') as m
      from g
     group by g.pair
  )
  select case when count(*) > 0 and bool_and(p.pair > 0 and p.m is not null) then
              coalesce(array_agg(distinct lower(btrim(p.m[2])))
                         filter (where nullif(btrim(p.m[2]), '') is not null), '{}') end,
         case when count(*) > 0 and bool_and(p.pair > 0 and p.m is not null) then
              left(min(p.title), length(min(p.title)) - length(min(p.tail)))
              || string_agg(p.m[1] || ':', ', ' order by p.pair) end
    from p
$fn$;

-- The first-letter rows of an item whose value holds a comma were written
-- as words: `0114`'s rewrite passes over the items again, behind the app.
-- A mirror that holds nothing keeps its mark.
delete from sync.item_initial_keys_whole where exists (select from sync.item);

-- A run of values as lexemes, at positions 1 to n, in the order given: a
-- tsvector holds a lexeme's weight on its positions, and one without would
-- be lost to `ts_filter`. A value past the longest lexeme a tsvector holds
-- is left out.
create function sync.value_lexemes(vals text[]) returns tsvector
language sql immutable parallel safe as $fn$
  select coalesce(string_agg('''' || replace(replace(x.v, '\', '\\'), '''', '''''') || ''':' || x.n,
                             ' ' order by x.n)::tsvector,
                  ''::tsvector)
    from unnest(vals) with ordinality x (v, n)
   where octet_length(x.v) between 1 and 2046
$fn$;

-- A pattern that finds any of `vals` where it stands alone: no letter or
-- digit right before or after it. Every character that is not a letter,
-- digit or space is escaped; the longest value is tried first.
create function sync.values_pattern(vals text[]) returns text
language sql immutable parallel safe as $fn$
  select '(?<![[:alnum:]])(?:'
         || string_agg(regexp_replace(v, '([^[:alnum:][:space:]])', '\\\1', 'g'), '|'
                       order by length(v) desc, v)
         || ')(?![[:alnum:]])'
    from unnest(vals) v
$fn$;

-- What `sync.item.fts` holds for an item: `0072`'s expression for a title
-- without business keys; for one with keys, that expression over the title
-- with its values taken out and the body with every place it says one
-- taken out, and each value one lexeme, at A for the title, at B for the
-- body that says it.
create function sync.item_vector(title text, kind text, entity_id text, key_cell text,
                                 body_text text)
returns tsvector
language plpgsql immutable parallel safe as $fn$
declare
  vals text[];
  bare text;
  named text := coalesce(title, '');
  body text := coalesce(body_text, '');
  said text[] := '{}';
begin
  select k.vals, k.bare into vals, bare from sync.title_keys(title) k;
  if coalesce(cardinality(vals), 0) > 0 then
    named := bare;
    said := array(select v from unnest(vals) v
                   where body ~* sync.values_pattern(array[v])
                   order by v);
    if cardinality(said) > 0 then
      body := regexp_replace(body, sync.values_pattern(said), ' ', 'gi');
    end if;
  else
    vals := '{}';
  end if;
  return setweight(to_tsvector('english', named), 'A') ||
         setweight(case when strpos(named, '/') > 0
                        then to_tsvector('english', translate(named, '/', ' '))
                        else ''::tsvector end, 'A') ||
         setweight(case when kind = 'ticket'
                        then to_tsvector('english', substr(entity_id, strpos(entity_id, ':') + 1))
                        else ''::tsvector end, 'A') ||
         setweight(case when kind = 'pr'
                        then to_tsvector('english', coalesce(substring(entity_id from '#([0-9]+)$'), ''))
                        else ''::tsvector end, 'A') ||
         setweight(to_tsvector('english', coalesce(key_cell, '')), 'A') ||
         setweight(sync.value_lexemes(vals), 'A') ||
         setweight(to_tsvector('english', body), 'B') ||
         setweight(sync.value_lexemes(said), 'B');
end
$fn$;

alter table sync.item alter column fts drop expression;

create function sync.item_vector_written() returns trigger
language plpgsql as $fn$
begin
  new.fts := sync.item_vector(new.title, new.kind, new.entity_id, new.key_cell, new.body_text);
  return new;
end
$fn$;
-- After `item_key_cell` (row triggers of one event fire in name order).
create trigger item_vector_on_insert before insert on sync.item
  for each row execute function sync.item_vector_written();
create trigger item_vector_on_update
  before update of title, kind, entity_id, key_cell, body_text on sync.item
  for each row
  when ((old.title, old.kind, old.entity_id, old.key_cell, old.body_text)
        is distinct from (new.title, new.kind, new.entity_id, new.key_cell, new.body_text))
  execute function sync.item_vector_written();

drop trigger item_search_on_update on sync.item;
create trigger item_search_on_update
  after update of title, kind, entity_id, key_cell, body_text, fts on sync.item
  for each row when (old.fts is distinct from new.fts)
  execute function sync.item_search_changed();

create table sync.item_vector_keys_whole (
  whole boolean primary key default true check (whole)
);
-- A mirror that holds nothing yet has nothing to rewrite.
insert into sync.item_vector_keys_whole (whole)
select true where not exists (select from sync.item);

-- The rewrite: the next `n` items past `after` (by id, bytewise), each one
-- whose title has a ` · ` and whose vector is not `sync.item_vector`'s
-- given it. `0114`'s rewrite's shape: `last` is the last item looked at,
-- null when none is past `after`; `skipped` how many of them a running
-- sync held. The update writes the search copy through
-- `item_search_on_update`.
create function sync.rewrite_item_vector_keys_beside(after text, n integer,
                                                      out last text, out skipped integer)
language plpgsql as $fn$
declare
  looked text[];
  batch text[];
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
                  for no key update skip locked);
  update sync.item i
     set fts = v.fts
    from (select x.entity_id,
                 sync.item_vector(x.title, x.kind, x.entity_id, x.key_cell, x.body_text) as fts
            from sync.item x
           where x.entity_id = any (batch)
             and strpos(x.title, ' · ') > 0) v
   where i.entity_id = v.entity_id
     and i.fts is distinct from v.fts;
  last := looked[cardinality(looked)];
  skipped := cardinality(looked) - cardinality(batch);
end
$fn$;

-- `tsq` with its last lexeme a prefix, as the launcher has always made it:
-- null for a text of no lexeme, and as it is where its text does not end in
-- a quoted lexeme (a negated phrase, #1971).
create function sync.prefixed(tsq tsquery) returns tsquery
language sql immutable parallel safe as $fn$
  select case when tsq::text = '' then null::tsquery
              when right(tsq::text, 1) <> '''' then tsq
              else (tsq::text || ':*')::tsquery end
$fn$;

-- The typed text as the launcher's words read it, the last word a prefix
-- where `prefix_last` says it is still being typed (see the header).
create function sync.typed_query(raw text, prefix_last boolean) returns tsquery
language plpgsql immutable parallel safe as $fn$
declare
  tokens text[] := regexp_split_to_array(btrim(coalesce(raw, '')), '\s+');
  plain boolean := strpos(coalesce(raw, ''), '"') = 0
                   and not exists (select from unnest(tokens) t where lower(t) = 'or');
  token text;
  q tsquery;
  lexeme text;
  words text[] := '{}';
  alone text[] := '{}';
  any_alone boolean := false;
  part text;
  parts text[] := '{}';
  at integer;
  typed tsquery;
  whole text;
begin
  if plain then
    foreach token in array tokens loop
      -- A token of stop words or signs alone adds nothing, as in the whole
      -- text; asked of `to_tsvector` first, which says no notice for it.
      continue when to_tsvector('english', token) = ''::tsvector;
      q := websearch_to_tsquery('english', token);
      continue when q::text = '';
      lexeme := '''' || replace(replace(lower(token), '\', '\\'), '''', '''''') || '''';
      words := words || q::text;
      if left(token, 1) <> '-' and q::text <> lexeme and octet_length(token) < 2047 then
        alone := alone || lexeme;
        any_alone := true;
      else
        alone := alone || null::text;
      end if;
    end loop;
  end if;
  if not any_alone then
    q := websearch_to_tsquery('english', coalesce(raw, ''));
    typed := case when prefix_last then sync.prefixed(q) else q end;
  else
    for at in 1 .. cardinality(words) loop
      part := words[at];
      lexeme := alone[at];
      if prefix_last and at = cardinality(words) then
        part := sync.prefixed(part::tsquery)::text;
        lexeme := lexeme || ':*';
      end if;
      parts := parts || case when lexeme is null then '(' || part || ')'
                             else '(' || part || ' | ' || lexeme || ')' end;
    end loop;
    typed := array_to_string(parts, ' & ')::tsquery;
  end if;
  -- Words with spaces between them are also one value whole, begun or
  -- pasted (`customer: ACME Corp`), where none is left out. Stop words
  -- alone stay nothing, as before.
  if plain and typed is not null and typed::text <> '' and cardinality(tokens) > 1
     and not exists (select from unnest(tokens) t where left(t, 1) = '-')
     and octet_length(raw) < 2047 then
    whole := '''' || replace(replace(lower(array_to_string(tokens, ' ')), '\', '\\'),
                             '''', '''''') || ''''
             || case when prefix_last then ':*' else '' end;
    typed := typed || whole::tsquery;
  end if;
  return typed;
end
$fn$;
