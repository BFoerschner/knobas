-- 0110_when_an_item_expired.sql -- `knobas.entity.expired`, the mark that
-- a tombstone is an expiry, and `sync.expiry_check`, what a source's records
-- said of the paths an expiring kind declares (#2751, ADR-0068).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## Why
--
-- A kind may declare that its items expire: knobas removes an item that has
-- rested in a state longer than the reader keeps that state for, though its
-- source still has it. The item leaves every reader's view as a tombstoned
-- one does, so `deleted_at` is stamped as the sweep stamps it, and this mark
-- says the tombstone is an expiry and not the source's: the tombstone hold
-- (#2702) does not count it, and a reader can tell the two apart.
--
-- ## `knobas.entity.expired`
--
-- `true` only on a tombstone (`deleted_at is not null`), which the check
-- holds. The engine sets both in one statement (`knobas_sync::expiry`), and
-- an item the source hands again live clears both (`ENTITY_UPSERT`). In the
-- `knobas` schema beside `deleted_at`, so a backup carries the two together.
--
-- ## `sync.expiry_check`
--
-- One row per source and expiring kind once its records were judged: a row
-- with no miss is a kind whose finished instant (and group, where declared)
-- resolved on the records; a row with a miss is a kind whose expiry is off,
-- and `missed_path` is the declared path the health line names. No row: not
-- judged yet. Kept as `sync.role_check` (`0052`) keeps a role's verdict, for
-- the same reasons: derived from synced records, written in the run's
-- transaction, never in a backup, and dropped with its source.

alter table knobas.entity add column expired boolean not null default false;
alter table knobas.entity add constraint entity_expired_is_a_tombstone
  check (not expired or deleted_at is not null);

create table sync.expiry_check (
  source_id    text not null references knobas.source_config(id) on delete cascade,
  kind         text not null,
  missed_field text,
  missed_path  text,
  checked_at   timestamptz not null default now(),
  primary key (source_id, kind),
  constraint expiry_check_miss_whole check ((missed_field is null) = (missed_path is null))
);
