-- 0107_what_an_installed_adapter_may_do.sql -- the permissions an installed
-- external adapter's manifest asks for, and which of them it holds (spec
-- #2638, #2659, ADR-0065 *The two permissions*, `CONTEXT.md#permission`).
--
-- Single-writer, like every migration. Announced under *Frozen surface* in
-- the PR, as `docs/contract.md` section 10.8 says.
--
-- ## `external_adapter.permissions`
--
-- The manifest's `permissions`, stored as written beside `hosts` and
-- `limits`: a JSON array of `{"id", "required", "without"}`, `id` one the
-- host knows (`credential`, `passwords`), `without` the author's one
-- sentence (`knobas_wasm_host::permission::Ask`). An install or an update
-- writes it from the release the reader confirmed, whose confirm hash covers
-- it. A row from before this migration asked for none.
--
-- ## `external_adapter.permissions_held`
--
-- The reader's choice: the ids of the asked permissions the adapter holds,
-- which every call's store answers to the component's `permissions` import.
-- Kept apart from what is asked, so a choice survives an update that asks
-- for the same permission again: an update holds a required permission, one
-- newly asked for (the confirm showed it), and one asked for and held before
-- (`knobas_wasm_host::permission::held_after_update`). An install holds every
-- one it confirmed; until the reader can switch an optional permission, an
-- optional one is held with the rest. An id that is not in `permissions` is
-- held by nothing.
--
-- Never called a grant: `knobas_source::grants` is what a credential may
-- write. Both columns are the `knobas` schema's, so a backup carries them and
-- a restore's reinstall holds what the backed-up install held.

alter table knobas.external_adapter
  add column permissions      jsonb  not null default '[]'::jsonb
    check (jsonb_typeof(permissions) = 'array'),
  add column permissions_held text[] not null default '{}';

comment on column knobas.external_adapter.permissions is
  'The permissions its manifest asks for, as written (#2659, ADR-0065): [{id, required, without}].';
comment on column knobas.external_adapter.permissions_held is
  'The ids of the asked permissions the reader granted and the adapter holds (#2659, ADR-0065).';
