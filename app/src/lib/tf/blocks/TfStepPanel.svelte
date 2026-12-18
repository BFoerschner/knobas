<!--
  *Step by step*'s panel (spec #2939, #2944; CONTEXT.md *Step by step*): the item's own values as the open step or pass
  left them, *at the end* with none open, beside the table, and stacked under it in a block under 910 px wide (#3091).
  What it lists is `step-panel.ts`'s. Each value says since which step it holds so, or *set here* with what it was; a
  name of the item's keys carries a *key* tag, one not set yet says so. A message in a value is the chip that opens it,
  as the block's other views draw one.

  With a loop or one of its passes open, the names it keeps follow in a section of their own, *The loop's own, kept by
  the engine* (#2947). A list is one row with its count of entries, each at its place, the entries wrapped in rows, in either.
  An entry that holds a file says its index and the file's tag, `[0000] 418` (#2973).

  A press on a name, a value or a list's entry opens it in the value dialog (#2973), at the write that left it as the
  panel says it (`until`); one on a file's chip the dialog on the file.
-->
<script lang="ts">
  import type { HeldValue, PageLink } from "../../ipc/entity";
  import { entry as listed, held } from "./TfHeldValue.svelte";
  import type { DialogAsk } from "./value-dialog";
  import { counted, thousands } from "../counted";
  import type { Panel, PanelValue } from "./step-panel";
  import { tipWords, valueWords } from "./values-by-step";
  import { DRAWN, rowPressed, type OpenValue } from "./values-views";

  let {
    panel,
    heading,
    until,
    hrefOf,
    onvalue = null,
  }: {
    panel: Panel;
    /** What the item's own values are called (`ownWords`, #2976): *Values of the transfer*, or the source's *Process variables*. */
    heading: string;
    /** The last entry of the step or pass open, `undefined` with none open: the panel stands there. */
    until: number | undefined;
    hrefOf: (opens: PageLink) => string | null;
    /** Opens the value dialog (#2973); `null` where none is drawn. */
    onvalue?: OpenValue | null;
  } = $props();

  /** Opens `ask` on a press that marked nothing. */
  function pressed(event: MouseEvent, ask: DialogAsk) {
    if (onvalue === null || rowPressed(event) === null) return;
    event.stopPropagation();
    onvalue(ask);
  }
  const chip = (file: Extract<HeldValue, { type: "file" }>) => onvalue?.({ kind: "file", file, until });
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
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions: the name in it is a button, which the keys press -->
      <li class={{ "tf-sbs-here": one.here }} onclick={(event) => pressed(event, { kind: "name", name: one.name, list: one.list !== null, until })}>
        <span class="tf-sbs-pname tf-mono">{#if onvalue !== null}<button type="button" class="tf-vbs-name tf-vbs-said" aria-haspopup="dialog">{one.name}</button>{:else}{one.name}{/if}{#if one.key}{" "}<span class="tf-sbs-key">key</span>{/if}</span>
        <!-- Where it is cut, its title says it whole. -->
        <span class="tf-sbs-since" title={said}>{said}</span>
        {#if one.list !== null}
          <div class="tf-sbs-plist">
            {#each one.list as entry, n (entry.at)}{#if n > 0}{" "}{/if}<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions: the row's name is the button --><span class="tf-sbs-entry" title={tipWords(entry.value)} onclick={(event) => pressed(event, { kind: "name", name: `${one.name}[${entry.at}]`, until })}>{@render listed(entry.at, entry.value, hrefOf, DRAWN, onvalue === null ? null : chip)}</span>{/each}
          </div>
        {:else if one.value !== undefined}
          <div class="tf-sbs-pv" title={tipWords(one.value)}>{@render held(one.value, hrefOf, DRAWN, onvalue === null ? null : chip)}</div>
        {/if}
        {#if one.here && one.list === null}
          <div class="tf-sbs-was tf-dim">{one.was === undefined ? "not set before" : `was ${valueWords(one.was)}`}</div>
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}
