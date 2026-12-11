<!--
  *Changes* of a *values by step* block (spec #2857, #2863), as the mockup draws it: every write as a row, in the order it
  happened, with its time, its column, what the name held before and what it holds now. The name filter stands in the
  block's bar (`TfValuesByStep.svelte`), which hands the rows it keeps. Only the rows near the view are drawn: a trace of
  500 entries holds more than a thousand writes.
-->
<script lang="ts">
  import type { PageLink, ValueColumn } from "../../ipc/entity";
  import TfWindowedRows from "../TfWindowedRows.svelte";
  import { held, wasHeld } from "./TfHeldValue.svelte";
  import { entryClock } from "./timeline";
  import { columnWords, DRAWN } from "./values-by-step";
  import type { Change } from "./values-views";

  let {
    columns,
    before,
    changes,
    hrefOf,
  }: {
    columns: ValueColumn[];
    /** The label of what stood before the first column. */
    before: string | undefined;
    changes: readonly Change[];
    hrefOf: (opens: PageLink) => string | null;
  } = $props();

  /** A row of one line, in pixels. */
  const ROW = 34;
</script>

<table class="tf-tbl tf-vbs-tbl" aria-label="Changes">
  <colgroup><col class="tf-vbs-c-when" /><col class="tf-vbs-c-step" /><col class="tf-vbs-c-name" /><col /><col /></colgroup>
  <thead><tr><th scope="col">When</th><th scope="col">Step</th><th scope="col">Name</th><th scope="col">Was</th><th scope="col">Now</th></tr></thead>
  <TfWindowedRows rows={changes} key={(change) => change.key} estimate={ROW} colspan={5}>
    {#snippet row({ write, column }, attach)}
      {@const when = entryClock(write.at)}
      <tr class={{ "tf-vbs-local": write.local !== undefined }} {@attach attach}>
        <td class="tf-num"><time datetime={write.at}>{when.clock}<span class="tf-vbs-ms">{when.ms}</span></time></td>
        <td>{columnWords({ columns, before }, column)}</td>
        <td><b class="tf-mono">{write.name}</b>{#if write.local !== undefined}{" "}<span class="tf-dim">{write.local}</span>{/if}</td>
        <td class="tf-dim">{#if write.before !== undefined}{@render wasHeld(write.before, hrefOf, DRAWN)}{/if}</td>
        <td>{#if write.after !== undefined}{@render held(write.after, hrefOf, DRAWN)}{:else}<span class="tf-dim">gone</span>{/if}</td>
      </tr>
    {/snippet}
  </TfWindowedRows>
</table>
