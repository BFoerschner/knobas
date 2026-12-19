-- 0122_who_a_match_is_by.sql -- who an item is by, stored beside its search
-- vector in `sync.item_search`, so a search with an author is matched in the
-- copy alone (#3110).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- `0084` gave the copy what the match stage reads of a row beside its vector,
-- and left the author out. A query with `@me` or `by:` was matched through the
-- mirror's own rows instead: each row that holds the word cost its row of
-- `sync.item` and of `knobas.entity` before the author dropped it. `@me payout`
-- read 48,374 buffers for a word 5,000 of 100,000 rows hold, where `in:jira
-- payout` reads 11,182, and `@me` with a word every row holds 235,201.
--
-- ## What is stored
--
-- `author`, the mirror row's own value, null where nobody is named. No index:
-- the word's is the read, the author a test of the rows it finds, and a column
-- no index holds keeps the update of one heap-only (`0084`'s `fillfactor`).
--
-- ## When it is written
--
-- By every function that writes a row of the copy, each restated here with the
-- column and nothing else changed: the insert's and the changed vector's
-- triggers and the declaration's resolver as `0116` left them, the kept
-- columns' trigger and the fill of the unfilled rows as `0084` did. An author
-- that changes with no word changed writes the copy as a date that moves does.
-- A stamp of `synced_at` still writes nothing.
--
-- ## The rows written before
--
-- The first start after an upgrade writes no row
-- (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, part two): the column
-- is added to the catalogue alone. `sync.fill_item_search_author_beside` gives
-- the copies their authors behind the app (`knobas_core::item_search::fill`,
-- after the rewrite of `0117`), a batch at a time, stepping past an item a
-- running sync holds, as `0091`'s fills do. It writes only a copy whose author
-- differs, so a row nobody is named on is read and not written.
--
-- A null can't tell such a row from one not filled yet, so the fill has a mark:
-- `sync.item_search_author_whole`, one row once it has passed over every item.
-- Until then a search with an author reads the mirror's own rows, as before
-- (`knobas_search::corpus::Stored::authors`). No row goes back, since every
-- writer of the copy writes the author. A mirror that holds nothing yet is
-- marked at once.

alter table sync.item_search add column author text;

create table sync.item_search_author_whole (
  whole boolean primary key default true check (whole)
);
insert into sync.item_search_author_whole (whole)
select true where not exists (select from sync.item);

create or replace function sync.item_search_inserted() returns trigger
language plpgsql as $fn$
begin
  insert into sync.item_search (entity_id, fts, fts_a, kind, source_id, item_updated_at,
                                title_words, title_tail_words, key_words, author)
  select n.entity_id, n.fts, ts_filter(n.fts, '{a}'), n.kind, n.source_id, n.item_updated_at,
         n.title_words, n.title_tail_words, n.key_words, n.author
    from new_rows n
   where not exists (select from sync.unsearchable_kinds() u
                      where u.source_id = n.source_id and u.kind = n.kind)
      on conflict (entity_id) do update
     set fts = excluded.fts, fts_a = excluded.fts_a, kind = excluded.kind,
         source_id = excluded.source_id, item_updated_at = excluded.item_updated_at,
         title_words = excluded.title_words, title_tail_words = excluded.title_tail_words,
         key_words = excluded.key_words, author = excluded.author;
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
                                title_words, title_tail_words, key_words, author)
  values (new.entity_id, new.fts, ts_filter(new.fts, '{a}'), new.kind, new.source_id,
          new.item_updated_at, new.title_words, new.title_tail_words, new.key_words,
          new.author)
      on conflict (entity_id) do update
     set fts = excluded.fts, fts_a = excluded.fts_a, kind = excluded.kind,
         source_id = excluded.source_id, item_updated_at = excluded.item_updated_at,
         title_words = excluded.title_words, title_tail_words = excluded.title_tail_words,
         key_words = excluded.key_words, author = excluded.author;
  return null;
end
$fn$;

create or replace function sync.item_search_kept() returns trigger
language plpgsql as $fn$
begin
  execute $q$
    update sync.item_search sx
       set kind = n.kind, source_id = n.source_id, item_updated_at = n.item_updated_at,
           title_words = n.title_words, title_tail_words = n.title_tail_words,
           key_words = n.key_words, author = n.author
      from new_rows n
      join old_rows o on o.entity_id = n.entity_id
     where sx.entity_id = n.entity_id
       and (o.kind, o.source_id, o.item_updated_at, o.title_words, o.title_tail_words, o.key_words,
            o.author)
           is distinct from
           (n.kind, n.source_id, n.item_updated_at, n.title_words, n.title_tail_words, n.key_words,
            n.author)
  $q$;
  return null;
end
$fn$;

create or replace function sync.resolve_item_search(ids text[]) returns void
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
                                  title_words, title_tail_words, key_words, author)
    select i.entity_id, i.fts, ts_filter(i.fts, '{a}'), i.kind, i.source_id, i.item_updated_at,
           i.title_words, i.title_tail_words, i.key_words, i.author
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

create or replace function sync.fill_item_search(after text, n integer) returns text
language plpgsql as $fn$
declare
  batch text[];
begin
  batch := array(select s.entity_id from sync.item_search s
                  where s.entity_id > coalesce(after, '') and s.kind is null
                  order by s.entity_id limit n);
  if cardinality(batch) = 0 then
    return null;
  end if;
  update sync.item_search sx
     set kind = i.kind, source_id = i.source_id, item_updated_at = i.item_updated_at,
         title_words = i.title_words, title_tail_words = i.title_tail_words,
         key_words = i.key_words, author = i.author,
         fts = i.fts, fts_a = ts_filter(i.fts, '{a}')
    from sync.item i
   where sx.entity_id = any(batch)
     and sx.kind is null
     and i.entity_id = sx.entity_id;
  return batch[cardinality(batch)];
end
$fn$;

-- The fill: the next `n` items past `after` (by id, bytewise), each one's copy
-- given the item's author where it holds another. `last` is the last item
-- looked at, null when none is past `after`; `skipped` how many of them a
-- running sync held. The lock shared with `0091`'s fills keeps it and a
-- declaration's resolver, which takes copies out, from waiting on each other.
create function sync.fill_item_search_author_beside(after text, n integer,
                                                    out last text, out skipped integer)
language plpgsql as $fn$
declare
  looked text[];
  batch text[];
begin
  perform pg_advisory_xact_lock_shared(627, 0);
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
  update sync.item_search sx
     set author = i.author
    from sync.item i
   where i.entity_id = any (batch)
     and sx.entity_id = i.entity_id
     and sx.author is distinct from i.author;
  last := looked[cardinality(looked)];
  skipped := cardinality(looked) - cardinality(batch);
end
$fn$;
