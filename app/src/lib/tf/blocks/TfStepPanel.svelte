<!--
  *Step by step*'s panel (spec #2939, #2944; CONTEXT.md *Step by step*): the item's own values as the open step or pass
  left them, *at the end* with none open, beside the table and stacked under it below 900 px as every side panel is.
  What it lists is `step-panel.ts`'s. Each value says since which step it holds so, or *set here* with what it was; a
  name of the item's keys carries a *key* tag, one not set yet says so. A message in a value is the chip that opens it,
  as the block's other views draw one.

  #2947 adds the loop's own names, kept by the engine, as a section under these.
-->
<script lang="ts">
  import type { PageLink } from "../../ipc/entity";
  import { held } from "./TfHeldValue.svelte";
  import type { Panel } from "./step-panel";
  import { tipWords, valueWords } from "./values-by-step";
  import { DRAWN } from "./values-views";

  let {
    panel,
    item,
    hrefOf,
  }: {
    panel: Panel;
    /** The word of the item's kind, which the heading names it by: *Values of the transfer*. */
    item: string;
    hrefOf: (opens: PageLink) => string | null;
  } = $props();
</script>

<aside class="tf-sbs-panel" aria-label="Values of the {item}">
  <header>
    <h3>Values of the {item}</h3>
    <span class="tf-sbs-as">{panel.heading}</span>
  </header>
  {#if panel.values.length === 0}
    <p class="tf-dim tf-sbs-none">Nothing.</p>
  {:else}
    <ul class="tf-sbs-pvalues">
      {#each panel.values as one (one.name)}
        <li class={{ "tf-sbs-here": one.here }}>
          <span class="tf-sbs-pname tf-mono">{one.name}{#if one.key}{" "}<span class="tf-sbs-key">key</span>{/if}</span>
          <span class="tf-sbs-since">{one.here ? "set here" : one.unset ? "not set yet" : one.since}</span>
          {#if one.value !== undefined}
            <div class="tf-sbs-pv" title={tipWords(one.value)}>{@render held(one.value, hrefOf, DRAWN)}</div>
          {/if}
          {#if one.here}
            <div class="tf-sbs-was tf-dim">{one.was === undefined ? "not set before" : `was ${valueWords(one.was)}`}</div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</aside>
