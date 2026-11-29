//! A declared field read through `sync.item_field` (#2184, migration `0063`,
//! ADR-0019's pattern): the database keeps each item's status, assignee
//! and project as [`crate::declared_string!`] reads them, and a read that
//! would walk every ticket's payload for one of them probes that table by
//! the item's id instead.

/// The stored declaration of the row `$row`'s source and kind, as a lateral
/// relation `(decl)` shaped like a bound [`Declarations`](crate::payload::Declarations)
/// jsonb, `{<source_id>: {<kind>: <its KindPaths>}}`: so a statement that
/// binds no declarations reads a role with the `declared_*!` macros all the
/// same, `$decl` being `"<alias>.decl"` (#2364).
///
/// The declaration is the database's stored copy (`sync.parent_declaration`,
/// ADR-0019) of the adapter the source is configured with, which bring-up and
/// every search command write, as `crate::project::list` reads it. No row
/// where the source is not configured, its adapter stored nothing, or its
/// kind is not declared: joined `cross join lateral`, the row drops out; an
/// adapter that lists a kind twice (the contract battery refuses it) gives
/// its first entry, the one every reader takes; a
/// `left join lateral … on true` keeps it with a null `decl`, which every
/// `declared_*!` macro reads as a miss.
#[macro_export]
macro_rules! stored_declaration {
    ($row:literal) => {
        concat!(
            "(select jsonb_build_object(",
            $row,
            ".source_id, jsonb_build_object(",
            $row,
            ".kind, kp.p)) as decl
               from knobas.source_config sc
               join sync.parent_declaration pd on pd.adapter_kind = sc.kind
              cross join lateral jsonb_array_elements(
                case when jsonb_typeof(pd.payload_paths) = 'array'
                     then pd.payload_paths else '[]'::jsonb end) with ordinality as kp(p, ord)
              where sc.id = ",
            $row,
            ".source_id and kp.p->>'kind' = ",
            $row,
            ".kind
              order by kp.ord
              limit 1)"
        )
    };
}

/// The kinds each configured source's stored declaration frames `$frame`
/// (`'pipeline'` or `'run'`, a SQL string literal), as a table expression
/// `(source_id, kind)`, one row a source and kind: how a statement that binds
/// no declarations finds a source's pipelines or runs by their frame, not by
/// a list of kind names (#2707). The declaration is the database's stored
/// copy (`sync.parent_declaration`, ADR-0019) of the adapter the source is
/// configured with; a kind listed twice gives its first entry, as
/// [`stored_declaration!`] does.
#[doc(hidden)]
#[macro_export]
macro_rules! stored_frame_kinds {
    ($frame:literal) => {
        concat!(
            "(select f.source_id, f.kind
     from (select distinct on (sc.id, kp.p->>'kind') sc.id as source_id,
                  kp.p->>'kind' as kind, kp.p->>'frame' as frame
             from knobas.source_config sc
             join sync.parent_declaration pd on pd.adapter_kind = sc.kind
            cross join lateral jsonb_array_elements(
              case when jsonb_typeof(pd.payload_paths) = 'array'
                   then pd.payload_paths else '[]'::jsonb end) with ordinality as kp(p, ord)
            where kp.p->>'kind' is not null
            order by sc.id, kp.p->>'kind', kp.ord) f
    where f.frame = ",
            $frame,
            ")"
        )
    };
}

