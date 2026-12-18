-- 0119_a_batch_read_again_writes_what_differs.sql -- the field resolver
-- writes only the rows that differ from what is stored, and the mention
-- resolver builds each declaration's part once an item (#2999).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says. Two function bodies; no
-- table changes and no row is rewritten.
--
-- ## Why
--
-- A changed declaration has the start read each owed item again (`0112`), and
-- fields and mentions were half of that time. The plans of one batch of 1,000
-- Jira tickets on the saved scale database (39,770 items, 2026-12-18):
--
-- * **Fields: the time was in the writes.** Working out the 10,000 rows took
--   111 of the insert's 846 ms with the plan's timers on; the rest wrote
--   them, each with its index entries and its foreign key's check. The
--   delete before it, 111 ms more, read the whole table to find the same
--   rows. Both together wrote 13 MB of WAL a batch to change nothing.
-- * **Mentions: the time was in the reads.** Each place the pasted read names
--   `dd.decl` built the object again, around the kind's whole declaration.
--
-- ## What changes
--
-- * **Fields** are worked out as before and compared with the stored rows.
--   Only a row that is new, gone or holds another value is written. The
--   comparison is a full join, which PostgreSQL can only hash or merge: a
--   wrong estimate cannot make it a nested loop. The rows to delete are found
--   by where they lie (`ctid`, read by this same statement), so the delete
--   reads no other row. The delete and the upsert touch different keys, so
--   neither depends on which of them runs first.
-- * **Equal entries of two adapters are read once**: the value depends on the
--   item and the paths alone.
-- * **Mentions** are read from the declaration cut to `sync.mention_paths`,
--   the only keys the read opens, and the object is built once an item and
--   declaration (`offset 0` keeps the planner from pasting it into each
--   place). The cut leaves out null members, which the read takes as it takes
--   a missing one. The rows are deleted and written as before: writing only
--   the differing ones saved 14 ms a batch where nothing had changed and cost
--   up to 11 ms where something had.
--
-- A batch of 1,000 tickets, median of ten, old and new in turn: fields 263 ms
-- to 74 where nothing had changed, 246 to 118 where one adapter's paths had,
-- 217 to 168 on a first write; mentions 318 to 88.
--
-- The rows are the rows written before: `knobas-app`'s
-- `tests/it/item_resolvers.rs` holds both to the bodies of `0063` and `0109`.
-- The pasted reads are byte for byte `0076`'s and `0109`'s.

