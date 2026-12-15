<!--
  The *Timeline* block (spec #2784, #2794; CONTEXT.md *timeline*): what a source records of one item, entry by entry, as
  the mockup's trace draws it (`mockups/orchestra/`): the time with its milliseconds, a mark in the entry's tone, its label,
  its text and the chips that open an address. A heading starts a step and is drawn as one; an error is tinted and edged.

  Its *Everything / Steps / Problems* filter is the block's own (`timeline.ts`) and calls nobody. The entries are keyed by
  their place, so a read of the watch that adds entries draws them at the end and the drawn ones keep theirs. A timeline
  past the source's limit says it shows the first and how many there are, or which ones where it names their `start`
  (#2861), with the links to the ones before and back to the newest. An entry's key is then its place in the whole, so a window that slides as a
  running trace grows keeps the entries drawn, and holds them where they stand under a reader who scrolled into them,
  whether entries leave above them or join there.

  What an entry changed (#2860) stands under it, a line each, in every filter that keeps the entry: the name, what it was
  and what it became, or *gone*. A local one's edge is dashed, and its name says on hover what it is local to. A text is drawn on one line and said whole on hover; a loose
  file is a chip that opens its address, as an entry's chips are.

  A long list draws the window first: its first entries, more than the window holds, in the frame it lands or a filter
  answers, and more under them on each frame after, so nothing in view moves. 500 entries with what each changed are 8,000
  elements, 200 ms of a press at once. A return to a place in the list draws it whole, so the reader stands there at once.

  `focus` (#2810) is the entry the address leads to, as a press on a step names it: drawn marked (`aria-current`, an ink
  outline, as a selection is) and brought to the top of the page where it is not wholly in view, before the frame paints.
  Only when the timeline lands or `focus` changes: a read of the watch that leaves it the same scrolls nothing (ADR-0067,
  nothing moves once drawn). Where the filter hides it, the filter goes back to *Everything*, so the press lands where it
  said; a filter pressed after that is the reader's and scrolls nothing.
-->
<script lang="ts">
  import { flushSync, tick, untrack } from "svelte";
  import type { HeldValue, TimelineChip, TimelineEntry } from "../../ipc/entity";
  import { scrollRestoring } from "../return-place";
  import { cut } from "./TfHeldValue.svelte";
  import { entryClock, holdInView, shownEntries, shownLine, SHOWS, valueLine, wholeInView, wholeValue, type TimelineShow } from "./timeline";

  let {
    entries,
    total,
    focus,
    start,
    others = [],
    hrefOf,
    panelled = false,
  }: {
    entries: TimelineEntry[];
    total: number | undefined;
    /** The place of the entry the address leads to, or none (#2810). */
    focus: number | undefined;
    /** The place in the whole of the first entry, where the timeline shows a window of a longer one (#2861). */
    start: number | undefined;
    /** The ways to the entries it does not show, the ones before and then the ones after: each its words and its address. */
    others?: { label: string; href: string }[];
    /** The address a chip opens, as its link's `href`; `null` where the view stands on no page, which draws it unlinked. */
    hrefOf: (chip: TimelineChip) => string | null;
    /**
     * In a panel (#2972): no bar, since the panel's foot says how many it shows; a rule between entries, and each entry's
     * label at the row's end.
     */
    panelled?: boolean;
  } = $props();

  let show = $state<TimelineShow>("all");
  const shown = $derived(shownEntries(entries, show));
  /** How many entries the first frame draws, more than the window holds (an entry is 28 px high or more), and how many join on each frame after. */
  const FIRST_ENTRIES = Math.max(60, Math.ceil(window.innerHeight / 20));
  const FILL_ENTRIES = 60;
  let fill = $state(scrollRestoring() ? Infinity : FIRST_ENTRIES);
  /** What is drawn now: to the entry the address leads to and a window past it at least, or it could not be scrolled to. */
  const drawn = $derived.by(() => {
    const least = focus === undefined ? 0 : shown.indexOf(focus) + 1 + FIRST_ENTRIES;
    return fill >= shown.length ? shown : shown.slice(0, Math.max(fill, least));
  });
  $effect(() => {
    if (fill === Infinity) return;
    // Every entry is drawn, or a return began once the list had landed: one the watch brings from here on draws as it lands.
    const all = drawn.length === shown.length;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      if (all || scrollRestoring()) fill = Infinity;
      else timer = setTimeout(() => (fill += FILL_ENTRIES));
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  });
  function pick(mode: TimelineShow) {
    if (mode === show) return;
    show = mode;
    fill = FIRST_ENTRIES;
  }
  const line = $derived(shownLine(shown.length, entries.length, total, start));
  /** The place in the whole of the first entry. */
  const first = $derived(start ?? 0);

  let list = $state<HTMLOListElement>();
  /** Where the entries began when last drawn, and what puts the reader's place back once they are drawn anew. Not reactive. */
  let drawnFrom: number | undefined;
  let putBack: (() => void) | null = null;
  $effect.pre(() => {
    const [was, now] = [drawnFrom, first];
    drawnFrom = now;
    if (was !== undefined && now !== was) putBack = untrack(() => (list === undefined ? null : holdInView(list)));
  });
  $effect(() => {
    void first;
    putBack?.();
    putBack = null;
  });
  /** The focus last brought into view, by its place in the whole, so a read that leaves it the same scrolls nothing. Not reactive. */
  let landed: number | undefined;
  $effect(() => {
    const at = focus;
    const place = at === undefined ? undefined : first + at;
    if (place === landed) return;
    landed = place;
    if (at === undefined) return;
    untrack(() => {
      if (!shownEntries(entries, show).includes(at)) show = "all";
    });
    // After this flush draws the mark (and the entries *Everything* brings back), before the frame paints.
    void tick().then(() => {
      if (place !== landed) return;
      flushSync();
      const entry = list?.querySelector('li[aria-current="true"]');
      if (entry && !wholeInView(entry)) entry.scrollIntoView?.({ block: "start" });
    });
  });
</script>

{#snippet opened(chip: TimelineChip)}
  {@const href = hrefOf(chip)}
  {#if href !== null}<a class="tf-chip tf-info tf-tl-chip" {href}>{chip.label}</a>{:else}<span class="tf-chip tf-info tf-tl-chip">{chip.label}</span>{/if}
{/snippet}

{#snippet held(value: HeldValue, was: boolean)}
  {#if value.type === "file"}{@render opened(value.opens)}
  {:else if value.text === ""}<span class="tf-tl-none">empty</span>
  {:else}<span class={["tf-mono tf-tl-value", { "tf-tl-was": was }]} title={wholeValue(value)}>{valueLine(value)}</span>{@render cut(value)}{/if}
{/snippet}

<div class={["tf-tl", { "tf-tl-panelled": panelled }]}>
  {#if !panelled}<div class="tf-tl-bar">
    <div class="tf-seg" role="group" aria-label="Show">
      {#each SHOWS as [mode, words] (mode)}
        <button type="button" aria-pressed={show === mode} onclick={() => pick(mode)}>{words}</button>
      {/each}
    </div>
    <!-- Holds its room whether or not it says anything, so a press moves nothing under it. -->
    <span class="tf-tl-count">{line ?? ""}{#each others as other, o (o)}{o === 0 ? " " : " · "}<a href={other.href}>{other.label}</a>{/each}</span>
  </div>{/if}
  {#if entries.length === 0}
    <p class="tf-item-meta">Nothing is recorded yet.</p>
  {:else if shown.length === 0}
    <p class="tf-item-meta">{show === "steps" ? "No entry starts a step." : "No entry is a problem."}</p>
  {:else}
    <ol class="tf-tl-list" bind:this={list}>
      {#each drawn as at (first + at)}
        {@const entry = entries[at]!}
        {@const when = entryClock(entry.at)}
        <li class={["tf-tl-e", `tf-tl-${entry.tone}`, { "tf-tl-head": entry.heading === true }]} aria-current={at === focus ? "true" : undefined}>
          <span class="tf-tl-at"><time datetime={entry.at}>{when.clock}<span class="tf-tl-ms">{when.ms}</span></time></span>
          <span class="tf-tl-dot" aria-hidden="true"></span>
          <span class="tf-tl-label">{entry.label}</span>
          <!-- A heading is one to a screen reader too, so the trace reads as steps with their detail under them. -->
          <svelte:element this={entry.heading === true ? "h3" : "span"} class="tf-tl-text"
            >{entry.text}{#each entry.chips ?? [] as chip, c (c)}{" "}{@render opened(chip)}{/each}</svelte:element
          >
          {#if entry.changes !== undefined && entry.changes.length > 0}
            <ul class="tf-tl-changes" aria-label="Changes">
              {#each entry.changes as change, c (c)}
                <li class={["tf-tl-change", { "tf-tl-local": change.local !== undefined }]}>
                  <span class="tf-mono tf-tl-name" title={change.local === undefined ? change.name : `${change.name}, ${change.local}`}>{change.name}</span>
                  {#if change.before !== undefined}{@render held(change.before, true)}{" "}<span class="tf-tl-to">→</span>{:else}<span class="tf-tl-to">=</span>{/if}
                  {#if change.after !== undefined}{@render held(change.after, false)}{:else}<span class="tf-tl-none">gone</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</div>
