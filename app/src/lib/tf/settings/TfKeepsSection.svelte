<!--
  Settings › Sources › ⟨source⟩ › *Keep finished items* (#2752, ADR-0068):
  how long the source keeps each resting state of each kind whose items
  expire. The adapter's suggestion is where each starts, marked; a choice
  saves at once and the next sync applies it. A source with no expiring
  kind draws nothing.
-->
<script lang="ts" module>
  import type { Keep, KindKeeps } from "../../ipc/sources";

  /** The bridge calls this section makes; a test's stand-ins otherwise. */
  export interface KeepsPorts {
    read: (source: string) => Promise<KindKeeps[]>;
    save: (source: string, kind: string, state: string, keep: Keep | null) => Promise<KindKeeps[]>;
  }
</script>

<script lang="ts">
  import { ipcErrorMessage } from "../../ipc";
  import { setSourceKeep, sourceKeeps } from "../../ipc/sources";
  import { push } from "../../shell/toasts.svelte";
  import { KEEP_NOTE, KEEPS, keepChoice, keepToSave, keepWords } from "../keeps";

  const BRIDGE: KeepsPorts = {
    read: (source) => sourceKeeps(source),
    save: (source, kind, state, keep) => setSourceKeep(source, kind, state, keep),
  };

  let {
    source,
    name,
    ports = BRIDGE,
  }: {
    source: string;
    name: string;
    ports?: KeepsPorts;
  } = $props();

  let kinds = $state<KindKeeps[]>([]);
  let saving = $state(false);

  $effect(() => {
    const id = source;
    let dead = false;
    kinds = [];
    void ports
      .read(id)
      .then((next) => {
        if (!dead) kinds = next;
      })
      .catch(() => {});
    return () => {
      dead = true;
    };
  });

  async function choose(select: HTMLSelectElement, kind: KindKeeps, value: string, suggested: Keep, was: Keep) {
    const keep = select.value as Keep;
    saving = true;
    try {
      kinds = await ports.save(source, kind.kind, value, keepToSave(keep, suggested));
      push({
        text: `${name} keeps ${value} ${kind.plural.toLowerCase()}: ${keepWords(keep).toLowerCase()}.`,
        subject: `keep:${source}:${kind.kind}:${value}`,
      });
    } catch (cause) {
      select.value = was;
      push({ text: `Could not save the keep time for ${name}: ${ipcErrorMessage(cause)}`, tone: "err" });
    } finally {
      saving = false;
    }
  }
</script>

{#if kinds.length > 0}
  <section class="tf-stg-sec">
    <h2>Keep finished items</h2>
    {#each kinds as kind (kind.kind)}
      {#each kind.states as state (state.value)}
        {@const label = `Keep ${state.value} ${kind.plural.toLowerCase()}`}
        {@const now = state.keep ?? state.suggested}
        <div class="tf-stg-row">
          <div class="tf-stg-l">
            {kind.plural}, {state.value}
            <small>How long a {state.value} one stays in the mirror</small>
          </div>
          <div class="tf-stg-c">
            <select
              class="tf-stg-in"
              aria-label={label}
              value={now}
              disabled={saving}
              onchange={(event) => void choose(event.currentTarget, kind, state.value, state.suggested, now)}
            >
              {#each KEEPS as keep (keep)}
                <option value={keep}>{keepChoice(keep, state.suggested)}</option>
              {/each}
            </select>
          </div>
        </div>
      {/each}
    {/each}
    <p class="tf-stg-note">{KEEP_NOTE}</p>
  </section>
{/if}