create or replace function sync.resolve_item_fields(ids text[]) returns void
language plpgsql as $fn$
begin
  with fresh as (
    select i.entity_id, kp.field, kp.paths,
           (select nullif(btrim(i.payload #>> c.segs), '') from (select array(select jsonb_array_elements_text(case when jsonb_typeof(p) = 'array' then p else '[]'::jsonb end)) as segs, ord from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'f']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'f'] else '[]'::jsonb end) with ordinality as t(p, ord)) c where jsonb_typeof(i.payload #> c.segs) = 'string' and nullif(btrim(i.payload #>> c.segs), '') is not null order by c.ord limit 1) as value
      from (select x.entity_id, x.source_id, x.kind, x.payload #> '{}'::text[] as payload
              from (select distinct u.id from unnest(ids) as u(id)) u
              join sync.item x on x.entity_id = u.id
            offset 0) i
      join (select distinct kp.p->>'kind' as kind, fl.field, kp.p->fl.field as paths
              from sync.parent_declaration d
             cross join lateral jsonb_array_elements(case when jsonb_typeof(d.payload_paths) = 'array'
                                                          then d.payload_paths else '[]'::jsonb end) as kp(p)
             cross join unnest(sync.item_field_names()) as fl(field)
             where jsonb_typeof(kp.p->fl.field) = 'array'
               and jsonb_array_length(kp.p->fl.field) > 0
            offset 0) kp on kp.kind = i.kind
     cross join lateral (select jsonb_build_object(i.source_id, jsonb_build_object(i.kind,
                           jsonb_build_object('f', kp.paths))) as decl offset 0) dd),
  held as (
    select f.ctid as at, f.entity_id, f.field, f.paths, f.value
      from sync.item_field f where f.entity_id = any(ids)),
  diff as materialized (
    select n.entity_id, n.field, n.paths, n.value, h.at
      from fresh n
      full join held h on h.entity_id = n.entity_id and h.field = n.field and h.paths = n.paths
     where n.entity_id is null or h.entity_id is null or n.value is distinct from h.value),
  gone as (
    delete from sync.item_field f
     where f.ctid = any (array(select d.at from diff d where d.entity_id is null)))
  insert into sync.item_field (entity_id, field, paths, value)
  select d.entity_id, d.field, d.paths, d.value from diff d where d.entity_id is not null
  on conflict (entity_id, field, paths) do update set value = excluded.value;
end
$fn$;

create or replace function sync.resolve_item_mentions(ids text[]) returns void
language plpgsql as $fn$
begin
  delete from sync.item_mention m using unnest(ids) as u(id) where m.entity_id = u.id;
  insert into sync.item_mention (entity_id, paths, mention, at)
  select i.entity_id, kp.paths, m.mention,
         max(case when pg_input_is_valid(m.created, 'timestamptz')
                  then m.created::timestamptz end) as at
    from (select x.entity_id, x.source_id, x.kind, x.payload #> '{}'::text[] as payload
            from unnest(ids) as u(id)
            join sync.item x on x.entity_id = u.id
           where x.kind = any (array(
                   select unnest(sync.mention_kinds_reached(d.payload_paths))
                     from sync.parent_declaration d))
          offset 0) i
    join (select distinct kp.p->>'kind' as kind, sync.mention_paths(kp.p) as paths
            from sync.parent_declaration d
           cross join lateral jsonb_array_elements(case when jsonb_typeof(d.payload_paths) = 'array'
                                                        then d.payload_paths else '[]'::jsonb end) as kp(p)
           where sync.declares_mentions(kp.p)
          offset 0) kp on kp.kind = i.kind
   cross join lateral (select jsonb_build_object(i.source_id, jsonb_build_object(i.kind, kp.paths)) as decl
                       offset 0) dd
   cross join lateral (select ms.value as mention, ct.created from (select e.n, (select e.entry #>> b.segs from (select array(select jsonb_array_elements_text(case when jsonb_typeof(bq.bp) = 'array' then bq.bp else '[]'::jsonb end)) as segs, bq.bord from jsonb_array_elements(case when jsonb_typeof(w.p->'body') = 'array' then w.p->'body' else '[]'::jsonb end) with ordinality as bq(bp, bord)) b where jsonb_typeof(e.entry #> b.segs) = 'string' and btrim(e.entry #>> b.segs) <> '' order by b.bord limit 1) as body, (select e.entry #>> t.segs from (select array(select jsonb_array_elements_text(case when jsonb_typeof(tq.tp) = 'array' then tq.tp else '[]'::jsonb end)) as segs, tq.tord from jsonb_array_elements(case when jsonb_typeof(w.p->'created') = 'array' then w.p->'created' else '[]'::jsonb end) with ordinality as tq(tp, tord)) t where jsonb_typeof(e.entry #> t.segs) = 'string' and btrim(e.entry #>> t.segs) <> '' order by t.tord limit 1) as created, e.entry, w.p as paths from (select c.p, array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end)) as segs from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'comments']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'comments'] else '[]'::jsonb end) with ordinality as c(p, ord) where cardinality(array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end))) > 0 and jsonb_typeof(i.payload #> array(select jsonb_array_elements_text(case when jsonb_typeof(c.p->'at') = 'array' then c.p->'at' else '[]'::jsonb end))) = 'array' order by c.ord limit 1) w cross join lateral jsonb_array_elements(i.payload #> w.segs) with ordinality as e(entry, n) where jsonb_typeof(e.entry) = 'object') ct cross join lateral (select nullif(btrim(el.elem #>> mq.entry_segs), '') as value from (select array(select jsonb_array_elements_text(case when jsonb_typeof(mp.p->'at') = 'array' then mp.p->'at' else '[]'::jsonb end)) as at_segs, array(select jsonb_array_elements_text(case when jsonb_typeof(mp.p->'entry') = 'array' then mp.p->'entry' else '[]'::jsonb end)) as entry_segs from jsonb_array_elements(case when jsonb_typeof(ct.paths->'mentions') = 'array' then ct.paths->'mentions' else '[]'::jsonb end) as mp(p)) mq cross join lateral jsonb_array_elements(case when jsonb_typeof(ct.entry #> mq.at_segs) = 'array' then ct.entry #> mq.at_segs else '[]'::jsonb end) as el(elem) where jsonb_typeof(el.elem #> mq.entry_segs) = 'string' and nullif(btrim(el.elem #>> mq.entry_segs), '') is not null) ms where ct.body is not null union all select rm.value, (select nullif(btrim(i.payload #>> c.segs), '') from (select array(select jsonb_array_elements_text(case when jsonb_typeof(p) = 'array' then p else '[]'::jsonb end)) as segs, ord from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'created']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'created'] else '[]'::jsonb end) with ordinality as t(p, ord)) c where jsonb_typeof(i.payload #> c.segs) = 'string' and nullif(btrim(i.payload #>> c.segs), '') is not null order by c.ord limit 1) from (select nullif(btrim(e.elem #>> c.entry_segs), '') as value from (select array(select jsonb_array_elements_text(case when jsonb_typeof(cand->'at') = 'array' then cand->'at' else '[]'::jsonb end)) as at_segs, array(select jsonb_array_elements_text(case when jsonb_typeof(cand->'entry') = 'array' then cand->'entry' else '[]'::jsonb end)) as entry_segs from jsonb_array_elements(case when jsonb_typeof(dd.decl::jsonb #> array[i.source_id, i.kind, 'mentions']) = 'array' then dd.decl::jsonb #> array[i.source_id, i.kind, 'mentions'] else '[]'::jsonb end) as cands(cand)) c cross join lateral jsonb_array_elements(case when jsonb_typeof(i.payload #> c.at_segs) = 'array' then i.payload #> c.at_segs else '[]'::jsonb end) as e(elem) where jsonb_typeof(e.elem #> c.entry_segs) = 'string' and nullif(btrim(e.elem #>> c.entry_segs), '') is not null) rm) as m
   group by i.entity_id, kp.paths, m.mention;
end
$fn$;
