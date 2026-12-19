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
  - **Only the columns in view are drawn**, and some past them each way (#2868): the 125 passes of a long loop took 335 ms
    of a press at CPU 6x with about nine in view. Every column keeps its `col`, so the widths, the scroll and the names
    are as with all of them drawn; a row's undrawn ones are one empty cell over as many columns. `aria-colcount` and
    `aria-colindex` say how many there are and which each cell is in. A column that holds the focus or marked words
    stays drawn wherever the grid is scrolled. Every column is drawn where the rest count too: for words marked over
    several rows, which a copy takes whole, and from a `Tab` in the grid or back into it, which stops at each link and chip.
  - A value stands on one line, its first characters alone, whole on hover as far as a tip goes. A file is the chip that opens it.
  - **A press on a cell or a name** opens the value dialog over the page (#2973), at the write whose value stands in the
    cell, and one on a file's chip the dialog on the file. The scroll stays.
-->
<script lang="ts">
  import { flushSync, untrack } from "svelte";
  import type { PageLink, ValueColumn } from "../../ipc/entity";
  import { thousands } from "../counted";
  import { held, nameButton } from "./TfHeldValue.svelte";
  import { cellTip, columnEdges, columnsOver, columnWidth, drawnCells, drawnWidth, gridCells, gridWidth, NAMES, scrolledOver, scrolledTo, trackWidth, WHOLE, widened, type Gap, type GridTracks, type Stretch } from "./values-grid";
  import { labelOrPass } from "../pass-name";
  import { lineOf, tipWords, type ValueRow } from "./values-by-step";
  import { BEFORE, nameAsk, rowPressed, writeAt, type OpenValue } from "./values-views";

  let {
    columns,
    before,
    rows,
    focus,
    stands,
    onvalue,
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
    /** Opens the value dialog on a name, a value or a file's chip (#2973). */
    onvalue: OpenValue;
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

  /** The columns' headers as cells of their row, and what keeps a cell or a stretch of undrawn ones its element. */
  const heads = $derived(columns.map((_, at) => ({ at })));
  const keyOf = (cell: { at: number } | Gap) => ("at" in cell ? cell.at : -1 - cell.n);

  let wider = $state.raw<ReadonlyMap<number, number>>(new Map());
  const tracks = $derived<GridTracks>({ before, columns, wider });
  let scroller = $state<HTMLElement>();
  /** The columns last drawn, which the scroll stands over, and where it stood over them. Not reactive. */
  let drawn: GridTracks | undefined;
  let stood = 0;
  /** Whether what stands at the start of `was` is another column in `now`: only then is the scroll read or set. */
  const slid = (was: GridTracks, now: GridTracks) => (was.before === undefined) !== (now.before === undefined) || was.columns[0]?.first !== now.columns[0]?.first;

  /** How far past the view columns are drawn each way, in px, and how near the view may come to the last of them before more are. */
  const [PAST, NEAR] = [600, 300];
  /**
   * The part of the grid's width its columns are drawn for, `null` for all of it (no width: the page is not laid out, so
   * nothing is out of view). First what a box as wide as the window shows of it, which is more than the grid's own box
   * does: the rest joins once that has drawn.
   */
  let over = $state.raw<{ left: number; right: number } | null>(
    untrack(() => {
      const left = scrolledTo(tracks, focus, window.innerWidth);
      return { left, right: left + window.innerWidth };
    }),
  );
  /** The columns drawn out of view, for what the reader holds there: the focus, or marked words. */
  let kept = $state.raw<readonly Stretch[]>([]);
  const parts = $derived([over === null ? WHOLE : columnsOver(tracks, over.left, over.right), ...kept]);
  /** Draws the columns for where the box is scrolled, if the view comes near the end of those drawn. */
  function drawInView() {
    const box = scroller;
    if (box === undefined || box.clientWidth === 0) return;
    const [left, right] = [box.scrollLeft, box.scrollLeft + box.clientWidth - NAMES];
    const [now, near] = [parts[0]!, columnsOver(tracks, left - NEAR, right + NEAR)];
    if (over !== null && now.from <= near.from && now.to >= near.to) return;
    keepHeld();
    over = { left: left - PAST, right: right + PAST };
  }
  /** Keeps the columns of the focus and of the marked words drawn, as they stand now. */
  function keepHeld() {
    const focus = focused();
    tabbed &&= focus !== null;
    const held = [tabbed ? WHOLE : focus, marked()].filter((one) => one !== null);
    // Told at each move of a pointer that marks words: nothing is drawn anew for the same columns.
    if (held.length !== kept.length || held.some(({ from, to }, n) => from !== kept[n]!.from || to !== kept[n]!.to)) kept = held;
  }
  /** The columns the focus is in, none on a name's button or the box itself, `null` outside the grid. */
  function focused(): Stretch | null {
    if (!scroller?.contains(document.activeElement)) return null;
    const cell = cellOf(document.activeElement);
    return (cell === null ? null : columnsOf(cell)) ?? NONE;
  }
  const NONE: Stretch = { from: 0, to: 0 };
  /** Whether the focus came to where it is in the grid by `Tab`. Not reactive. */
  let tabbed = false;
  /**
   * `Tab` in the grid, or `⇧Tab` from what comes after it, goes to the next stop the page holds: every column is drawn
   * before the browser looks for it. `Tab` into the grid stops at the box first, which needs none.
   */
  function tabs(event: KeyboardEvent) {
    const [box, from] = [scroller, document.activeElement];
    if (event.key !== "Tab" || box === undefined || box.clientWidth === 0 || over === null || from === null || tabbed) return;
    const after = event.shiftKey && (box.compareDocumentPosition(from) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0 && from.closest(".tf-dialog") === null;
    if (!after && !box.contains(from)) return;
    tabbed = true;
    flushSync(() => (kept = [WHOLE]));
  }
  /** The columns the reader's marked words run over: all of them where they run over more than one row. */
  function marked(): Stretch | null {
    const selection = getSelection();
    if (selection === null || selection.isCollapsed || selection.rangeCount === 0 || scroller === undefined) return null;
    const range = selection.getRangeAt(0);
    if (!range.intersectsNode(scroller)) return null;
    const [first, last] = [cellOf(range.startContainer), cellOf(range.endContainer)];
    if (first === null || last === null || first.parentElement !== last.parentElement || unplaced(first) || unplaced(last)) return WHOLE;
    return { from: columnsOf(first)?.from ?? 0, to: columnsOf(last)?.to ?? 0 };
  }
  const cellOf = (node: Node | null): HTMLTableCellElement | null => (node instanceof Element ? node : (node?.parentElement ?? null))?.closest<HTMLTableCellElement>(".tf-vbs-grid :is(th, td)") ?? null;
  /** The columns a cell stands over, `null` for a name's. */
  function columnsOf(cell: HTMLTableCellElement): Stretch | null {
    const at = columnOf(cell);
    return at < 0 ? null : { from: at, to: at + cell.colSpan };
  }
  // Once the first columns have drawn, those past the view; and as the box gets wider.
  $effect(() => {
    const box = scroller;
    if (box === undefined) return;
    let soon: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => (soon = setTimeout(drawInView)));
    const sized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(drawInView);
    sized?.observe(box);
    document.addEventListener("selectionchange", keepHeld);
    window.addEventListener("keydown", tabs, true);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(soon);
      sized?.disconnect();
      document.removeEventListener("selectionchange", keepHeld);
      window.removeEventListener("keydown", tabs, true);
    };
  });

  // Read before the columns change: a grid that got narrower has its scroll cut to its new end by the browser. The columns
  // drawn are those of where it will stand.
  $effect.pre(() => {
    const now = tracks;
    untrack(() => {
      const box = scroller;
      if (drawn === undefined || box === undefined || !slid(drawn, now)) return;
      stood = box.scrollLeft;
      // The focus keeps its place among the columns, and those in view move to others.
      keepHeld();
      const by = scrolledOver(stood, drawn, now) - stood;
      if (over !== null) over = { left: over.left + by, right: over.right + by };
    });
  });
  $effect(() => {
    const now = tracks;
    const was = drawn;
    drawn = now;
    const box = scroller;
    if (box === undefined) return;
    if (was === undefined) {
      if (box.clientWidth === 0) over = null;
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

  /** The place a screen reader counts column `at` as: after the names' and, where it stands, the one before the first. */
  const placeOf = (at: number) => at + (before === undefined ? 2 : 3);
  /** The column a cell begins at, `-1` for the one before the first and lower for a name's. */
  const columnOf = (cell: HTMLTableCellElement): number => Number(cell.getAttribute("aria-colindex")) - placeOf(0);

  /** Whether a cell stands in no column: the room of those not drawn, and the room left over after the last. */
  const unplaced = (cell: HTMLTableCellElement): boolean => cell.getAttribute("aria-hidden") === "true";

  /** A press in `row`: on its name, or on the cell of a column. */
  function pressed(event: MouseEvent, row: ValueRow) {
    const on = rowPressed(event);
    if (on === null) return;
    const cell = (event.target as Element).closest<HTMLTableCellElement>("td");
    if (cell !== null && unplaced(cell)) return;
    if (cell === null) return onvalue(nameAsk(row, undefined));
    onvalue(nameAsk(row, writeAt(row, columnOf(cell), columns)));
  }

  /** The most characters of a value a cell draws: more than its column shows. */
  const DRAWN = 60;
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroller takes focus so the arrows scroll it (arrival focus, design system Dialogs) -->
<div class="tf-vbs-wrap" tabindex="0" role="region" aria-label="Values by step" bind:this={scroller} onscroll={drawInView}>
  {#if band !== undefined}<div class={["tf-vbs-band", `tf-vbs-${columns[stands]!.tone}`]} {@attach band}></div>{/if}
  <table class="tf-vbs-grid" aria-colcount={columns.length + placeOf(0) - 1}>
    <colgroup>
      <col width={NAMES} />
      {#if before !== undefined}<col width={columnWidth(before)} />{/if}
      {#each columns as _, at (at)}<col width={trackWidth(tracks, at)} {@attach at === columns.length - 1 && lastWidth} />{/each}
      <col />
    </colgroup>
    <thead>
      <tr>
        <th scope="col" class="tf-vbs-n" aria-colindex={1}>Name</th>
        {#if before !== undefined}<th scope="col" class="tf-vbs-h tf-vbs-muted" aria-colindex={2} title={before}>{before}</th>{/if}
        {#each drawnCells(heads, columns.length, parts) as head (keyOf(head))}
          {#if "kind" in head}{@render undrawn(head.span)}{:else}
          {@const at = head.at}
          {@const column = columns[at]!}
          <th scope="col" class={["tf-vbs-h", `tf-vbs-${column.tone}`, { "tf-vbs-on": at === stands }]} aria-colindex={placeOf(at)} title={labelOrPass(column)} aria-current={at === stands ? "step" : undefined}
            >{#if column.state !== undefined && hrefAt !== null}<a href={hrefAt(column.state)}>{labelOrPass(column)}</a>{:else}{labelOrPass(column)}{/if}</th
          >{/if}
        {/each}
        <td aria-hidden="true"></td>
      </tr>
    </thead>
    {#each groups as group (group.id)}
      {#if group.rows.length > 0}
        <tbody class={`tf-vbs-${group.id}`}>
          <tr class="tf-vbs-g"><th colspan={across} scope="rowgroup"><span>{group.title} <span class="tf-dim">{group.says}</span></span></th></tr>
          {#each group.rows as row (row.key)}
            {@const cells = gridCells(row, columns.length)}
            <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
            <tr onclick={(event) => pressed(event, row)}>
              <th scope="row" class="tf-vbs-n" aria-colindex={1} title={lineOf(row) === undefined ? row.name : `${row.name}, ${lineOf(row)}`}
                >{@render nameButton(row.name, lineOf(row))}</th
              >
              {#if before !== undefined}<td class="tf-vbs-c" aria-colindex={2} title={row.start === undefined ? undefined : tipWords(row.start)}>{#if row.start !== undefined}<div>{@render held(row.start, hrefOf, DRAWN, (file) => onvalue({ kind: "file", file, write: BEFORE }))}</div>{/if}</td>{/if}
              {#each drawnCells(cells, columns.length, parts) as cell (keyOf(cell))}
                {#if cell.kind === "gap"}{@render undrawn(cell.span)}
                {:else if cell.kind === "set"}
                  <td class={["tf-vbs-c", { "tf-vbs-chg": cell.was !== undefined && !cell.ended }]} aria-colindex={placeOf(cell.at)} title={cellTip(cell)}
                    ><div>{#if cell.ended}{@render gone(true)}{" "}{/if}{@render held(cell.value, hrefOf, DRAWN, (file) => onvalue({ kind: "file", file, write: writeAt(row, cell.at, columns) }))}{#if cell.sets > 1}{" "}<span class="tf-vbs-x">{thousands(cell.sets)}×</span>{/if}{#if cell.gone}{" "}{@render gone(false)}{/if}</div></td
                  >
                {:else if cell.kind === "holds"}
                  <td class={["tf-vbs-line", { "tf-vbs-ends": cell.ends }]} aria-colindex={placeOf(cell.at)} colspan={cell.span} title={cellTip(cell)}><i></i><span class="tf-sr">holds</span></td>
                {:else if cell.kind === "gone"}
                  <td class="tf-vbs-c" aria-colindex={placeOf(cell.at)} title={cellTip(cell)}>{@render gone(false)}</td>
                {:else}
                  <td aria-colindex={placeOf(cell.at)} colspan={cell.span}></td>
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

<!-- The room of the columns not drawn in a row. -->
{#snippet undrawn(span: number)}<td class="tf-vbs-gap" colspan={span} aria-hidden="true"></td>{/snippet}

<!-- The mark of a name gone, `first` where a new value stands after it in the same cell. -->
{#snippet gone(first: boolean)}<i class={["tf-vbs-gone", { "tf-vbs-first": first }]}><span class="tf-sr">gone</span></i>{/snippet}
