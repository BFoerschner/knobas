<!--
  *Step by step*'s panel (spec #2939, #2944; CONTEXT.md *Step by step*): the item's own values as the open step or pass
  left them, *at the end* with none open, beside the table and stacked under it below 900 px as every side panel is.
  What it lists is `step-panel.ts`'s. Each value says since which step it holds so, or *set here* with what it was; a
  name of the item's keys carries a *key* tag, one not set yet says so. A message in a value is the chip that opens it,
  as the block's other views draw one.

  With a loop or one of its passes open, the names it keeps follow in a section of their own, *The loop's own, kept by
  the engine* (#2947). A list is one row with its count of entries, each at its place, the entries wrapped in rows, in either.
-->
<script lang="ts">
  import type { PageLink } from "../../ipc/entity";
  import { held } from "./TfHeldValue.svelte";
  import { counted, thousands } from "../counted";
  import type { Panel, PanelValue } from "./step-panel";
  import { tipWords, valueWords } from "./values-by-step";
  import { DRAWN } from "./values-views";

  let {
    panel,
    heading,
    hrefOf,
  }: {
    panel: Panel;
    /** What the item's own values are called (`ownWords`, #2976): *Values of the transfer*, or the source's *Process variables*. */
    heading: string;
    hrefOf: (opens: PageLink) => string | null;
  } = $props();
</script>

<aside class="tf-sbs-panel" aria-label={heading}>
  <header>
    <h3>{heading}</h3>
    <span class="tf-sbs-as">{panel.heading}</span>
  </header>
  {#if panel.values.length === 0}
    <p class="tf-dim tf-sbs-none">Nothing.</p>
  {:else}
    {@render values(panel.values)}
  {/if}
  {#if panel.loop !== null}
    <section class="tf-sbs-pkept">
      <h4 class="tf-sbs-ploop">The loop's own, kept by the engine</h4>
      {#if panel.loop.length === 0}
        <p class="tf-dim tf-sbs-none">Nothing.</p>
      {:else}
        {@render values(panel.loop)}
      {/if}
    </section>
  {/if}
</aside>

{#snippet values(list: readonly PanelValue[])}
  <ul class="tf-sbs-pvalues">
    {#each list as one (one.name)}
      {@const since = one.here ? "set here" : one.unset ? "not set yet" : one.since}
      {@const said = one.list === null ? since : `${counted(one.list.length, "entry", "entries", thousands)}, ${since}`}
      <li class={{ "tf-sbs-here": one.here }}>
        <span class="tf-sbs-pname tf-mono">{one.name}{#if one.key}{" "}<span class="tf-sbs-key">key</span>{/if}</span>
        <!-- Where it is cut, its title says it whole. -->
        <span class="tf-sbs-since" title={said}>{said}</span>
        {#if one.list !== null}
          <div class="tf-sbs-plist">
            {#each one.list as entry, n (entry.at)}{#if n > 0}{" "}{/if}<span class="tf-sbs-entry" title={tipWords(entry.value)}><span class="tf-mono tf-dim">[{entry.at}]</span>{" "}{@render held(entry.value, hrefOf, DRAWN)}</span>{/each}
          </div>
        {:else if one.value !== undefined}
          <div class="tf-sbs-pv" title={tipWords(one.value)}>{@render held(one.value, hrefOf, DRAWN)}</div>
        {/if}
        {#if one.here && one.list === null}
          <div class="tf-sbs-was tf-dim">{one.was === undefined ? "not set before" : `was ${valueWords(one.was)}`}</div>
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}
