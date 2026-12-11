<!--
  The grid of a *values by step* block (#2862): a row a name, a column a step or a pass, after the column of what stood
  before the first one. A cell holds a value where a write of its column set it; a line runs on while it holds, over as
  many columns as it does, and ends in a mark where the name is gone with its path. The item's own names stand first, then
  the local ones, dashed. The column the block opens on is drawn in its tone.

  - **The names stay** while the grid scrolls sideways, and each column's width follows from its label alone
    (`values-grid.ts`), so a column that joins under the watch takes empty room and moves none of those drawn.
  - **It opens with its focus in view**, set before the first frame paints. After that the scroll is the reader's: a read
    lands new columns and writes under it, and one whose window slid on leaves the columns in view where they are.
  - A value stands on one line, its first characters alone, whole on hover as far as a tip goes. A file is the chip that opens it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { HeldValue, PageLink, ValueColumn } from "../../ipc/entity";
  import { cellTip, columnEdges, columnWidth, gridCells, NAMES, scrolledOver, scrolledTo, type GridTracks } from "./values-grid";
  import { valueWords, type ValueRow } from "./values-by-step";

  let {
    columns,
    before,
    rows,
    focus,
    hrefOf,
    hrefAt,
  }: {
    columns: ValueColumn[];
    /** The label of the column before the first one; `undefined` draws none. */
    before: string | undefined;
    rows: ValueRow[];
    /** The place of the column the block opens on. */
    focus: number;
    hrefOf: (opens: PageLink) => string | null;
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  const groups = $derived([
    { id: "own", title: "Its own", says: "every step sees them", rows: rows.filter((row) => row.local === undefined) },
    { id: "local", title: "Local", says: "only one path sees them", rows: rows.filter((row) => row.local !== undefined) },
  ]);
  /** The columns across the grid: the names', the one before the first, each of the block's, and the room left over. */
  const across = $derived(columns.length + (before === undefined ? 2 : 3));

  const tracks = $derived<GridTracks>({ before, columns });
  let scroller = $state<HTMLElement>();
  /** The columns last drawn, which the scroll stands over, and where it stood over them. Not reactive. */
  let drawn: GridTracks | undefined;
  let stood = 0;
  /** Whether what stands at the start of `was` is another column in `now`: only then is the scroll read or set. */
  const slid = (was: GridTracks, now: GridTracks) => (was.before === undefined) !== (now.before === undefined) || was.columns[0]?.first !== now.columns[0]?.first;
  // Read before the columns change: a grid that got narrower has its scroll cut to its new end by the browser.
  $effect.pre(() => {
    const now = tracks;
    const box = untrack(() => scroller);
    if (drawn !== undefined && box !== undefined && slid(drawn, now)) stood = box.scrollLeft;
  });
  $effect(() => {
    const now = tracks;
    const was = drawn;
    drawn = now;
    const box = scroller;
    if (box === undefined) return;
    if (was === undefined) {
      const left = untrack(() => scrolledTo(now, focus, box.clientWidth));
      // No width: the page is not laid out, so nothing is out of view.
      if (left > 0 && box.clientWidth > 0) box.scrollLeft = left;
    } else if (slid(was, now)) {
      box.scrollLeft = scrolledOver(stood, was, now);
    }
  });

  /** The focus' column from the header down, behind the cells: one that spans several columns has no background in each. */
  const band = $derived.by(() => {
    const edges = columnEdges(tracks)[focus];
    if (edges === undefined) return undefined;
    const { left, width } = edges;
    return (node: HTMLElement) => {
      node.style.left = `${NAMES + left}px`;
      node.style.width = `${width}px`;
    };
  });

  /** The most characters of a value a cell draws: more than its column shows. */
  const DRAWN = 60;
</script>

{#snippet held(value: HeldValue)}
  {#if value.type === "file"}
    {@const href = hrefOf(value.opens)}
    {#if href !== null}<a class="tf-chip tf-info tf-vbs-v" {href}>{value.opens.label}</a>{:else}<span class="tf-chip tf-info tf-vbs-v">{value.opens.label}</span>{/if}
  {:else}
    <span class={["tf-vbs-v", value.text === "" ? "tf-dim" : "tf-mono"]}>{valueWords(value, DRAWN)}</span>{#if value.cut === true}{" "}<span class="tf-vbs-x">cut</span>{/if}
  {/if}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroller takes focus so the arrows scroll it (arrival focus, design system Dialogs) -->
<div class="tf-vbs-wrap" tabindex="0" role="region" aria-label="Values by step" bind:this={scroller}>
  {#if band !== undefined}<div class={["tf-vbs-band", `tf-vbs-${columns[focus]!.tone}`]} {@attach band}></div>{/if}
  <table class="tf-vbs-grid">
    <colgroup>
      <col width={NAMES} />
      {#if before !== undefined}<col width={columnWidth(before)} />{/if}
      {#each columns as column, at (at)}<col width={columnWidth(column.label)} />{/each}
      <col />
    </colgroup>
    <thead>
      <tr>
        <th scope="col" class="tf-vbs-n">Name</th>
        {#if before !== undefined}<th scope="col" class="tf-vbs-h tf-vbs-muted" title={before}>{before}</th>{/if}
        {#each columns as column, at (at)}
          <th scope="col" class={["tf-vbs-h", `tf-vbs-${column.tone}`, { "tf-vbs-on": at === focus }]} title={column.label} aria-current={at === focus ? "step" : undefined}
            >{#if column.state !== undefined && hrefAt !== null}<a href={hrefAt(column.state)}>{column.label}</a>{:else}{column.label}{/if}</th
          >
        {/each}
        <td aria-hidden="true"></td>
      </tr>
    </thead>
    {#each groups as group (group.id)}
      {#if group.rows.length > 0}
        <tbody class={`tf-vbs-${group.id}`}>
          <tr class="tf-vbs-g"><th colspan={across} scope="rowgroup"><span>{group.title} <span class="tf-dim">{group.says}</span></span></th></tr>
          {#each group.rows as row (row.key)}
            <tr>
              <th scope="row" class="tf-vbs-n" title={row.local === undefined ? row.name : `${row.name}, ${row.local}`}
                ><b class="tf-mono">{row.name}</b>{#if row.local !== undefined}{" "}<span class="tf-dim">{row.local}</span>{/if}</th
              >
              {#if before !== undefined}<td class="tf-vbs-c" title={row.start === undefined ? undefined : valueWords(row.start)}>{#if row.start !== undefined}<div>{@render held(row.start)}</div>{/if}</td>{/if}
              {#each gridCells(row, columns.length) as cell (cell.at)}
                {#if cell.kind === "set"}
                  <td class={["tf-vbs-c", { "tf-vbs-chg": cell.was !== undefined && !cell.ended }]} title={cellTip(cell)}
                    ><div>{#if cell.ended}{@render gone(true)}{" "}{/if}{@render held(cell.value)}{#if cell.sets > 1}{" "}<span class="tf-vbs-x">{cell.sets}×</span>{/if}{#if cell.gone}{" "}{@render gone(false)}{/if}</div></td
                  >
                {:else if cell.kind === "holds"}
                  <td class={["tf-vbs-line", { "tf-vbs-ends": cell.ends }]} colspan={cell.span} title={cellTip(cell)}><i></i><span class="tf-sr">holds</span></td>
                {:else if cell.kind === "gone"}
                  <td class="tf-vbs-c" title={cellTip(cell)}>{@render gone(false)}</td>
                {:else}
                  <td colspan={cell.span}></td>
                {/if}
              {/each}
              <td aria-hidden="true"></td>
            </tr>
          {/each}
        </tbody>
      {/if}
    {/each}
  </table>
</div>

<!-- The mark of a name gone, `first` where a new value stands after it in the same cell. -->
{#snippet gone(first: boolean)}<i class={["tf-vbs-gone", { "tf-vbs-first": first }]}><span class="tf-sr">gone</span></i>{/snippet}
