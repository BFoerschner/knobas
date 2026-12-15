<!--
  *At a step* of a *values by step* block (spec #2857, #2863), as the mockup draws it (`mockups/orchestra/`, its README's
  idea 5): the columns down the side, one picked, and beside them every name as that column left it. The
  names it wrote stand first, once each: what it left, what the name held before it, and how often it wrote it where that
  was more than once, which opens its writes in the value dialog. Then each name it left alone, with the column that last wrote it. The column
  the item stands or stopped in has its tone down the side, whichever is picked.

  - **The pick is the block's own** (`TfValuesByStep.svelte`), so a press and `↑` `↓` ask nobody. The two keys work
    wherever the focus is on the page but in a field, a dialog, a menu or the page's rail, and stop at
    the ends.
  - **The side scrolls on its own**, just far enough for a column the reader picks, and the page with it where the column
    would stand past its edge. A read that moves the pick on to the newest column takes the side along only where the one
    before it was in view, and one whose window slid on leaves the columns in view where they are.
  - **The page keys read the values**, also with the focus on the picked column (`data-reading-rail`, `focus-keep.ts`).
-->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { HeldValue, PageLink, Tone, ValueColumn, ValueWrite } from "../../ipc/entity";
  import { inTextField } from "../../shell/keys";
  import type { GlyphTone } from "../builds/builds";
  import TfRunGlyph from "../builds/TfRunGlyph.svelte";
  import { counted, thousands } from "../counted";
  import { pageVisible } from "../kept-pages.svelte";
  import { layers } from "../layers.svelte";
  import { held, nameButton, wasHeld } from "./TfHeldValue.svelte";
  import { labelOrPass } from "../pass-name";
  import { columnWords, lineOf, sinceBefore, type ValueRow } from "./values-by-step";
  import { atColumn, BEFORE, DRAWN, nameAsk, rowPressed, slidBy, type Change, type KeptValue, type OpenValue } from "./values-views";

  let {
    columns,
    before,
    rows,
    changes,
    at,
    stands,
    onpick,
    onvalue,
    hrefOf,
    hrefAt,
  }: {
    columns: ValueColumn[];
    /** The label of the column before the first one; `undefined` draws none. */
    before: string | undefined;
    rows: ValueRow[];
    changes: readonly Change[];
    /** The place of the picked column, `-1` for the one before the first. */
    at: number;
    /** The place of the column the item stands in, `-1` where none is drawn. */
    stands: number;
    onpick: (at: number) => void;
    /** Opens the value dialog on a name, a value or a file's chip (#2973). */
    onvalue: OpenValue;
    hrefOf: (opens: PageLink) => string | null;
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  const first = $derived(before === undefined ? 0 : -1);
  const left = $derived(atColumn(rows, at, columns));
  const column = $derived(columns[at]);
  const words = $derived(columnWords({ columns, before }, at));
  /** How many names each column wrote, as many as it lists first. */
  const counts = $derived.by(() => {
    const names = new Map<number, Set<string>>();
    for (const { column, row } of changes) if (column >= 0) names.set(column, (names.get(column) ?? new Set()).add(row));
    return names;
  });
  const places = $derived(Array.from({ length: columns.length - first }, (_, n) => n + first));

  const GLYPH: Record<Tone, GlyphTone> = { ok: "ok", err: "err", warn: "warn", info: "run", muted: "none" };

  /** The side's room above its first row and under its last, as its padding in `blocks.css`. */
  const ROOM = 4;
  let side = $state<HTMLElement>();
  /** The side as last drawn: its columns, the picked one, and where its scroll stood. Not reactive. */
  let drawn: { columns: ValueColumn[]; first: number; at: number } | undefined;
  let stood = 0;
  /** A pick of the reader's that the side has yet to bring into view. */
  let walked = false;
  // Read before the columns change: a side that got shorter has its scroll cut to its new end by the browser.
  $effect.pre(() => {
    const [now, from] = [columns, first];
    const box = untrack(() => side);
    if (box !== undefined && drawn !== undefined && (drawn.first !== from || slidBy(drawn.columns, now) !== 0)) stood = box.scrollTop;
  });
  $effect(() => {
    const now = { columns, first, at };
    const was = drawn;
    drawn = now;
    const box = side;
    if (box === undefined) return;
    // Every row is as tall as the next one.
    const row = (box.firstElementChild as HTMLElement | null)?.offsetHeight ?? 0;
    /** Scrolls the side just far enough for column `n`. */
    const reveal = (n: number) => {
      const top = (n - now.first) * row;
      const end = top + row + 2 * ROOM - box.clientHeight;
      if (top < box.scrollTop) box.scrollTop = top;
      else if (end > box.scrollTop) box.scrollTop = end;
    };
    if (was === undefined) return reveal(now.at);
    const gone = slidBy(was.columns, now.columns);
    const slid = gone + now.first - was.first;
    if (slid !== 0) box.scrollTop = Math.max(0, stood - slid * row);
    const stands = was.at - gone;
    if (stands === now.at) return;
    const top = (stands - now.first) * row + ROOM;
    if (walked || (top >= box.scrollTop && top + row <= box.scrollTop + box.clientHeight)) reveal(now.at);
    // The reader's pick alone moves the page. Guarded: jsdom has no `scrollIntoView`.
    if (walked) box.children[now.at - now.first]?.scrollIntoView?.({ block: "nearest" });
    walked = false;
  });

  /** The reader's pick, of the one already shown too: from then on it stays, whatever a read brings. */
  function pick(n: number) {
    if (n < first || n >= columns.length) return;
    walked = n !== at;
    onpick(n);
  }

  /** A press on the row of the name `of`, whose value `write` left here. */
  function pressed(event: MouseEvent, of: ValueRow, write: ValueWrite | typeof BEFORE | undefined) {
    if (rowPressed(event) !== null) onvalue(nameAsk(of, write));
  }
  /** A press on a file's chip: the dialog on the file, at the write that left it there. */
  const chip =
    (write: ValueWrite | typeof BEFORE | undefined, fromBefore = false) =>
    (file: Extract<HeldValue, { type: "file" }>) =>
      onvalue({ kind: "file", file, write, fromBefore });

  const shown = pageVisible();
  onMount(() => {
    const onkey = (event: KeyboardEvent) => {
      if ((event.key !== "ArrowDown" && event.key !== "ArrowUp") || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || event.defaultPrevented || !shown()) return;
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && (inTextField(focused) || focused.closest(".tf-dialog, select, [role='menu'], .tf-pl-list, .tf-vbs-hist") !== null)) return;
      if (layers.open.some((layer) => layer.kind !== "panel")) return;
      event.preventDefault();
      pick(at + (event.key === "ArrowDown" ? 1 : -1));
      // The side is one stop of `Tab`: the focus goes with the pick.
      if (side?.contains(focused) === true) void tick().then(() => side?.querySelector<HTMLElement>('[aria-current="true"]')?.focus({ preventScroll: true }));
    };
    window.addEventListener("keydown", onkey);
    return () => window.removeEventListener("keydown", onkey);
  });