/// Every configured source's stored `parent` key candidates (#2684), one row
/// per source and kind that declares a parent key, as `(source_id, kind,
/// c1_t, c2_t, c3_t, c1_o, c1_a, c2_o, c2_a, c3_o, c3_a, pairs)`: the database's stored
/// declarations (`sync.parent_declaration`, ADR-0019), resolved once a
/// statement for a statement that reads the parent key of a source's items
/// in bulk ([`stored_parent_key!`]).
///
/// `pairs` is every candidate and key path in declaration order, each the
/// two whole paths [`crate::declared_parent_key_candidates!`] gives it
/// (`[full_o, full_a]`), and `c1` to `c3` are the first three as `text[]`,
/// with `_t` the candidate's own `at`, null where there are fewer. A kind listed twice gives its first entry,
/// as [`stored_declaration!`] does.
#[macro_export]
macro_rules! stored_parent_keys {
    () => {
        concat!(
            "(select g.source_id, g.kind,
                     array(select jsonb_array_elements_text(g.ats->0)) as c1_t,
                     case when jsonb_array_length(g.pairs) > 1
                          then array(select jsonb_array_elements_text(g.ats->1)) end as c2_t,
                     case when jsonb_array_length(g.pairs) > 2
                          then array(select jsonb_array_elements_text(g.ats->2)) end as c3_t,
                     array(select jsonb_array_elements_text(g.pairs->0->0)) as c1_o,
                     array(select jsonb_array_elements_text(g.pairs->0->1)) as c1_a,
                     case when jsonb_array_length(g.pairs) > 1
                          then array(select jsonb_array_elements_text(g.pairs->1->0)) end as c2_o,
                     case when jsonb_array_length(g.pairs) > 1
                          then array(select jsonb_array_elements_text(g.pairs->1->1)) end as c2_a,
                     case when jsonb_array_length(g.pairs) > 2
                          then array(select jsonb_array_elements_text(g.pairs->2->0)) end as c3_o,
                     case when jsonb_array_length(g.pairs) > 2
                          then array(select jsonb_array_elements_text(g.pairs->2->1)) end as c3_a,
                     g.pairs
                from (select c.source_id, c.kind,
                             jsonb_agg(jsonb_build_array(to_jsonb(c.full_o), to_jsonb(c.full_a))
                                       order by c.ord, c.kord) as pairs,
                             jsonb_agg(to_jsonb(c.at_segs) order by c.ord, c.kord) as ats
                        from (select d.source_id, d.kind, t.ord, kq.kord, ",
            $crate::declared_segments!("t.p->'at'"),
            " as at_segs, ",
            $crate::declared_segments!("t.p->'at'"),
            " || ",
            $crate::declared_segments!("kq.kp"),
            " as full_o, ",
            $crate::declared_segments!("t.p->'at'"),
            " || '{-1}'::text[] || ",
            $crate::declared_segments!("kq.kp"),
            " as full_a
               from (select distinct on (sc.id, kp.p->>'kind') sc.id as source_id,
                            kp.p->>'kind' as kind, kp.p
                       from knobas.source_config sc
                       join sync.parent_declaration pd on pd.adapter_kind = sc.kind
                      cross join lateral jsonb_array_elements(
                        case when jsonb_typeof(pd.payload_paths) = 'array'
                             then pd.payload_paths else '[]'::jsonb end) with ordinality as kp(p, ord)
                      where kp.p->>'kind' is not null
                      order by sc.id, kp.p->>'kind', kp.ord) d
              cross join lateral jsonb_array_elements(
                case when jsonb_typeof(d.p->'parent') = 'array' then d.p->'parent'
                     else '[]'::jsonb end) with ordinality as t(p, ord)
              cross join lateral jsonb_array_elements(
                case when jsonb_typeof(t.p->'key') = 'array' then t.p->'key'
                     else '[]'::jsonb end) with ordinality as kq(kp, kord)
              where cardinality(",
            $crate::declared_segments!("t.p->'at'"),
            ") > 0) c
                       group by c.source_id, c.kind) g)"
        )
    };
}

/// The parent key of the row `i` under its source's and kind's row `$pk` of
/// [`stored_parent_keys!`] (#2684): [`crate::declared_parent_key!`]'s rule,
/// the first candidate whose parent carries a key, as one expression.
///
/// The first three candidates are spelled out, so an item costs a few path
/// reads and no subquery, and the seeds can compare it as the fixed read
/// they replace did; a kind declaring more reads the rest through `pairs`.
/// Walking the declaration once an item cost the epic seed 300 ms where the
/// fixed read took 15 ms on 40,000 tickets, and a join over the candidates
/// 70 ms.
#[macro_export]
macro_rules! stored_parent_key {
    ($pk:literal) => {
        concat!(
            "coalesce(",
            $crate::parent_key_at!(@slot $pk, "c1"),
            ", ",
            $crate::parent_key_at!(@slot $pk, "c2"),
            ", ",
            $crate::parent_key_at!(@slot $pk, "c3"),
            ", case when jsonb_array_length(",
            $pk,
            ".pairs) > 3 then (select ",
            $crate::parent_key_at!("pkr.o", "pkr.a"),
            " from (select array(select jsonb_array_elements_text(e.v->0)) as o,
                           array(select jsonb_array_elements_text(e.v->1)) as a, e.n
                      from jsonb_array_elements(",
            $pk,
            ".pairs) with ordinality as e(v, n) where e.n > 3) pkr where ",
            $crate::parent_key_at!("pkr.o", "pkr.a"),
            " is not null order by pkr.n limit 1) end)"
        )
    };
}

/// A row's declared string for `$field`, stored where it can be and walked
/// where it cannot: the stored value of `i`'s `$field` whose `paths` are the
/// candidates `$decl` gives `i`'s source and kind, and `$walk` -- the read
/// the statement made before, which must be [`crate::first_string_of!`]'s
/// rule over those same candidates -- where no stored row has them.
///
/// **Equal to `$walk` by construction.** A stored value is
/// [`crate::declared_string!`] over the stored paths and the item's record,
/// recomputed whenever either changes; a row is read only when its paths
/// are the ones the statement binds. So a read binding declarations the
/// database never stored -- a test's own, an adapter not yet written down
/// -- walks, as it always did, and so does an item whose kind declares no
/// such field. Pinned by `knobas-app`'s `tests/it/item_field.rs`.
///
/// One index probe per row (`item_field_entity_idx`), where the walk
/// detoasted the payload: about 2 µs against 20 µs for a Jira ticket's
/// status on 2,500 tickets. `offset 0` keeps the probe one subplan rather
/// than one per reference.
///
/// `$decl` is where the statement binds the declarations; `i` is the
/// `sync.item` row, as for every payload macro.
#[macro_export]
macro_rules! stored_string {
    ($decl:literal, $field:literal, $($walk:tt)+) => {
        concat!(
            "(select case when sf.a is null then ",
            $($walk)+,
            " else sf.a[1] end from (select (select array[f.value] from sync.item_field f \
              where f.entity_id = i.entity_id and f.field = '",
            $field,
            "' and f.paths = (",
            $decl,
            "::jsonb #> array[i.source_id, i.kind, '",
            $field,
            "']) limit 1) as a offset 0) sf)"
        )
    };
}

/// [`stored_string!`] for a statement that reads one field of many tickets:
/// the same answer, joined rather than probed per row (#2184). On a mirror
/// of small records the per-row probe cost what the walk it replaced did
/// (2 µs a ticket on 15,000 records of a few hundred bytes), where a hash
/// join costs a fraction of it.
///
/// After `from sync.item i`: the stored row of `i`'s `$field` whose `paths`
/// are the candidates `$decl` gives `i`'s source and kind, as `$alias`
/// (`sync.item_field` holds at most one per item, field and paths). Read it
/// through [`stored_or!`].
#[macro_export]
macro_rules! stored_join {
    ($alias:literal, $decl:literal, $field:literal) => {
        concat!(
            " left join sync.item_field ",
            $alias,
            " on ",
            $alias,
            ".entity_id = i.entity_id and ",
            $alias,
            ".field = '",
            $field,
            "' and ",
            $alias,
            ".paths = (",
            $decl,
            "::jsonb #> array[i.source_id, i.kind, '",
            $field,
            "']) "
        )
    };
}

/// Whether `sync.item_field` holds a `$field` row for `i` under the paths
/// `$paths` (an expression: the candidates the statement's declarations give
/// `i`'s source and kind), decided from the stored declarations alone and not
/// from `i`'s own rows (the scale pass, 2026-11-10): a statement that tests a
/// stored value against a set it built once, a hashed subplan, needs to know
/// where that set answers without probing every item for its row.
///
/// The test is the one `sync.resolve_item_fields` (migration `0063`) writes
/// by: a row exists for every item, field and non-empty array of candidates a
/// stored declaration of the item's kind gives that field, whatever its
/// value. The triggers keep that true in the transaction that writes an item
/// or a declaration, so where this holds the row is there, and where it does
/// not the statement walks, as [`stored_string!`] does. Pinned by
/// `knobas-app`'s `tests/it/item_field.rs`.
#[macro_export]
macro_rules! stored_under {
    ($field:literal, $paths:literal) => {
        concat!(
            "(i.kind, ",
            $paths,
            ") in (select kp.p->>'kind', kp.p->'",
            $field,
            "' from sync.parent_declaration spd cross join lateral jsonb_array_elements(\
               case when jsonb_typeof(spd.payload_paths) = 'array' \
                    then spd.payload_paths else '[]'::jsonb end) as kp(p) \
              where jsonb_typeof(kp.p->'",
            $field,
            "') = 'array' and jsonb_array_length(kp.p->'",
            $field,
            "') > 0)"
        )
    };
}

/// [`stored_join!`]'s value where there is a row, `$walk` -- the read the
/// statement made before, [`crate::first_string_of!`]'s rule over the same
/// candidates -- where there is none.
#[macro_export]
macro_rules! stored_or {
    ($alias:literal, $($walk:tt)+) => {
        concat!(
            "(case when ",
            $alias,
            ".entity_id is null then ",
            $($walk)+,
            " else ",
            $alias,
            ".value end)"
        )
    };
}

/// The CTE `card_keys (source_id, k)`: for each source the declarations
/// `$decl` name, the key a ticket's stored card (`sync.item_card`, migration
/// `0075`) is read under for those declarations (`sync.card_key`), computed
/// once a statement.
#[macro_export]
macro_rules! card_keys {
    ($decl:literal) => {
        concat!(
            "card_keys as materialized (select d.source_id, sync.card_key(",
            $decl,
            "::jsonb -> d.source_id) as k from jsonb_object_keys(case when jsonb_typeof(",
            $decl,
            "::jsonb) = 'object' then ",
            $decl,
            "::jsonb else '{}'::jsonb end) as d(source_id))"
        )
    };
}

/// After a relation `$row` that carries `entity_id` and `source_id`: the
/// ticket's stored card as `$alias` (migration `0075`), its row read under
/// the key [`card_keys!`] gives its source, so a joined row holds every card
/// field as the payload macros read it under the bound declarations. Null
/// columns where there is no such row: a ticket not filled yet, a source whose
/// declarations the database did not store, anything that is not a ticket.
/// Read a field through `case when $alias.entity_id is null then <the walk>
/// else $alias.<field> end`.
#[macro_export]
macro_rules! card_join {
    ($alias:literal, $row:literal) => {
        concat!(
            " left join card_keys ",
            $alias,
            "_k on ",
            $alias,
            "_k.source_id = ",
            $row,
            ".source_id left join sync.item_card ",
            $alias,
            " on ",
            $alias,
            ".entity_id = ",
            $row,
            ".entity_id and ",
            $alias,
            ".paths_key = ",
            $alias,
            "_k.k "
        )
    };
}
