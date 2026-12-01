<!--
  An adapter page's table (spec #2719, #2732): the columns the adapter names, each of a kind, and rows of typed values
  the shell says in its own words, the same words as on Builds: an instant as a run's time, a duration as a run's
  length, a size as an artifact's. A state is drawn by its tone as the Builds rail's glyph; steps are a mark each up to
  ten, then a bar that fills with *step n of m* beside it.

  Column widths are typed sizes (`size.ts`), one grid track each, which the header and every row take, so a column
  stands where its header does. Columns of numbers, instants, durations and sizes align right. Every row is one height,
  and a table with a key column is one height of two lines. Rows are windowed: with thousands only those near the view
  are drawn (`shell/windowed.svelte.ts`). A running duration counts on each second between reads (`runClock`). With no
  row the table draws the adapter's line: its no-match line where it gave one, else its empty line.

  A row that has an address opens it on a press and on `Enter` (#2733), and the rows that have one go with it as the
  list `J` and `K` step through (`../adapter-page/walk.svelte.ts`). `↑` and `↓` pick a row, which calls nobody.
  `Enter` in a filter's search opens the one row of its answer, or picks the first of several (#2734).

  A table that says so (`older`, #2747) on a page that reads them has its rows past what the mirror keeps read from the
  source as the reader nears its end (`../tickets/near-end.ts`), or presses the adapter's *more*: they join under its own
  rows, a page at a time, until the adapter's *start* line says its history begins there.

  A row's actions (#2748) stand at its end, in a column of their own of a fixed width, so a row that gains or loses one
  neither grows nor moves the columns. A write pressed there is drawn as its echo in the same place, *Pause queued* then
  *Pause sent*, until a read shows the state itself (`host.echo`). A press or `Enter` on an action is the action's, never
  the row's.
-->
<script module lang="ts">
  import type { ColumnKind, Tone } from "../../ipc/entity";
  import type { GlyphTone } from "../builds/builds";

  /** The most columns a table draws: an adapter's columns are a handful, and a row's cells are cut to them. */
  export const MAX_COLUMNS = 24;
  /** The most steps drawn as a mark each; past it a run of steps is one bar that fills. */
  export const MAX_STEP_MARKS = 10;

  /** Whether a column of `kind` aligns right: figures, read down a column by their last digit. */
  export const alignsRight = (kind: ColumnKind) => kind === "number" || kind === "instant" || kind === "duration" || kind === "size";

  /** A state's tone as the Builds glyph draws it: in motion is the running dot. */
  export const glyphOf = (tone: Tone): GlyphTone => (tone === "info" ? "run" : tone);

  /**
   * The width of a table's column of row actions (#2748): fixed, so the column stands where it stood whatever a row's
   * actions or echo are, and two small buttons or an echo's words fit.
   */
  export const ACTIONS_PX = 156;

  /** What mark `i` (from 0) of a run of steps at `step` is: passed, the one it is at in its tone, or to come. */
  export function stepMark(i: number, step: number, tone: Tone): string {
    return i < step - 1 ? "ok" : i === step - 1 ? tone : "todo";
  }
</script>

<script lang="ts">
  import { flushSync, tick, untrack } from "svelte";

  import type { Size, TableRow, ViewBlock, ViewValue } from "../../ipc/entity";
  import { Windowed } from "../../shell/windowed.svelte";
  import { elapsedSeconds, runClock } from "../builds/run-clock.svelte";
  import { sizeText } from "../builds/run-reads";
  import TfRunGlyph from "../builds/TfRunGlyph.svelte";
  import { thousands } from "../counted";
  import { stateWord } from "../state-word";
  import { clockLabel, runLengthLabel } from "../../time/format";
  import TfStateChip from "../TfStateChip.svelte";
  import TfActionButtons from "./TfActionButtons.svelte";
  import type { ActOn, BlockHost } from "./TfBlocks.svelte";
  import { tracks } from "./size";
  import { nearEnd } from "../tickets/near-end";

  let { block, host }: { block: Extract<ViewBlock, { type: "table" }>; host: BlockHost } = $props();

  const columns = $derived(block.columns.slice(0, MAX_COLUMNS));
  /** Whether the table reads its rows past the mirror (#2747): it says so, and stands on a page that reads them. */
  const older = $derived(block.older !== undefined && host.older !== undefined ? host.older : null);
  /**
   * The rows, then those read past the mirror (#2747), a key given twice drawn once: a row is kept by its key, and the
   * answer's own row wins.
   */
  const rows = $derived.by(() => {
    const seen = new Set<string>();
    return [...block.rows, ...(older?.rows() ?? [])].filter((row) => !seen.has(row.key) && (seen.add(row.key), true));
  });
  const olderState = $derived(older?.state() ?? "end");
  /** Read the rows before the last drawn, unless a read is out, the history started, or the last read failed. */
  function reach() {
    if (older === null || olderState !== "more") return;
    older.more(rows.at(-1)?.key ?? "");
  }
  /** Whether the table draws its rows' actions: a column of its own at the end, when any row has one. */
  const acting = $derived(rows.some((row) => (row.actions ?? []).length > 0));
  const tracksOf = $derived<(Size | null)[]>([...columns.map((column) => column.width ?? null), ...(acting ? [{ type: "pixels" as const, px: ACTIONS_PX }] : [])]);
  /** Where a row's action is pressed: its item, what it is called (its key), and its place, which its echo stands in. */
  const onRow = (row: TableRow): ActOn => ({ entity: row.entity ?? null, title: row.key, place: `row:${row.key}` });

  /** One height for every row: two lines where a column holds a key and its second line. */
  const twoLines = $derived(columns.some((column) => column.kind === "key"));

  // svelte-ignore state_referenced_locally
  const win = new Windowed({ count: () => rows.length, key: (i) => rows[i]!.key, estimate: twoLines ? 46 : 36, from: 40 });

  /** The address a row opens, where it has one and the table stands on a page; else the row is plain. */
  const opens = (row: TableRow) => (row.path !== null && host.openRow !== null && host.hrefOfPath(row.path) !== null ? row.path : null);

  /**
   * The picked row's key (#2733): what the arrows move and `Enter` opens, drawn in the frame after the key. Picking calls
   * nobody. `null` until the reader picks, when the first row is the one `Tab` reaches.
   */
  let picked = $state<string | null>(null);
  const focusKey = $derived(picked !== null && rows.some((row) => row.key === picked) ? picked : (rows[0]?.key ?? null));
  let body = $state<HTMLElement | null>(null);

  /** Picks row `index` and gives it focus, drawing it first if the window had not. */
  function pick(index: number) {
    const row = rows[index];
    if (row === undefined) return;
    picked = row.key;
    win.reveal(index);
    flushSync();
    body?.querySelector<HTMLElement>(`[data-key="${CSS.escape(row.key)}"]`)?.focus();
  }

  /** Opens `row`'s address, with the rows that have one as the list `J` and `K` step through. */
  function open(row: TableRow) {
    if (opens(row) === null || host.openRow === null) return;
    const walk = rows.flatMap((one) => {
      const path = opens(one);
      return path === null ? [] : [{ key: one.key, path }];
    });
    host.openRow(
      walk,
      walk.findIndex((one) => one.key === row.key),
    );
  }

  function onkeydown(event: KeyboardEvent) {
    // A key on one of the row's actions is the action's.
    if (event.target !== event.currentTarget) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
    const at = rows.findIndex((row) => row.key === focusKey);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      pick(Math.min(rows.length - 1, Math.max(0, at + (event.key === "ArrowDown" ? 1 : -1))));
    } else if (event.key === "Enter" && at >= 0) {
      event.preventDefault();
      open(rows[at]!);
    }
  }

  // Back on the list from a walk (`Esc`), the row last stood at is picked and holds focus, so the arrows go on from it.
  // Once, as the table draws: a later read of the same list leaves the reader's pick and focus where they are.
  let restored = false;
  $effect(() => {
    if (restored || body === null) return;
    const left = host.leftRow();
    const index = left === null ? -1 : rows.findIndex((row) => row.key === left);
    restored = true;
    if (index >= 0) void tick().then(() => pick(index));
  });

  // `Enter` in a filter's search (#2734), once the answer for its words is drawn: the one row that matches opens, and of
  // several the first is picked, so the arrows go on from it.
  $effect(() => {
    if (host.entered === undefined || !host.entered()) return;
    untrack(() => {
      const [first, second] = rows;
      if (first === undefined) return;
      void tick().then(() => (second === undefined && opens(first) !== null ? open(first) : pick(0)));
    });
  });
</script>

{#snippet cell(value: ViewValue | null | undefined)}
  {#if value === null || value === undefined}
    <!-- An empty cell. -->
  {:else if value.type === "state"}
    <TfRunGlyph tone={glyphOf(value.tone)} word={stateWord(value.word)} />
  {:else if value.type === "text"}
    <span class="tf-cut">{value.text}</span>
  {:else if value.type === "mono"}
    <span class="tf-cut tf-vt-mono">{value.text}</span>
  {:else if value.type === "key"}
    <span class="tf-vt-key"
      ><span class="tf-cut tf-vt-mono">{value.key}</span>{#if value.second !== null}<span class="tf-cut tf-vt-second">{value.second}</span>{/if}</span
    >
  {:else if value.type === "number"}
    {thousands(value.number)}
  {:else if value.type === "instant"}
    <time datetime={value.at}>{clockLabel(value.at, new Date(), true)}</time>
  {:else if value.type === "duration"}
    {#if value.since !== null}
      <span class="tf-vt-running">{runLengthLabel(elapsedSeconds(value.since, runClock.now))}</span>
    {:else}
      {runLengthLabel(value.seconds)}
    {/if}
  {:else if value.type === "size"}
    {sizeText(value.bytes)}
  {:else if value.type === "steps"}
    {@const of = Math.max(0, Math.trunc(value.of))}
    {@const step = Math.min(of, Math.max(0, Math.trunc(value.step)))}
    {#if of <= MAX_STEP_MARKS}
      <span class="tf-vt-pips" role="img" aria-label="Step {step} of {of}" title="Step {step} of {of}"
        >{#each { length: of } as _, i (i)}<i class="tf-vt-pip-{stepMark(i, step, value.tone)}"></i>{/each}</span
      >
    {:else}
      <span class="tf-vt-steps"
        ><svg class="tf-vt-prog tf-vt-prog-{value.tone}" viewBox="0 0 100 7" preserveAspectRatio="none" aria-hidden="true"
          ><rect class="tf-vt-prog-t" width="100" height="7" /><rect class="tf-vt-prog-v" width={(100 * step) / of} height="7" /></svg
        ><span class="tf-vt-nth">step {step} of {of}</span></span
      >
    {/if}
  {/if}
{/snippet}

{#snippet line(row: TableRow, index: number, attach: ReturnType<typeof win.row>)}
  {@const path = opens(row)}
  <!-- A row that has an address opens it on a press and on `Enter`; one that has none is plain. -->
  <div
    class="tf-vt-row"
    class:tf-row={path !== null}
    class:tf-vt-picked={row.key === picked}
    role="row"
    aria-rowindex={index + 2}
    tabindex={row.key === focusKey ? 0 : -1}
    aria-selected={row.key === picked}
    data-key={row.key}
    onclick={(event) => {
      if (event.target instanceof Element && event.target.closest(".tf-vt-acts") !== null) return;
      picked = row.key;
      open(row);
    }}
    {onkeydown}
    {@attach attach}
  >
    {#each columns as column, c (c)}
      <div class="tf-vt-cell tf-vt-{column.kind}" class:tf-vt-right={alignsRight(column.kind)} role="gridcell">{@render cell(row.cells[c])}</div>
    {/each}
    {#if acting}
      {@const on = onRow(row)}
      {@const echo = host.echo?.(row.actions ?? [], on) ?? null}
      <!-- A press on an action is the action's: it neither picks nor opens the row. -->
      <div class="tf-vt-cell tf-vt-acts" role="gridcell">
        {#if echo !== null}<TfStateChip text={echo} tone="info" class="tf-queued-mark" />{:else}<TfActionButtons actions={row.actions ?? []} small onpress={(action) => host.act(action, on)} />{/if}
      </div>
    {/if}
  </div>
{/snippet}

<div class="tf-vt" class:tf-vt-two={twoLines} {@attach tracks(tracksOf)}>
  <div role="grid" aria-rowcount={rows.length + 1}>
    <div class="tf-vt-row tf-vt-head" role="row" aria-rowindex={1}>
      {#each columns as column, c (c)}
        <div class="tf-vt-cell" class:tf-vt-right={alignsRight(column.kind)} role="columnheader">{column.label}</div>
      {/each}
      {#if acting}<div class="tf-vt-cell" role="columnheader"><span class="tf-sr">Actions</span></div>{/if}
    </div>
    {#if rows.length > 0}
      <div class="tf-vt-body" role="rowgroup" bind:this={body} {@attach win.list}>
        {#each win.slice(rows) as row, i (row.key)}
          {@render line(row, win.start + i, win.row(row.key))}
        {/each}
      </div>
    {/if}
  </div>
  {#if rows.length === 0}<div class="tf-empty tf-vt-none"><p>{block.no_match ?? block.empty}</p></div>{/if}
  {#if older !== null && block.older !== undefined}
    <!-- Watched from under the last row: nearing it reads the next rows past the mirror (#2747). -->
    <!-- Attached again as rows land and as the reading comes back to *more* (the source's answer over a draw), so a mark left in reach reads on. -->
    <div class="tf-older" {@attach nearEnd(reach, () => (olderState === "more" ? rows.length : -1))}>
      {#if typeof olderState === "object"}
        <p class="tf-dim">Older rows could not be read: {olderState.failed}</p>
        <button type="button" class="tf-btn tf-sm" onclick={() => older?.more(rows.at(-1)?.key ?? "")}>Try again</button>
      {:else if olderState === "reading"}
        <p class="tf-dim">Reading older rows…</p>
      {:else if olderState === "end"}
        <p class="tf-dim">{block.older.start}</p>
      {:else if olderState === "waiting"}
        <!-- Drawn from the mirror: nothing is read past it until the source's answer lands (#2738). -->
      {:else}
        <button type="button" class="tf-btn tf-sm tf-ghost" onclick={reach}>{block.older.more}</button>
      {/if}
    </div>
  {/if}
</div>
