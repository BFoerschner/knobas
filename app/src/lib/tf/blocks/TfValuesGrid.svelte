<!--
  The grid of a *values by step* block (#2862): a row a name, a column a step or a pass, after the column of what stood
  before the first one. A cell holds a value where a write of its column set it; a line runs on while it holds, over as
  many columns as it does, and ends in a mark where the name is gone with its path. The item's own names stand first, then
  the local ones, dashed. The column the item stands or stopped in is drawn in its tone.

  - **The names stay** while the grid scrolls sideways, and each column's width follows from its label
    (`values-grid.ts`), so a column that joins under the watch takes empty room and moves none of those drawn. Where the
    grid has room left, a column is as much wider as its chip takes to say all its words. That's settled while the column
    is the newest drawn, so it moves none either. A grid a few pixels too wide gets them from its last column.
  - **It opens with its focus in view**, the column the address names or else the one the item stands in, set before the first frame paints. After that the scroll is the reader's: a read
    lands new columns and writes under it, and one whose window slid on leaves the columns in view where they are.
  - A value stands on one line, its first characters alone, whole on hover as far as a tip goes. A file is the chip that opens it.
  - **A press on a cell or a name** opens the name's history beside the grid (#2864), at the write whose value stands in
    the cell. The scroll stays, but where the room the history takes would hide the pressed column or the one the item stands in.
-->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { PageLink, ValueColumn } from "../../ipc/entity";
  import { thousands } from "../counted";
  import { held, nameButton } from "./TfHeldValue.svelte";
  import { cellTip, columnEdges, columnWidth, drawnWidth, gridCells, gridWidth, NAMES, scrolledOver, scrolledTo, trackWidth, widened, type GridTracks } from "./values-grid";
  import { labelOrPass } from "../pass-name";
  import { lineOf, tipWords, type ValueRow } from "./values-by-step";
  import { rowPressed, writeAt, type OpenHistory } from "./values-views";

  let {
    columns,
    before,
    rows,
    focus,
    stands,
    open,
    onopen,
    hrefOf,
    hrefAt,
  }: {
    columns: ValueColumn[];
    /** The label of the column before the first one; `undefined` draws none. */
    before: string | undefined;
    rows: ValueRow[];
    /** The place of the column the block opens on. */
    focus: number;
    /** The place of the column the item stands in, `-1` where none is drawn. */
    stands: number;
    /** The key of the name whose history stands beside the view. */
    open: string | null;
    onopen: OpenHistory;
    hrefOf: (opens: PageLink) => string | null;
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  const groups = $derived([
    { id: "own", title: "Its own", says: "every step sees them", rows: rows.filter((row) => row.local === undefined && row.side === undefined) },
    { id: "local", title: "Local", says: "only one path sees them", rows: rows.filter((row) => row.local !== undefined && row.side === undefined) },
    // A step's parameters (#2942): each holds in its own column alone.
    { id: "params", title: "Parameters", says: "each step's own, passed in or handed back", rows: rows.filter((row) => row.side !== undefined) },
  ]);
  /** The columns across the grid: the names', the one before the first, each of the block's, and the room left over. */
  const across = $derived(columns.length + (before === undefined ? 2 : 3));

  let wider = $state.raw<ReadonlyMap<number, number>>(new Map());
  const tracks = $derived<GridTracks>({ before, columns, wider });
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

  /** The first entry of the newest column whose chips were last looked at: those before it keep their width. Not reactive. */
  let settled = -1;
  // Before the first frame paints, and as a read brings columns. No width: the page is not laid out.
  $effect(() => {
    void rows;
    const now = columns;
    untrack(() => {
      const box = scroller;
      const from = settled;
      settled = now.at(-1)?.first ?? settled;
      if (box === undefined || box.clientWidth <= gridWidth(tracks)) return;
      const lacks = new Map<number, number>();
      for (const chip of box.querySelectorAll<HTMLElement>(".tf-vbs-c .tf-chip")) {
        const at = columnOf(chip.closest("td")!);
        if (at < 0 || now[at]!.first < from) continue;
        // Both are whole pixels: a chip short of a part of one is cut too, so it gets one more.
        const lack = chip.scrollWidth - chip.clientWidth;
        if (lack > 0) lacks.set(at, Math.max(lacks.get(at) ?? 0, lack + 1));
      }
      if (lacks.size > 0) wider = widened(tracks, lacks, box.clientWidth);
    });
  });

  /** The last column's width, and the band's over it: CSS of the scrolled box's own width, which an attribute can't say. */
  const lastWidth = $derived.by(() => {
    const width = columns.length === 0 ? "" : drawnWidth(tracks, columns.length - 1);
    return (node: HTMLElement) => {
      node.style.width = width;
    };
  });

  /** The column the item stands in, from the header down, behind the cells: one that spans several columns has no background in each. */
  const band = $derived.by(() => {
    const edges = columnEdges(tracks)[stands];
    if (edges === undefined) return undefined;
    const [left, width] = [edges.left, drawnWidth(tracks, stands)];
    return (node: HTMLElement) => {
      node.style.left = `${NAMES + left}px`;
      node.style.width = width;
    };
  });

  /** The column a cell begins at, `-1` for the one before the first. */
  function columnOf(cell: HTMLTableCellElement): number {
    let at = before === undefined ? 0 : -1;
    for (let left = cell.previousElementSibling; left instanceof HTMLTableCellElement && left.tagName === "TD"; left = left.previousElementSibling) at += left.colSpan;
    return at;
  }

  /** A press in `row`: on its name, or on the cell of a column. */
  function pressed(event: MouseEvent, row: ValueRow) {
    const on = rowPressed(event);
    if (on === null) return;
    const cell = (event.target as Element).closest<HTMLTableCellElement>("td");
    if (cell === null) {
      void keepInView(null);
      return onopen(row, undefined, "name");
    }
    const at = columnOf(cell);
    if (at >= columns.length) return;
    void keepInView(event.clientX);
    onopen(row, writeAt(row, at, columns), on);
  }

  /**
   * The column the item stands in, where it was in view, and the one pressed at `x`, which a stretch over several columns
   * doesn't say, kept in view once the history has its room. The pressed one comes first where there's no room for both.
   */
  async function keepInView(x: number | null) {
    const box = scroller;
    if (box === undefined || box.clientWidth === 0) return;
    const edges = columnEdges(tracks);
    const over = x === null ? null : x - box.getBoundingClientRect().left + box.scrollLeft - NAMES;
    const column = over === null ? undefined : edges.find(({ left, width }) => over >= left && over < left + width);
    const on = edges[stands];
    const seen = on !== undefined && on.left >= box.scrollLeft && NAMES + on.left + trackWidth(tracks, stands) / 2 <= box.scrollLeft + box.clientWidth;
    await tick();
    for (const kept of [seen ? on : undefined, column]) {
      if (kept === undefined) continue;
      const end = NAMES + kept.left + kept.width - box.clientWidth;
      if (end > box.scrollLeft) box.scrollLeft = end;
    }
    if (column !== undefined && column.left < box.scrollLeft) box.scrollLeft = column.left;
  }

  /** The most characters of a value a cell draws: more than its column shows. */
  const DRAWN = 60;
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroller takes focus so the arrows scroll it (arrival focus, design system Dialogs) -->
<div class="tf-vbs-wrap" tabindex="0" role="region" aria-label="Values by step" bind:this={scroller}>
  {#if band !== undefined}<div class={["tf-vbs-band", `tf-vbs-${columns[stands]!.tone}`]} {@attach band}></div>{/if}
  <table class="tf-vbs-grid">
    <colgroup>
      <col width={NAMES} />
      {#if before !== undefined}<col width={columnWidth(before)} />{/if}
      {#each columns as _, at (at)}<col width={trackWidth(tracks, at)} {@attach at === columns.length - 1 && lastWidth} />{/each}
      <col />
    </colgroup>
    <thead>
      <tr>
        <th scope="col" class="tf-vbs-n">Name</th>
        {#if before !== undefined}<th scope="col" class="tf-vbs-h tf-vbs-muted" title={before}>{before}</th>{/if}
        {#each columns as column, at (at)}
          <th scope="col" class={["tf-vbs-h", `tf-vbs-${column.tone}`, { "tf-vbs-on": at === stands }]} title={labelOrPass(column)} aria-current={at === stands ? "step" : undefined}
            >{#if column.state !== undefined && hrefAt !== null}<a href={hrefAt(column.state)}>{labelOrPass(column)}</a>{:else}{labelOrPass(column)}{/if}</th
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
            <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
            <tr class={{ "tf-vbs-open": row.key === open }} onclick={(event) => pressed(event, row)}>
              <th scope="row" class="tf-vbs-n" title={lineOf(row) === undefined ? row.name : `${row.name}, ${lineOf(row)}`}
                >{@render nameButton(row.name, lineOf(row), row.key === open)}</th
              >
              {#if before !== undefined}<td class="tf-vbs-c" title={row.start === undefined ? undefined : tipWords(row.start)}>{#if row.start !== undefined}<div>{@render held(row.start, hrefOf, DRAWN)}</div>{/if}</td>{/if}
              {#each gridCells(row, columns.length) as cell (cell.at)}
                {#if cell.kind === "set"}
                  <td class={["tf-vbs-c", { "tf-vbs-chg": cell.was !== undefined && !cell.ended }]} title={cellTip(cell)}
                    ><div>{#if cell.ended}{@render gone(true)}{" "}{/if}{@render held(cell.value, hrefOf, DRAWN)}{#if cell.sets > 1}{" "}<span class="tf-vbs-x">{thousands(cell.sets)}×</span>{/if}{#if cell.gone}{" "}{@render gone(false)}{/if}</div></td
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
