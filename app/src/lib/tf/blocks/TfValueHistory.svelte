<!--
  The history of one name of a *values by step* block (spec #2857, #2864), beside the view it was opened from
  (`TfValuesByStep.svelte`): every write of it in the order they happened, each with its column, its time, what the name
  held and what it holds since, after what stood before the first column. The write it was opened at is marked and
  brought into view.

  A text is drawn to its first characters, and whole on a press, where the other views cut it. A file is the chip that
  opens its address. A read adds its writes at the end; one whose window slid on drops some at the start, and the ones in
  view stay where they are.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { HeldValue, PageLink, ValueColumn } from "../../ipc/entity";
  import { held, wasHeld } from "./TfHeldValue.svelte";
  import { entryClock } from "./timeline";
  import { columnWords } from "./values-by-step";
  import { BEFORE, type Change } from "./values-views";

  let {
    name,
    local,
    start,
    writes,
    at,
    columns,
    before,
    hrefOf,
    onclose,
  }: {
    name: string;
    /** The line of a local name. */
    local: string | undefined;
    /** What stood before the first column and no write of the block's says; `undefined` for nothing. */
    start: HeldValue | undefined;
    writes: readonly Change[];
    /** The key of the write it was opened at, {@link BEFORE} for what stood before the first column; `null` for none. */
    at: string | null;
    columns: ValueColumn[];
    before: string | undefined;
    hrefOf: (opens: PageLink) => string | null;
    onclose: () => void;
  } = $props();

  /** The most characters of a value drawn before the reader asks for all of it. */
  const MOST = 400;
  /** The writes whose values the reader asked for whole, by key. */
  let whole = $state.raw<ReadonlySet<string>>(new Set());
  function unfold(key: string) {
    const next = new Set(whole);
    if (!next.delete(key)) next.add(key);
    whole = next;
  }
  const long = (value: HeldValue | undefined) => value?.type === "text" && value.text.length > MOST;

  let panel = $state<HTMLElement>();
  // A narrow window's history stands at the view's top and not beside what was pressed. Guarded: jsdom has no `scrollIntoView`.
  $effect(() => {
    if (panel !== undefined && getComputedStyle(panel).position === "static") panel.scrollIntoView?.({ block: "nearest" });
  });

  let list = $state<HTMLElement>();
  // As it opens, and as a press on another value moves the mark. A read moves none.
  $effect(() => {
    void at;
    const box = list;
    const marked = box?.querySelector<HTMLElement>('[aria-current="true"]');
    if (box === undefined || !marked) return;
    const end = marked.offsetTop + marked.offsetHeight - box.clientHeight;
    if (end > box.scrollTop) box.scrollTop = end;
    else if (marked.offsetTop < box.scrollTop) box.scrollTop = marked.offsetTop;
  });
  // Writes that went at the start took their height with them: the first one in view that is left is put back where it stood.
  let inView: { row: HTMLElement; under: number }[] = [];
  $effect.pre(() => {
    void writes;
    const box = untrack(() => list);
    if (!box || box.scrollTop === 0) return;
    const [from, to] = [box.scrollTop, box.scrollTop + box.clientHeight];
    inView = ([...box.children] as HTMLElement[])
      .filter((row) => row.offsetTop + row.offsetHeight > from && row.offsetTop < to)
      .map((row) => ({ row, under: row.offsetTop - from }));
  });
  $effect(() => {
    void writes;
    const [box, was] = [untrack(() => list), inView.find(({ row }) => row.isConnected)];
    inView = [];
    if (box && was !== undefined && was.row.offsetTop - box.scrollTop !== was.under) box.scrollTop = Math.max(0, was.row.offsetTop - was.under);
  });
</script>

<div class="tf-vbs-hist" role="region" aria-label="History of {name}" bind:this={panel}>
  <header class="tf-vbs-hhead">
    <div>
      <h3 class="tf-mono">{name}</h3>
      <span class="tf-vbs-said">{local ?? "its own"}{writes.length === 0 ? "" : writes.length === 1 ? ", written once" : `, written ${writes.length} times`}</span>
    </div>
    <button type="button" class="tf-btn tf-sm tf-ghost" aria-label="Close the history" title="Close (Esc)" onclick={onclose}>Close</button>
  </header>
  {#if start === undefined && writes.length === 0}
    <p class="tf-vbs-none">Nothing of it is in the entries this block covers.</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex: a scroller takes focus so the arrows scroll it (arrival focus, design system Dialogs) -->
    <ol class={{ "tf-vbs-local": local !== undefined }} tabindex="0" bind:this={list}>
      {#if start !== undefined}
        <li aria-current={at === BEFORE ? "true" : undefined}><b>{columnWords({ columns, before }, -1)}</b>{@render value(BEFORE, undefined, start)}</li>
      {/if}
      {#each writes as { key, column, write } (key)}
        {@const when = entryClock(write.at)}
        <li aria-current={key === at ? "true" : undefined}
          ><b>{columnWords({ columns, before }, column)}</b><time class="tf-num" datetime={write.at}>{when.clock}<span class="tf-vbs-ms">{when.ms}</span></time>{@render value(key, write.before, write.after)}</li
        >
      {/each}
    </ol>
  {/if}
</div>

{#snippet value(key: string, was: HeldValue | undefined, now: HeldValue | undefined)}
  {@const most = whole.has(key) ? Infinity : MOST}
  <div class={{ "tf-vbs-whole": whole.has(key) }}
    >{#if was !== undefined}<span class="tf-dim">{@render wasHeld(was, hrefOf, most)} →</span>{" "}{/if}{#if now !== undefined}{@render held(now, hrefOf, most)}{:else}<span class="tf-dim">gone</span>{/if}{#if whole.has(key) && [was, now].some((one) => one?.type === "text" && one.cut === true)}{" "}<span class="tf-dim">The source cut it.</span>{/if}{#if long(was) || long(now)}{" "}<button type="button" class="tf-linkish" onclick={() => unfold(key)}>{whole.has(key) ? "Show less" : "Show all"}</button>{/if}</div
  >
{/snippet}