</script>

<div class="tf-vbs-at">
  <div class="tf-vbs-side" role="group" aria-label="Pick a step" data-reading-rail bind:this={side}>
    {#each places as n (n)}
      {@const count = counts.get(n)?.size}
      {@const here = n >= 0 && n === stands}
      <button type="button" class={["tf-vbs-step", here && `tf-vbs-stands tf-vbs-${columns[n]!.tone}`]} aria-current={n === at ? "true" : undefined} tabindex={n === at ? 0 : -1} onclick={() => pick(n)}
        ><span aria-hidden="true"><TfRunGlyph tone={n < 0 ? "none" : GLYPH[columns[n]!.tone]} word="" /></span><span class="tf-cut" title={`${columnWords({ columns, before }, n)}${here ? ", where it stands" : ""}`}>{columnWords({ columns, before }, n)}</span
        >{#if count !== undefined}<span class="tf-vbs-count" title={`${counted(count, "name", "names", thousands)} changed here`}>{count}</span>{/if}{#if here}<span class="tf-sr">, where it stands</span>{/if}</button
      >
    {/each}
  </div>
  <div class="tf-vbs-pane">
    <div class="tf-vbs-head">
      <span class="tf-vbs-walk">
        <button type="button" class="tf-iconbtn tf-sm" disabled={at <= first} onclick={() => pick(at - 1)} aria-label="The step before" title="The step before (↑)"
          ><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 10l4-4 4 4" /></svg></button
        ><button type="button" class="tf-iconbtn tf-sm" disabled={at >= columns.length - 1} onclick={() => pick(at + 1)} aria-label="The step after" title="The step after (↓)"
          ><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg></button
        >
      </span>
      <h3>{#if column?.state !== undefined && hrefAt !== null}<a href={hrefAt(column.state)}>{words}</a>{:else}{words}{/if}</h3>
      <span class="tf-vbs-said">{at < 0 ? "" : `column ${at + 1} of ${columns.length} · `}{left.held} of {rows.length} names hold a value here</span>
    </div>
    <table class="tf-tbl tf-vbs-tbl">
      <colgroup><col class="tf-vbs-c-name" /><col /><col class="tf-vbs-c-was" /></colgroup>
      <thead><tr><th scope="col">Name</th><th scope="col">Value</th><th scope="col">Before</th></tr></thead>
      <tbody>
        {#if left.wrote.length > 0}
          <tr class="tf-vbs-g"><th colspan="3" scope="rowgroup">Changed here</th></tr>
          {#each left.wrote as { row, left: cell, writes, last, stands: stood } (row.key)}
            <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
            <tr class={{ "tf-vbs-local": row.local !== undefined }} onclick={(event) => pressed(event, row, last)}>
              <td class="tf-vbs-chg">{@render nameButton(row.name, lineOf(row))}</td>
              <td
                >{#if cell.kind === "set"}{@render held(cell.value, hrefOf, DRAWN, chip(last))}{#if cell.gone}{" "}<span class="tf-dim">then gone</span>{/if}{:else}<span class="tf-dim">gone</span>{/if}{#if stood !== undefined}{" "}<span class="tf-dim">then</span>{" "}{#if stood.value !== undefined}{@render held(stood.value, hrefOf, DRAWN, chip(stood.by.write))}{:else}<span class="tf-dim">gone</span>{/if}<span class="tf-dim">, since {labelOrPass(columns[stood.by.column]!)}</span>{/if}{#if writes > 1}{" "}<button
                    type="button"
                    class="tf-linkish tf-vbs-writes"
                    title="Open its writes">{counted(writes, "write", "writes", thousands)}</button
                  >{/if}</td
              >
              <td class="tf-dim">{#if cell.was !== undefined}was {@render wasHeld(cell.was, hrefOf, DRAWN, chip(last, true))}{:else}new{/if}</td>
            </tr>
          {/each}
        {/if}
        {@render kept("Its own", left.own)}
        {@render kept("Local", left.local)}
        {#if left.wrote.length === 0 && left.held === 0}<tr><td colspan="3" class="tf-dim">No name holds a value here.</td></tr>{/if}
      </tbody>
    </table>
  </div>
</div>

{#snippet kept(title: string, values: KeptValue[])}
  {#if values.length > 0}
    <tr class="tf-vbs-g"><th colspan="3" scope="rowgroup">{at < 0 ? title : `${title}, left alone`}</th></tr>
    {#each values as { row, value, by } (row.key)}
      <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
      <tr class={{ "tf-vbs-local": row.local !== undefined }} onclick={(event) => pressed(event, row, by?.write ?? BEFORE)}>
        <td>{@render nameButton(row.name, lineOf(row))}</td>
        <td>{@render held(value, hrefOf, DRAWN, chip(by?.write ?? BEFORE))}</td>
        <!-- What stood before the first column says so in the block's own words: *since start*, *since before entry 27*. -->
        <td class="tf-dim">{#if by !== undefined && by.column >= 0}since {labelOrPass(columns[by.column]!)}{:else if at >= 0}{sinceBefore(before)}{/if}</td>
      </tr>
    {/each}
  {/if}
{/snippet}
