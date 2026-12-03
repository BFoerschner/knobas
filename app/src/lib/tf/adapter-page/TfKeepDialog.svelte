<!--
  *Keep finished…* on an adapter page's rail (#2753, ADR-0068): the shell's dialog for a scope that is a parent of an
  expiring kind's items. For the parent and for each group seen under it, a keep time per resting state: set there, or
  *Inherit*, which says what applies and where it comes from (the group's parent, the source, the adapter's suggestion).
  The nearest setting wins. A choice saves at once and the next sync applies it, so the dialog has no footer; the
  adapter never sees any of it. It arrives on the parent's first state, the field it is for.
-->
<script lang="ts" module>
  import type { Keep, KeepFrom, ParentKindKeeps } from "../../ipc/sources";

  /** The bridge calls this dialog makes; a test's stand-ins otherwise. */
  export interface KeepDialogPorts {
    read: (source: string, parent: string) => Promise<ParentKindKeeps[]>;
    save: (source: string, parent: string, group: string | null, kind: string, state: string, keep: Keep | null) => Promise<ParentKindKeeps[]>;
  }
</script>

<script lang="ts">
  import { ipcErrorMessage } from "../../ipc";
  import { parentKeeps, setParentKeep } from "../../ipc/sources";
  import { push } from "../../shell/toasts.svelte";
  import TfDialog from "../settings/TfDialog.svelte";
  import { KEEP_NOTE, KEEPS, keepWords } from "../keeps";

  const BRIDGE: KeepDialogPorts = {
    read: (source, parent) => parentKeeps(source, parent),
    save: (source, parent, group, kind, state, keep) => setParentKeep(source, parent, group, kind, state, keep),
  };

  let {
    source,
    parent,
    label,
    onclose,
    ports = BRIDGE,
  }: {
    source: string;
    /** The parent's entity id. */
    parent: string;
    /** The parent as its rail row names it: *Reefer lane*. */
    label: string;
    onclose: () => void;
    ports?: KeepDialogPorts;
  } = $props();

  let kinds = $state<ParentKindKeeps[] | null>(null);
  let failed = $state<string | null>(null);
  let saving = $state(false);

  $effect(() => {
    const [id, at] = [source, parent];
    let dead = false;
    void ports.read(id, at).then(
      (next) => {
        if (!dead) kinds = next;
      },
      (cause: unknown) => {
        if (!dead) failed = ipcErrorMessage(cause);
      },
    );
    return () => {
      dead = true;
    };
  });

  /** Where an inherited value comes from, in words. */
  function fromWords(from: KeepFrom): string {
    if (from === "parent") return `from ${label}`;
    if (from === "source") return "from the source";
    return "the adapter's suggestion";
  }

  /** The *Inherit* choice: what applies and where it comes from, *Inherit: 7 days, from the source*. */
  function inheritWords(keep: Keep, from: KeepFrom): string {
    return `Inherit: ${keep === "none" ? "do not keep" : keepWords(keep)}, ${fromWords(from)}`;
  }

  function scopeName(kind: ParentKindKeeps, group: string | null): string {
    return group === null ? label : `${kind.group_label ?? "Group"} ${group}`;
  }

  async function choose(select: HTMLSelectElement, kind: ParentKindKeeps, group: string | null, state: string, was: string) {
    const keep = select.value === "" ? null : (select.value as Keep);
    saving = true;
    try {
      kinds = await ports.save(source, parent, group, kind.kind, state, keep);
      const where = scopeName(kind, group);
      push({
        text: keep === null ? `${where} inherits how long ${state} ${kind.plural.toLowerCase()} stay.` : `${where} keeps ${state} ${kind.plural.toLowerCase()}: ${keepWords(keep).toLowerCase()}.`,
        subject: `keep:${source}:${parent}:${group ?? ""}:${kind.kind}:${state}`,
      });
    } catch (cause) {
      select.value = was;
      push({ text: `Could not save the keep time for ${label}: ${ipcErrorMessage(cause)}`, tone: "err" });
    } finally {
      saving = false;
    }
  }
</script>

<TfDialog title="Keep finished items in {label}" {onclose}>
  {#snippet body()}
    {#if failed !== null}
      <p class="tf-cfail">Could not read the keep times: {failed}</p>
    {:else if kinds !== null && kinds.length === 0}
      <p class="tf-dsub">Nothing under {label} leaves the mirror on its own.</p>
    {:else if kinds !== null}
      {#each kinds as kind, k (kind.kind)}
        {#each kind.scopes as scope, g (scope.group)}
          {@const where = scopeName(kind, scope.group)}
          <section class="tf-keep-scope">
            <h3>{where}</h3>
            {#each scope.states as state, n (state.value)}
              {@const now = state.keep ?? ""}
              <div class="tf-stg-row">
                <div class="tf-stg-l">{kind.plural}, {state.value}</div>
                <div class="tf-stg-c">
                  <select
                    class="tf-stg-in"
                    aria-label="Keep {state.value} {kind.plural.toLowerCase()} in {where}"
                    data-arrive={k === 0 && g === 0 && n === 0 ? "" : undefined}
                    value={now}
                    disabled={saving}
                    onchange={(event) => void choose(event.currentTarget, kind, scope.group, state.value, now)}
                  >
                    <option value="">{inheritWords(state.inherited, state.from)}</option>
                    {#each KEEPS as keep (keep)}
                      <option value={keep}>{keepWords(keep)}</option>
                    {/each}
                  </select>
                </div>
              </div>
            {/each}
          </section>
        {/each}
      {/each}
      <p class="tf-stg-note">{KEEP_NOTE}</p>
    {/if}
  {/snippet}
</TfDialog>
