<!--
  A loop's own box in *Step by step* (spec #2939, #2947; CONTEXT.md *Step by step*): *The loop's own, set by the engine*,
  muted, with its count: its writes of the names it keeps, on the loop's row those before its passes and after them, on
  a pass its own. Each name says what it was left holding and what it was where
  it held something before; a list is one row with its count of entries, each at its place. What it lists is
  `loop-own.ts`'s.
-->
<script lang="ts">
  import type { PageLink } from "../../ipc/entity";
  import { thousands } from "../counted";
  import { held } from "./TfHeldValue.svelte";
  import type { KeptRow } from "./loop-own";
  import { tipWords, valueWords } from "./values-by-step";
  import { DRAWN } from "./values-views";

  let {
    rows,
    hrefOf,
  }: {
    rows: readonly KeptRow[];
    hrefOf: (opens: PageLink) => string | null;
  } = $props();
</script>

<section class="tf-sbs-kept">
  <h4>The loop's own, set by the engine <span class="tf-sbs-count">{thousands(rows.length)}</span></h4>
  <dl class="tf-sbs-values">
    {#each rows as row (row.name)}
      <div class="tf-sbs-w">
        <dt class="tf-mono">{row.name}</dt>
        {#if row.list !== null}
          <dd class="tf-sbs-list">
            <span class="tf-sbs-entries tf-dim">{row.list.length === 1 ? "1 entry" : `${thousands(row.list.length)} entries`}</span>
            {#each row.list as entry (entry.at)}{" "}<span class="tf-sbs-entry" title={tipWords(entry.value)}><span class="tf-mono tf-dim">[{entry.at}]</span>{" "}{@render held(entry.value, hrefOf, DRAWN)}</span>{/each}
          </dd>
        {:else}
          <dd title={tipWords(row.value)}>{@render held(row.value, hrefOf, DRAWN)}</dd>
          {#if row.was !== undefined}<dd class="tf-sbs-before tf-dim">was {valueWords(row.was)}</dd>{/if}
        {/if}
      </div>
    {/each}
  </dl>
</section>
