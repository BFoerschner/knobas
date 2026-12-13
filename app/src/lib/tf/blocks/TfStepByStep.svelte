<!--
  **Step by step** (spec #2939, #2942; CONTEXT.md *Step by step*): a *values by step* block whose `view` fixes it, drawn
  as the run's table with a row for each step, every row folded, one open at a time. What the table says is derived in
  `step-by-step.ts`; the open step's groups are `TfStepGroups.svelte`.

  - **Columns**: the step's number as the adapter hands it, its name with its kind, *Began* (time since the run began),
    *Took* (counting on while it runs) and *Of the run*, a bar of its span on the run's length. Every bar is drawn on that
    one length, so a step that runs moves its own bar and the run's end with it.
  - **A press anywhere on a row** opens it and closes the one that was open; a press on the open one closes it. Its name
    is the button the keys reach. The open step is in the address, under the key the block names (`pick`): knobas writes
    it and asks the source nothing (`onlyPicked`), so Back, a reload and a copied address bring it back. A detail, which
    has no view state, keeps it here.
  - **The page's keys** (#2943, Björn's ruling of 2026-12-13): `J` and `↓` open the next step, `K` and `↑` the one
    before, closing the open one as a press does, and stop at the first and the last; with none open, `J` opens the first
    and `K` the last. Each writes the address as a press does. `⇧J` and `⇧K` walk the items of the list the page was
    opened from (`TfAdapterPage.svelte`). The keys strip above the table says both.
  - **The window** of a long record is said above the table, as the block says it in its other views.

  Where later parts go (#2944 to #2946): the toolbar line (`.tf-sbs-bar`) takes the switches, the body (`.tf-sbs-body`)
  the panel beside the table, a column after *Of the run* what a step called, and a loop's passes nest as rows of
  their own after their step's row, opening into the same `TfStepGroups`.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { PageLink } from "../../ipc/entity";
  import { keyHint } from "../../shell/platform";
  import { runClock } from "../builds/run-clock.svelte";
  import type { StepsHost, ViewStateHost } from "./TfBlocks.svelte";
  import TfStepGroups from "./TfStepGroups.svelte";
  import { barOf, lengthWords, openRow, running, runLength, sinceWords, stepGroups, stepRows, stepTimes, type StepRow } from "./step-by-step";
  import { windowWords, type ValuesBlock } from "./values-by-step";
  import { rowPressed } from "./values-views";

  let {
    block,
    place,
    keys,
    item,
    hrefOf,
  }: {
    block: ValuesBlock;
    /** The address's view state, which the block's `pick` names the open step in; `null` on a detail. */
    place: ViewStateHost | null;
    /** The page's keys (#2943); `null` where none reach it, as on a detail. */
    keys: StepsHost | null;
    item: string;
    hrefOf: (opens: PageLink) => string | null;
  } = $props();

  const rows = $derived(stepRows(block));
  /** The open step where the block's pick can't be written to an address: a detail, or a block that names no key. */
  let own = $state<string | null>(null);
  const writes = $derived(place !== null && block.pick !== undefined);
  const picked = $derived(writes ? (place!.values(block.pick!)[0] ?? null) : own);
  const open = $derived(openRow(rows, picked));
  const groups = $derived(open === null ? null : stepGroups(block, open.at));

  /** Whether a step still runs: then the clock moves *Took* and the run's end on, each second. */
  const live = $derived(block.columns.some(running));
  const now = $derived(live ? runClock.now : Date.now());
  const run = $derived(runLength(block.columns, now));

  /** Opens the step keyed `key`, closing the open one; `null` closes every one. */
  function write(key: string | null) {
    if (writes) place!.go(block.pick!, key === null ? [] : [key]);
    else own = key;
  }
  /** Opens `row`, closing the open one, or closes it where it is the open one. */
  function toggle(row: StepRow) {
    write(open?.key === row.key ? null : row.key);
  }
  /**
   * The steps the keys opened that the address does not name yet, oldest first (#2943): a press moves on from the last
   * of them, so presses faster than the address lands each move one step.
   */
  let going: string[] = [];
  // The address landed: the keys up to the one it names are done, and one it names that no key wrote ends them all.
  $effect(() => {
    const landed = open?.key ?? null;
    untrack(() => {
      const at = landed === null ? -1 : going.indexOf(landed);
      going = at < 0 ? [] : going.slice(at + 1);
    });
  });
  // `J`, `K`, `↑` and `↓` reach the steps while they are drawn (#2943): the page's keys, never the adapter's.
  $effect(() => {
    if (keys === null) return;
    const host = keys;
    return untrack(() =>
      host.join({
        step: (by) => {
          const from = going.at(-1) ?? open?.key ?? null;
          const at = from === null ? (by === 1 ? -1 : rows.length) : rows.findIndex((row) => row.key === from);
          const next = at < 0 && from !== null ? undefined : rows[at + by];
          if (next === undefined) return false;
          going.push(next.key);
          write(next.key);
          return true;
        },
      }),
    );
  });
  /** Puts a step's bar at its place on the run's length, through the CSSOM: the CSP refuses an inline `style`. */
  const spanAt =
    ({ left, width }: { left: number; width: number }) =>
    (node: HTMLElement) => {
      node.style.left = `${left * 100}%`;
      node.style.width = `max(3px, ${width * 100}%)`;
    };
  function pressed(event: MouseEvent, row: StepRow) {
    if (rowPressed(event) !== null) toggle(row);
  }

  // The open step is brought into view: the one the address names as the table first draws, and each a key opens.
  let table = $state<HTMLElement>();
  $effect(() => {
    if (open === null || table === undefined) return;
    untrack(() => table?.querySelector(".tf-sbs-on")?.scrollIntoView?.({ block: "nearest" }));
  });
</script>

<div class="tf-sbs">
  {#if block.window !== undefined || (keys !== null && rows.length > 0)}
    <div class="tf-sbs-bar">
      {#if keys !== null && rows.length > 0}
        <p class="tf-sbs-keys">
          <span title="Open the next and the previous step"><kbd>J</kbd> <kbd>K</kbd> step</span>
          {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>{keyHint("⇧J")}</kbd> <kbd>{keyHint("⇧K")}</kbd> row</span>{/if}
        </p>
      {/if}
      {#if block.window !== undefined}<span class="tf-vbs-part">Showing {windowWords(block.window)}.</span>{/if}
    </div>
  {/if}
  <div class="tf-sbs-body">
    <table class="tf-sbs-table" bind:this={table}>
      <thead>
        <tr>
          <th class="tf-sbs-fold" aria-hidden="true"></th>
          <th class="tf-sbs-num" scope="col"><span class="tf-sr">Number</span></th>
          <th scope="col">Step</th>
          <th class="tf-sbs-t" scope="col">Began</th>
          <th class="tf-sbs-t" scope="col">Took</th>
          <th class="tf-sbs-run" scope="col">Of the run</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.key)}
          {@const on = open?.key === row.key}
          {@const times = stepTimes(row.column)}
          {@const bar = run === null ? null : barOf(times, run, now)}
          <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
          <tr class={["tf-sbs-row", `tf-sbs-${row.column.tone}`, { "tf-sbs-on": on }]} onclick={(event) => pressed(event, row)}>
            <td class="tf-sbs-fold" aria-hidden="true"><svg width="10" height="10" viewBox="0 0 10 10"><path d={on ? "M2 3.5 5 6.5 8 3.5" : "M3.5 2 6.5 5 3.5 8"} fill="none" stroke="currentColor" stroke-width="1.5" /></svg></td>
            <td class="tf-sbs-num tf-mono">{row.column.number ?? ""}</td>
            <th class="tf-sbs-step" scope="row"
              ><button type="button" class="tf-sbs-name" aria-expanded={on}>{row.column.label}</button>{#if row.column.kind !== undefined}{" "}<span class="tf-sbs-kind tf-dim">{row.column.kind}</span>{/if}</th
            >
            <td class="tf-sbs-t tf-mono">{#if times.began !== null && run !== null}<time datetime={row.column.began}>{sinceWords(times.began, run)}</time>{/if}</td>
            <td class="tf-sbs-t tf-mono">{#if times.began !== null}{lengthWords((times.ended ?? now) - times.began)}{/if}</td>
            <td class="tf-sbs-run">
              {#if bar !== null}<span class="tf-sbs-span"><i {@attach spanAt(bar)}></i></span>{/if}
            </td>
          </tr>
          {#if on && groups !== null}
            <tr class="tf-sbs-open">
              <td colspan="6"><TfStepGroups {groups} {item} {hrefOf} /></td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  </div>
</div>
