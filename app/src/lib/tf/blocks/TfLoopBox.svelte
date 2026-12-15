<!--
  A loop's own box in *Step by step* (spec #2939, #2947; CONTEXT.md *Step by step*): *The loop's own, set by the engine*,
  muted, with its count: its writes of the names it keeps, on the loop's row those before its passes and after them, on
  a pass its own. Each name says what it was left holding and what it was where
  it held something before; a list is one row with its count of entries, each at its place. What it lists is
  `loop-own.ts`'s.

  A press on a name, a value or a list's entry opens it in the value dialog (#2973), at its write in the box (`until`).
-->
<script lang="ts">
  import type { HeldValue, PageLink } from "../../ipc/entity";
  import { counted, thousands } from "../counted";
  import { entry as listed, held } from "./TfHeldValue.svelte";
  import type { KeptRow } from "./loop-own";
  import { tipWords, valueWords } from "./values-by-step";
  import { DRAWN, rowPressed, type OpenValue } from "./values-views";
  import type { DialogAsk } from "./value-dialog";

  let {
    rows,
    until,
    hrefOf,
    onvalue = null,
  }: {
    rows: readonly KeptRow[];
    /** The last entry the box covers: a press opens the write that left the value drawn. */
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

<section class="tf-sbs-kept">
  <h4>The loop's own, set by the engine <span class="tf-sbs-count">{thousands(rows.length)}</span></h4>
  <dl class="tf-sbs-values">
    {#each rows as row (row.name)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions: the name in it is a button, which the keys press -->
      <div class="tf-sbs-w" onclick={(event) => pressed(event, { kind: "name", name: row.name, list: row.list !== null, until })}>
        <dt class="tf-mono">{#if onvalue !== null}<button type="button" class="tf-vbs-name tf-vbs-said" aria-haspopup="dialog">{row.name}</button>{:else}{row.name}{/if}</dt>
        {#if row.list !== null}
          <dd class="tf-sbs-list">
            <span class="tf-sbs-entries tf-dim">{counted(row.list.length, "entry", "entries", thousands)}</span>
            {#each row.list as entry (entry.at)}{" "}<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions: the row's name is the button --><span class="tf-sbs-entry" title={tipWords(entry.value)} onclick={(event) => pressed(event, { kind: "name", name: `${row.name}[${entry.at}]`, until })}>{@render listed(entry.at, entry.value, hrefOf, DRAWN, onvalue === null ? null : chip)}</span>{/each}
          </dd>
        {:else}
          <dd title={tipWords(row.value)}>{@render held(row.value, hrefOf, DRAWN, onvalue === null ? null : chip)}</dd>
          {#if row.was !== undefined}<dd class="tf-sbs-before tf-dim">was {valueWords(row.was)}</dd>{/if}
        {/if}
      </div>
    {/each}
  </dl>
</section>
