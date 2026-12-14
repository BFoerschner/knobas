<!--
  The *values by step* block (spec #2857, #2862, #2863; CONTEXT.md *values by step*): what an item held as it went, as the
  mockup's *Variables* tab draws it (`mockups/orchestra/`, its README's idea 5). The block carries writes and the columns
  they fall in; what it says of each name is derived here once (`values-by-step.ts`, `values-views.ts`), and three views
  draw it: the grid (`TfValuesGrid.svelte`), *At a step* (`TfValuesAtStep.svelte`) and *Changes*
  (`TfValuesChanges.svelte`). All of it is the block's own data, so nothing in it calls anybody.

  - **The view** is the one the reader picked on this page, whatever the item (`BlockHost.valuesView`); until they pick
    one, the grid where the block opened with few enough columns, else *At a step*. It's settled as the block first
    draws a name, so a read that brings a tenth column changes no view.
  - **The picked column** of *At a step* and the name filter of *Changes* are kept here, through a read and while
    another view stands, and with the open history for the address, so Back from a message finds them. Until the reader picks a column it's the one the block opens on, wherever a read moves that.
  - **A name's history** (#2864, `TfValueHistory.svelte`) opens beside the view, from a press on the name or a value of it
    in any of them, and stays through a read and a switch. `Esc`, its *Close*, a press on the name and one on the value it's marked at close it.

  A block over part of a longer whole says which entries it covers.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { PageLink } from "../../ipc/entity";
  import type { ValuesView } from "../../ipc/sources";
  import { counted, thousands } from "../counted";
  import { filterKeys } from "../filter-keys";
  import { pageVisible } from "../kept-pages.svelte";
  import { layers } from "../layers.svelte";
  import type { StepsHost, ValuesViewHost, ViewStateHost } from "./TfBlocks.svelte";
  import TfValuesAtStep from "./TfValuesAtStep.svelte";
  import TfValuesChanges from "./TfValuesChanges.svelte";
  import TfValuesGrid from "./TfValuesGrid.svelte";
  import TfValueHistory from "./TfValueHistory.svelte";
  import { CHANGES, STEP_BY_STEP } from "./step-by-step";
  import TfStepByStep from "./TfStepByStep.svelte";
  import { ownSwitches } from "../adapter-page/page-switches.svelte";
  import { flatBlock, focusColumn, lineOf, standsColumn, valueRows, windowWords, type ValuesBlock } from "./values-by-step";
  import { BEFORE, changesOf, firstView, narrowed, pickedColumn, VIEWS, type OpenedHistory, type OpenHistory } from "./values-views";

  let {
    block: nested,
    kept,
    place = null,
    keys = null,
    item = "item",
    hrefOf,
    hrefAt,
  }: {
    block: ValuesBlock;
    /** The address's view state, where the block's `pick` holds the open step (#2942); `null` on a detail, which has none. */
    place?: ViewStateHost | null;
    /** The page's keys, which *Step by step* takes `J`, `K`, `↑` and `↓` from (#2943); `null` where none reach it. */
    keys?: StepsHost | null;
    /** The word of the item's kind, which *Step by step* names it by: *Set in the transfer*. */
    item?: string;
    /** The view the reader picked on the page, and where they stood on this address; `null` on a detail, where both last as long as the block is drawn. */
    kept: ValuesViewHost | null;
    /** The address a held file's chip opens, as its link's `href`; `null` where the view stands on no page. */
    hrefOf: (opens: PageLink) => string | null;
    /** The address with a column's view state in place of its own; `null` on a detail, which has no view state. */
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  /** The switches of *Step by step*'s toolbar (#2944): the page's, or this block's own on a detail. */
  const switches = $derived(kept?.switches() ?? ownSwitches());
  /** The block with a loop's passes as columns of their own (#2946), as every view but *Step by step* draws it. */
  const block = $derived(flatBlock(nested));
  const rows = $derived(valueRows(block));
  const changes = $derived(changesOf(block));
  const focus = $derived(focusColumn(block));
  const stands = $derived(standsColumn(block));
  const before = $derived(block.before?.label);

  /** Settled with the first name drawn, and not reactive: a block that began empty has shown no view yet. */
  let settled: ValuesView | undefined;
  const opened = $derived(rows.length === 0 ? firstView(block) : (settled ??= firstView(block)));
  let own = $state<ValuesView | null>(null);
  /** The view the block fixes (#2942), which the reader can't switch; `null` where they pick among the three. */
  const fixed = $derived(block.view === STEP_BY_STEP || block.view === CHANGES ? block.view : null);
  /** `undefined` until the page's pick is read: drawn then, so no other view flashes before it. */
  const view = $derived.by(() => {
    if (fixed === CHANGES) return "changes";
    const picked = kept === null ? own : kept.picked();
    return picked === undefined ? undefined : (picked ?? opened);
  });
  /** The reader's pick, of the view already shown too: it's kept from then on, for the items it would not come first on. */
  function show(next: ValuesView) {
    if (kept === null) own = next;
    else if (next !== kept.picked()) kept.pick(next);
  }

  /** Where the reader left the block on this address before, such as for a message opened from it. */
  const left = untrack(() => kept?.place());
  /** The last entry of the column the reader picked, `-1` for the one before the first; `null` while they picked none. */
  let picked = $state<number | null>(left?.picked ?? null);
  const at = $derived(picked === null ? focus : pickedColumn(block, picked));

  let filter = $state(left?.filter ?? "");
  const narrow = $derived(narrowed(changes, filter));

  /**
   * The name whose history is open, and the key of the write it was opened at. The name and not its row: a window that
   * slides on may leave the block without it, and the panel stays and says so.
   */
  let history = $state.raw<OpenedHistory | null>(left?.history ?? null);
  $effect(() => {
    const place = { picked, filter, history };
    untrack(() => kept?.keep(place));
  });
  const historyOf: OpenHistory = ({ key, name, local, side }, write, on) => {
    const at = write === undefined ? null : write === BEFORE ? BEFORE : (changes.find((change) => change.write === write)?.key ?? null);
    history = history?.key === key && (on === "name" || at === null || history.at === at) ? null : { key, name, local: lineOf({ local, side }), at };
  };
  // By the key alone: a mark that moves is no change of the writes, whose place in view `TfValueHistory` keeps.
  const named = $derived(history?.key ?? null);
  const past = $derived(named === null ? [] : changes.filter((change) => change.row === named));
  /** What stood before the first column, but where a write of the block's before it says so itself. */
  const stood = $derived(named === null || (past[0]?.column ?? 0) < 0 ? undefined : rows.find((row) => row.key === named)?.start);
  const shown = pageVisible();
  const open = $derived(history !== null && view !== undefined && rows.length > 0);
  $effect(() => {
    if (!open || !shown()) return;
    return untrack(() => layers.add({ kind: "panel", close: closeHistory }));
  });
  let root = $state<HTMLElement>();
  /** Closes it; focus that stood in it goes back to the name in the view. */
  function closeHistory() {
    const inside = root?.querySelector(".tf-vbs-hist")?.contains(document.activeElement) === true;
    const name = root?.querySelector<HTMLElement>('.tf-vbs-name[aria-expanded="true"]');
    history = null;
    if (inside) name?.focus({ preventScroll: true });
  }

  const writes = (n: number) => counted(n, "write", "writes", thousands);
</script>

<div class="tf-vbs" bind:this={root}>
  {#if fixed === STEP_BY_STEP}
    <TfStepByStep block={nested} {place} {keys} {item} {hrefOf} {switches} />
  {:else if rows.length === 0}
    <p class="tf-item-meta">No values are recorded.{#if block.window !== undefined}{" "}Showing {windowWords(block.window)}.{/if}</p>
  {:else if view !== undefined}
    <div class="tf-vbs-bar">
      {#if fixed === null}
        <div class="tf-seg" role="group" aria-label="View">
          {#each VIEWS as [name, words] (name)}<button type="button" aria-pressed={view === name} onclick={() => show(name)}>{words}</button>{/each}
        </div>
      {/if}
      {#if view === "changes"}
        <!-- Its words are this block's own and narrow what is drawn alone, so a read lands under them (`data-own-words`). -->
        <label class="tf-fsearch"
          ><svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="7" cy="7" r="5" /><path d="M11 11l3.5 3.5" /></svg
          ><input bind:value={filter} placeholder="Filter by name" aria-label="Filter by name" autocomplete="off" spellcheck="false" data-own-words {@attach filterKeys()} /></label
        >
      {/if}
      <span class="tf-vbs-says">
        {#if view === "grid"}A value stands where a step set or changed it, with 2× where it did so twice. A line after it means it still holds, and a bar at its end means it's gone.
        {:else if view === "at_step"}Every name as one step left it, with what that step changed first.
        {:else}{filter.trim() === "" ? writes(changes.length) : `${thousands(narrow.length)} of ${writes(changes.length)}`}, in the order they happened.{/if}
      </span>
      {#if block.window !== undefined}<span class="tf-vbs-part">Showing {windowWords(block.window)}.</span>{/if}
    </div>
    <div class={["tf-vbs-body", { "tf-vbs-beside": history !== null }]}>
      <div class="tf-vbs-view">
        {#if view === "grid"}
          <TfValuesGrid columns={block.columns} {before} {rows} {focus} {stands} open={history?.key ?? null} onopen={historyOf} {hrefOf} {hrefAt} />
        {:else if view === "at_step"}
          <TfValuesAtStep columns={block.columns} {before} {rows} {changes} {at} {stands} onpick={(n) => (picked = block.columns[n]?.last ?? -1)} open={history?.key ?? null} onopen={historyOf} {hrefOf} {hrefAt} />
        {:else if narrow.length > 0}
          <TfValuesChanges columns={block.columns} {before} changes={narrow} open={history?.key ?? null} onopen={historyOf} {hrefOf} />
        {:else}
          <p class="tf-item-meta">{changes.length === 0 ? "Nothing was written yet." : `No write to a name with “${filter.trim()}” in it.`}</p>
        {/if}
      </div>
      {#if history !== null}
        <!-- Another name is another history: it opens at its own top, with nothing unfolded. -->
        {#key history.key}
          <TfValueHistory name={history.name} local={history.local} start={stood} writes={past} at={history.at} columns={block.columns} {before} {hrefOf} onclose={closeHistory} />
        {/key}
      {/if}
    </div>
  {/if}
</div>
