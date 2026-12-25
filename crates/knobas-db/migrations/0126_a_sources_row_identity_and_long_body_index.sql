-- 0126_a_sources_row_identity_and_long_body_index.sql -- two mirror safeguards:
--
-- * `knobas.source_config.instance_id` (#3236): an immutable identity per
--   configuration row, so an in-flight run of a removed source cannot overwrite
--   the position or tombstone hold of a new source added under the same id.
-- * `sync.indexable_body` (#3243): cap the body prefix fed to `to_tsvector` in
--   `sync.item_vector` (`0117`) and `sync.words_of` (`0118`) well below
--   PostgreSQL's 1 MiB tsvector limit while keeping `sync.item.body_text`
--   whole, so a page with a large pasted log is stored whole and searchable by
--   its title and its beginning.
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- * **Row identity (#3236)**: `run_locked` updated `knobas.source_config` by
--   `id` alone. Removing a source and adding another under the same id while
--   the old run was still in flight let the old run store its position and
--   hold onto the new row. `created_at` is a transaction timestamp and not
--   guaranteed distinct across fast remove-and-add; a generated UUID per row
--   is.
-- * **Long bodies (#3243)**: a wiki page with more than ~1 MiB of pasted logs
--   exceeded PostgreSQL's 1 MiB `tsvector` limit (`54000`), leaving the item
--   out of the mirror under #3231. Indexing only the leading ~250 KB (on a
--   UTF-8 character boundary) stores the page whole in `sync.item` and keeps
--   it searchable by title and beginning text, while non-text index overflows
--   (overlong title, author, URL or id) remain guarded by #3231.
--
-- ## The first start
--
-- `alter table knobas.source_config add column instance_id` fills the few
-- configuration rows in place; no mirror table is rewritten. The two replaced
-- functions take effect on subsequent writes.

alter table knobas.source_config
  add column instance_id uuid not null default gen_random_uuid();

-- The leading slice of `body_text` fed to `to_tsvector`: untouched up to
-- 250 KB, otherwise bounded to at most 300 KB (well under PostgreSQL's 1 MiB
-- `tsvector` limit) on a valid UTF-8 character boundary.
create or replace function sync.indexable_body(body_text text) returns text
language sql immutable parallel safe as $fn$
  select case
    when body_text is null then ''
    when octet_length(body_text) <= 250000 then body_text
    when octet_length(left(body_text, 250000)) <= 300000 then left(body_text, 250000)
    when octet_length(left(body_text, 125000)) <= 300000 then left(body_text, 125000)
    else left(body_text, 62500)
  end
$fn$;

-- `0117`'s `sync.item_vector`, reading `sync.indexable_body(body_text)` so an
-- oversized body does not exceed PostgreSQL's `tsvector` limit while
-- `sync.item.body_text` still stores the full text.
create or replace function sync.item_vector(title text, kind text, entity_id text, key_cell text,
                                            body_text text)
returns tsvector
language plpgsql immutable parallel safe as $fn$
declare
  vals text[];
  bare text;
  named text := coalesce(title, '');
  body text := sync.indexable_body(body_text);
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

-- `0118`'s `sync.words_of`, with the same body cap so the word-list triggers
-- never fail with `54000` on an oversized body either.
create or replace function sync.words_of(title text, body text) returns setof text
language sql immutable parallel safe as $fn$
  with k as (
    select coalesce(cardinality(k.vals), 0) > 0 as keyed, k.vals, k.bare
      from sync.title_keys(title) k
  ), t as (
    select case when k.keyed then k.bare else coalesce(title, '') end as named,
           case when k.keyed
                then regexp_replace(sync.indexable_body(body), sync.values_pattern(k.vals), ' ', 'gi')
                else sync.indexable_body(body) end as said,
           case when k.keyed then k.vals else '{}'::text[] end as vals
      from k
  )
  select w
    from t, unnest(tsvector_to_array(to_tsvector('simple', t.named || ' ' || t.said))) w
   where w ~ '^[[:alpha:]][[:alnum:]]{2,39}$'
  union
  select v
    from t, unnest(t.vals) v
   where v ~ '^[[:alpha:]][[:alnum:]]{2,39}$'
$fn$;
