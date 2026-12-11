<!--
  The *values by step* block (spec #2857, #2862; CONTEXT.md *values by step*): what an item held as it went, as the
  mockup's *Variables* tab draws it (`mockups/orchestra/`, its README's idea 5). The block carries writes and the columns
  they fall in; what it says of each name is derived here once (`values-by-step.ts`), and the grid draws it
  (`TfValuesGrid.svelte`). All of it is the block's own data, so nothing in it calls anybody.

  A block over part of a longer whole says which entries it covers.
-->
<script lang="ts">
  import type { PageLink, ViewWindow } from "../../ipc/entity";
  import TfValuesGrid from "./TfValuesGrid.svelte";
  import { focusColumn, valueRows, windowWords, type ValuesBlock } from "./values-by-step";

  let {
    block,
    hrefOf,
    hrefAt,
  }: {
    block: ValuesBlock;
    /** The address a held file's chip opens, as its link's `href`; `null` where the view stands on no page. */
    hrefOf: (opens: PageLink) => string | null;
    /** The address with a column's view state in place of its own; `null` on a detail, which has no view state. */
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  const rows = $derived(valueRows(block));
  const focus = $derived(focusColumn(block));
  const part = $derived<ViewWindow | undefined>(block.window);
</script>

<div class="tf-vbs">
  {#if block.columns.length === 0}
    <p class="tf-item-meta">Nothing is recorded yet.</p>
  {:else}
    <div class="tf-vbs-bar">
      <span>A value stands where a step set or changed it. The line after it means it still holds, and a bar at the line's end that it's gone.</span>
      {#if part !== undefined}<span class="tf-vbs-part">Showing {windowWords(part)}.</span>{/if}
    </div>
    <TfValuesGrid columns={block.columns} before={block.before?.label} {rows} {focus} {hrefOf} {hrefAt} />
  {/if}
</div>
