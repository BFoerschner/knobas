-- 0118_a_business_key_is_no_piece_of_the_word_list.sql -- the word list
-- (`sync.word`, `0100`) holds a business key's value whole where it is a
-- word, and none of the pieces the parser cuts it into; the list written
-- before is read again behind the app (spec #3047's final review, #3063).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- Story 31 of spec #3047: typo correction never offers a word nothing
-- searchable finds. Since `0117` a value is one word of `sync.item.fts`
-- (Björn's ruling of 2026-12-18), but `sync.words_of` still read the title
-- and the body whole with the `simple` parser: the trace id
-- `4eb1a580-253e-5727-8b6a-c890815b70e6` gave the list `c890815b70e6`,
-- and `ORD_2024_0001` gave `ord`. A typo the picker read as such a piece
-- asked for a word no vector holds, and found nothing.
--
-- ## What changes
--
-- * **`sync.words_of`** reads a title with business keys (`sync.title_keys`)
--   as `sync.item_vector` does: the title with its values taken out, and
--   the body with every place it says one of them taken out
--   (`sync.values_pattern`). Each value is a word of the list whole where
--   it is one by `0100`'s rule (a letter, then 2 to 39 letters and digits:
--   `env: production` gives `production`), and else none. A title without
--   keys gives what it gave. Every writer of the list reads it through this
--   function: the triggers, the fill, `0116`'s flip and the picker's read
--   of a run's changed items.
-- * **`sync.word_keys_whole`** (one row) says the list has been read again
--   since. A mirror that holds nothing yet is marked at once.
-- * **`sync.words_anew()`**: where that row is missing, empties the list,
--   unmarks it (`sync.word_whole`, `sync.word_filled_to`) and marks the
--   row, in one transaction, once no run that wrote a word is under way
--   (a lock on `sync.word`). `knobas_core::word_list::fill` calls it first,
--   behind the app, and then reads every item again as it read them after
--   `0100`. `0100` keeps no count of who holds a word, so a piece cannot be
--   taken out alone. Until the fill marks the list whole again the launcher
--   corrects no word, as before the list was first whole, and the picker
--   reads its words whole at its next reload once the mark has moved.
--
-- ## The first start
--
-- Writes no row (`docs/decisions/2026-11-16-a-word-many-rows-hold.md`, part
-- two): a function replaced, a table of one row made and marked only on an
-- empty mirror. The list is emptied behind the app, by one statement of the
-- fill, not here.

create or replace function sync.words_of(title text, body text) returns setof text
language sql immutable parallel safe as $fn$
  with k as (
    select coalesce(cardinality(k.vals), 0) > 0 as keyed, k.vals, k.bare
      from sync.title_keys(title) k
  ), t as (
    select case when k.keyed then k.bare else coalesce(title, '') end as named,
           case when k.keyed
                then regexp_replace(coalesce(body, ''), sync.values_pattern(k.vals), ' ', 'gi')
                else coalesce(body, '') end as said,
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

create table sync.word_keys_whole (
  whole boolean primary key default true check (whole)
);
-- A mirror that holds nothing yet has no word to read again.
insert into sync.word_keys_whole (whole)
select true where not exists (select from sync.item);

-- The list read again, once: emptied and unmarked for the fill, where it
-- was not since `0118`. True where it did.
create function sync.words_anew() returns boolean
language plpgsql as $fn$
begin
  if exists (select from sync.word_keys_whole) then
    return false;
  end if;
  -- A run under way wrote no word the list already held, and its items are
  -- not yet the fill's to see: wait for it, so its words are read after.
  lock table sync.word in share row exclusive mode;
  delete from sync.word;
  delete from sync.word_whole;
  delete from sync.word_filled_to;
  insert into sync.word_keys_whole default values on conflict do nothing;
  return true;
end
$fn$;
