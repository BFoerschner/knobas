-- 0109_the_names_an_adapter_says_are_mentioned.sql -- `sync.item_mention`
-- holds the accounts each item's adapter **declares** it mentions, in place
-- of the names `0079` read out of the body after an `@` or a `[~` (#2683,
-- spec #2638). The Inbox's mention rule (`knobas_core::inbox`) reads it.
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- knobas found "somebody mentioned you" by searching an item's text for
-- `@name` or `[~name]`, which are Gitea's and Jira's spellings. A source
-- that writes a mention another way never reached the Inbox. Now each
-- comment entry a kind declares (`CommentPath::mentions`, #2682) and the
-- record itself (`KindPaths::mentions`: its title, a description, a page's
-- body) say which accounts they mention, and the adapter fills those lists
-- from its own spelling. No name is read out of a text outside an adapter:
-- `0079`'s `sync.mention_tokens` goes, and with it its triggers.
--
-- ## What is stored, and what it depends on
--
-- For each item and each stored adapter declaration of its kind
-- (`sync.parent_declaration`) that declares a mention (`sync.declares_mentions`):
-- one row per account `knobas_core::declared_mentions!` yields over that
-- declaration, with `paths`, the declaration's `comments`, `mentions` and
-- `created` (`sync.mention_paths`), and `at`, the newest instant among the
-- entries naming that account: a comment's `created`, or the record's own
-- for a mention outside the thread. Null where none of them is dated; the
-- rule then dates the mention by the item's own date. The read is pasted
-- below as the macro's expansion with `$decl` = `dd.decl`, `dd.decl` being
-- `{<the item's source_id>: {<its kind>: <the declaration>}}`;
-- `knobas-core`'s `tests/it/inbox.rs` holds the stored text to the macro's
-- current expansion.
--
-- **A reader uses the rows only where `paths` equals what the declarations
-- it binds give that item's source and kind**, and walks the payload for a
-- source no stored declaration of the kind matches (`0080`'s rule for
-- `sync.item_reviewer`). So a stored name is the walk's answer by
-- construction.
--
-- **The stored rows depend on the item and on `sync.parent_declaration`, and
-- on nothing else** (ADR-0019): no reader's name is in them. Every item is
-- stored whatever its liveness. **A backup rebuilds it, never carries it**:
-- the `sync` schema is not in an archive (§16.12).
--
-- ## When it is recomputed
--
-- * **A write to `sync.item`**: the rows a statement inserted, and the rows
--   an update changed `source_id`, `kind` or `payload` of, in `0081`'s
--   trigger functions, restated here with one line more each. A batch of a
--   kind no stored declaration gives mentions opens no payload. A delete
--   cascades. A change to `body_text` alone no longer reaches it.
-- * **A change to `sync.parent_declaration`**: every item of a kind the
--   changed rows' old or new declarations give mentions, by a trigger of its
--   own. A truncate empties the table.
--
-- The lock is `0028`'s: the item triggers hold `(627, 0)` shared, the
-- declaration trigger takes it exclusive, and only after it has seen a
-- changed row that reaches a kind.
--
-- ## First start
--
-- One pass over the items of the kinds whose stored declaration gives
-- mentions. None does until a source's adapter writes them: Jira's,
-- Gitea's and Confluence's cursors move with this change (Jira 7, Gitea 5,
-- Confluence 5), so each of their sources syncs in full once after the
-- upgrade, and its items are stored as they are written.

drop trigger item_mention_on_insert on sync.item;
drop trigger item_mention_on_update on sync.item;
drop function sync.item_mention_inserted();
drop function sync.item_mention_changed();
drop table sync.item_mention;
drop function sync.mention_tokens(text);

create table sync.item_mention (
  entity_id text collate "C" not null references sync.item (entity_id) on delete cascade,
  paths     jsonb not null,
  mention   text not null,
  at        timestamptz,
  primary key (mention, entity_id, paths)
);
create index item_mention_entity_idx on sync.item_mention (entity_id);

-- What a declaration's stored mentions depend on: its thread, its own
-- mentions and its `created`, which dates them. The key a reader compares.
create function sync.mention_paths(p jsonb) returns jsonb
language sql immutable parallel safe as $fn$
  select jsonb_strip_nulls(jsonb_build_object(
           'comments', p->'comments', 'mentions', p->'mentions', 'created', p->'created'))
$fn$;

-- Whether a declaration says where any mention is: a non-empty `mentions`
-- of its own, or of one of its `comments`.
create function sync.declares_mentions(p jsonb) returns boolean
language sql immutable parallel safe as $fn$
  select (jsonb_typeof(p->'mentions') = 'array' and jsonb_array_length(p->'mentions') > 0)
      or exists (select 1
                   from jsonb_array_elements(case when jsonb_typeof(p->'comments') = 'array'
                                                  then p->'comments' else '[]'::jsonb end) as c(cp)
                  where jsonb_typeof(c.cp->'mentions') = 'array'
                    and jsonb_array_length(c.cp->'mentions') > 0)
$fn$;

-- The kinds whose declaration gives mentions.
create function sync.mention_kinds_reached(payload_paths jsonb) returns text[]
language sql immutable as $fn$
  select coalesce(array_agg(distinct kp.p->>'kind'), '{}')
    from jsonb_array_elements(case when jsonb_typeof(payload_paths) = 'array'
                                   then payload_paths else '[]'::jsonb end) as kp(p)
   where jsonb_typeof(kp.p->'kind') = 'string'
     and sync.declares_mentions(kp.p)
$fn$;

-- The batch's rows of a kind that reaches mentions are read once, their
-- payloads opened once (`0076`'s fence), and no other row's payload is
-- opened at all.
create function sync.resolve_item_mentions(ids text[]) returns void
language plpgsql as $fn$
begin
  delete from sync.item_mention m using unnest(ids) as u(id) where m.entity_id = u.id;
  insert into sync.item_mention (entity_id, paths, mention, at)
  select i.entity_id, sync.mention_paths(kp.p), m.mention,
         max(case when pg_input_is_valid(m.created, 'timestamptz')
                  then m.created::timestamptz end)
    from (select x.entity_id, x.source_id, x.kind, x.payload #> '{}'::text[] as payload
            from unnest(ids) as u(id)
            join sync.item x on x.entity_id = u.id
           where x.kind = any (array(
                   select unnest(sync.mention_kinds_reached(d.payload_paths))
                     from sync.parent_declaration d))
          offset 0) i
    join (select kp.p
            from sync.parent_declaration d
           cross join lateral jsonb_array_elements(case when jsonb_typeof(d.payload_paths) = 'array'
                                                        then d.payload_paths else '[]'::jsonb end) as kp(p)
           where sync.declares_mentions(kp.p)
          offset 0) kp on kp.p->>'kind' = i.kind
   cross join lateral (select jsonb_build_object(i.source_id, jsonb_build_object(i.kind, kp.p)) as decl) dd
   cross join lateral (select ms.value as mention, ct.created from (select e.n, (select e.entry #>> b.segs from (select array(select jsonb_array_elements_text(case when jsonb_typeof(bq.bp) = 'array' then bq.bp else '[]'::jsonb end)) as segs, bq.bord from jsonb_array_elements(case when jsonb_typeof(w.p->'body') = 'array' then w.p->'body' else '[]'::jsonb end) with ordinality as bq(bp, bord)) b where jsonb_typeof(e.entry #> b.segs) = 'string' and btrim(e.entry #>> b.segs) <> '' order by b.bord limit 1) as body, (select e.entry #>> t.segs from (select array(select jsonb_array_elements_text(case when jsonb_typeof(tq.tp) = 'array' then tq.tp else '[]'::jsonb end)) as segs, tq.tord from jsonb_array_elements(case when jsonb_typeof(w.p->'created') = 'array' then w.p->'created' else '[]'::jsonb end) with ordinality as tq(tp, tord)) t where jsonb_typeof(e.entry #> t.segs) = 'string' and btrim(e.entry #>> t.segs) <> '' order by t.tord limit 1) as created, e.entry, w.p as paths from (select c.p, array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end)) as segs from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'comments']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'comments'] else '[]'::jsonb end) with ordinality as c(p, ord) where cardinality(array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end))) > 0 and jsonb_typeof(i.payload #> array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end))) = 'array' order by c.ord limit 1) w cross join lateral jsonb_array_elements(i.payload #> w.segs) with ordinality as e(entry, n) where jsonb_typeof(e.entry) = 'object') ct cross join lateral (select nullif(btrim(el.elem #>> mq.entry_segs), '') as value from (select array(select jsonb_array_elements_text(case when jsonb_typeof(mp.p->'at') = 'array' then mp.p->'at' else '[]'::jsonb end)) as at_segs, array(select jsonb_array_elements_text(case when jsonb_typeof(mp.p->'entry') = 'array' then mp.p->'entry' else '[]'::jsonb end)) as entry_segs from jsonb_array_elements(case when jsonb_typeof(ct.paths->'mentions') = 'array' then ct.paths->'mentions' else '[]'::jsonb end) as mp(p)) mq cross join lateral jsonb_array_elements(case when jsonb_typeof(ct.entry #> mq.at_segs) = 'array' then ct.entry #> mq.at_segs else '[]'::jsonb end) as el(elem) where jsonb_typeof(el.elem #> mq.entry_segs) = 'string' and nullif(btrim(el.elem #>> mq.entry_segs), '') is not null) ms where ct.body is not null union all select rm.value, (select nullif(btrim(i.payload #>> c.segs), '') from (select array(select jsonb_array_elements_text(case when jsonb_typeof(p) = 'array' then p else '[]'::jsonb end)) as segs, ord from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'created']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'created'] else '[]'::jsonb end) with ordinality as t(p, ord)) c where jsonb_typeof(i.payload #> c.segs) = 'string' and nullif(btrim(i.payload #>> c.segs), '') is not null order by c.ord limit 1) from (select nullif(btrim(e.elem #>> c.entry_segs), '') as value from (select array(select jsonb_array_elements_text(case when jsonb_typeof(cand->'at') = 'array' then cand->'at' else '[]'::jsonb end)) as at_segs, array(select jsonb_array_elements_text(case when jsonb_typeof(cand->'entry') = 'array' then cand->'entry' else '[]'::jsonb end)) as entry_segs from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'mentions']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'mentions'] else '[]'::jsonb end) as cands(cand)) c cross join lateral jsonb_array_elements(case when jsonb_typeof(i.payload #> c.at_segs) = 'array' then i.payload #> c.at_segs else '[]'::jsonb end) as e(elem) where jsonb_typeof(e.elem #> c.entry_segs) = 'string' and nullif(btrim(e.elem #>> c.entry_segs), '') is not null) rm) as m
   group by i.entity_id, sync.mention_paths(kp.p), m.mention;
end
$fn$;

create function sync.resolve_kind_mentions(kinds text[]) returns void
language sql as $fn$
  select sync.resolve_item_mentions(
    array(select i.entity_id from sync.item i where i.kind = any(kinds)))
$fn$;

-- Every item of every kind a stored declaration gives mentions. No other
-- item has a row, so there is none to remove.
create function sync.resolve_all_item_mentions() returns void
language sql as $fn$
  select sync.resolve_kind_mentions(array(
    select unnest(sync.mention_kinds_reached(d.payload_paths))
      from sync.parent_declaration d))
$fn$;

-- `0081`'s, restated with the mentions.
create or replace function sync.item_inserted() returns trigger
language plpgsql as $fn$
declare
  ids text[];
begin
  ids := array(select n.entity_id from new_rows n);
  if cardinality(ids) = 0 then
    return null;
  end if;
  perform pg_advisory_xact_lock_shared(627, 0);
  perform sync.resolve_item_parents(ids);
  perform sync.resolve_item_revisions(ids);
  perform sync.resolve_item_projects(ids);
  perform sync.resolve_item_pipelines(ids);
  perform sync.resolve_item_fields(ids);
  perform sync.resolve_item_cards(ids);
  perform sync.resolve_item_reviewers(ids);
  perform sync.resolve_item_rows(ids);
  perform sync.resolve_item_mentions(ids);
  return null;
end
$fn$;

-- `0081`'s, restated with the mentions.
create or replace function sync.item_updated() returns trigger
language plpgsql as $fn$
declare
  ids text[];
  moved text[];
begin
  perform pg_advisory_xact_lock_shared(627, 0);
  -- Both joins of the statement's rows are `execute`d, so each is planned
  -- on this statement's row counts: a cached plan kept the estimate of the
  -- first statement that fired it, and the one a stamp-only batch left (no
  -- row) joined 500 rows to 500 by nested loop, 40 ms a batch.
  execute $q$
    select array(
      select n.entity_id from new_rows n
        left join old_rows o on o.entity_id = n.entity_id
       where o.entity_id is null
          or o.source_id is distinct from n.source_id
          or o.kind is distinct from n.kind
          or o.payload is distinct from n.payload)
  $q$ into ids;
  if cardinality(ids) > 0 then
    perform sync.resolve_item_parents(ids);
    perform sync.resolve_item_revisions(ids);
    perform sync.resolve_item_projects(ids);
    perform sync.resolve_item_pipelines(ids);
    perform sync.resolve_item_fields(ids);
    perform sync.resolve_item_cards(ids);
    perform sync.resolve_item_reviewers(ids);
    perform sync.resolve_item_rows(ids);
    perform sync.resolve_item_mentions(ids);
    -- The key cell of a row whose source, kind or payload changed, written
    -- only where it differs. A ticket has none, so one that stores none is
    -- not read.
    update sync.item i
       set key_cell = k.cell
      from (select x.entity_id, sync.key_cell_of(x.source_id, x.kind, x.payload) as cell
              from sync.item x
             where x.entity_id = any(ids)
               and (x.kind <> 'ticket' or x.key_cell is not null)) k
     where i.entity_id = k.entity_id
       and i.key_cell is distinct from k.cell;
  end if;
  -- Every other updated row keeps its parents, its project and its pipeline
  -- and gets its new time. Only a row whose time moved is written, and only
  -- such a row is looked up, its new time read from `sync.item` by key.
  execute $q$
    select array(
      select n.entity_id from new_rows n
        join old_rows o on o.entity_id = n.entity_id
       where coalesce(o.item_updated_at, o.synced_at)
               is distinct from coalesce(n.item_updated_at, n.synced_at)
          or o.item_updated_at is distinct from n.item_updated_at)
  $q$ into moved;
  if cardinality(moved) = 0 then
    return null;
  end if;
  update sync.item_parent p
     set at = coalesce(n.item_updated_at, n.synced_at)
    from sync.item n
   where p.entity_id = any(moved)
     and n.entity_id = p.entity_id
     and p.at is distinct from coalesce(n.item_updated_at, n.synced_at);
  update sync.item_project p
     set at = coalesce(n.item_updated_at, n.synced_at)
    from sync.item n
   where p.entity_id = any(moved)
     and n.entity_id = p.entity_id
     and p.at is distinct from coalesce(n.item_updated_at, n.synced_at);
  update sync.item_pipeline p
     set at = n.item_updated_at
    from sync.item n
   where p.entity_id = any(moved)
     and n.entity_id = p.entity_id
     and p.at is distinct from n.item_updated_at;
  return null;
end
$fn$;

create function sync.parent_declaration_mentions() returns trigger
language plpgsql as $fn$
declare
  kinds text[];
begin
  if tg_op = 'TRUNCATE' then
    perform pg_advisory_xact_lock(627, 0);
    delete from sync.item_mention;
    return null;
  end if;
  if tg_op = 'INSERT' then
    kinds := array(select unnest(sync.mention_kinds_reached(n.payload_paths)) from new_rows n);
  elsif tg_op = 'DELETE' then
    kinds := array(select unnest(sync.mention_kinds_reached(o.payload_paths)) from old_rows o);
  else
    kinds := array(
      select unnest(sync.mention_kinds_reached(n.payload_paths)) from new_rows n
      union
      select unnest(sync.mention_kinds_reached(o.payload_paths)) from old_rows o);
  end if;
  if cardinality(kinds) = 0 then
    return null;
  end if;
  perform pg_advisory_xact_lock(627, 0);
  perform sync.resolve_kind_mentions(kinds);
  return null;
end
$fn$;
create trigger parent_declaration_mentions_on_insert after insert on sync.parent_declaration
  referencing new table as new_rows
  for each statement execute function sync.parent_declaration_mentions();
create trigger parent_declaration_mentions_on_update after update on sync.parent_declaration
  referencing old table as old_rows new table as new_rows
  for each statement execute function sync.parent_declaration_mentions();
create trigger parent_declaration_mentions_on_delete after delete on sync.parent_declaration
  referencing old table as old_rows
  for each statement execute function sync.parent_declaration_mentions();
create trigger parent_declaration_mentions_on_truncate after truncate on sync.parent_declaration
  for each statement execute function sync.parent_declaration_mentions();

-- Every item mirrored before this migration. No lock, as `0063`'s last
-- statement takes none: migrations run at bring-up, before any sync.
select sync.resolve_all_item_mentions();
analyze sync.item_mention;
