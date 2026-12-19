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
  file is a chip with its `tag` after its words. A press on a change, or on a file's chip, opens the value dialog (#2973):
  the trace's changes are the writes, an entry that changed something their column (`timelineValues`), so a name lists
  every write of it and a message every name that holds it, as in a values by step block. A value's words can be marked
  with the pointer first; a press that marks nothing opens it.

  A long list draws the window first: its first entries, more than the window holds, in the frame it lands or a filter
  answers, and more under them on each frame after, so nothing in view moves. 500 entries with what each changed are 8,000
  elements, 200 ms of a press at once. A return to a place in the list draws it whole, so the reader stands there at once.
  An address that leads to an entry further down draws the window there first, with a few entries above it (#2868): all
  of them down to the middle of 500 took 518 ms of a press at CPU 6x. The ones above have their room kept (`roomOf`) and
  join on the frames after, then the ones below, and what is drawn stays where the reader sees it.

  `focus` (#2810) is the entry the address leads to, as a press on a step names it: drawn marked (`aria-current`, an ink
  outline, as a selection is) and brought to the top of the page where it is not wholly in view, before the frame paints.
  Only when the timeline lands or `focus` changes: a read of the watch that leaves it the same scrolls nothing (ADR-0067,
  nothing moves once drawn). Where the filter hides it, the filter goes back to *Everything*, so the press lands where it
  said; a filter pressed after that is the reader's and scrolls nothing.

  *Go to the last entry* (#2903) ends the bar's line where the filter keeps more than the first frame draws and the
  entries reach the end of the whole (`ends`): a long trace opens at its top, far from where its item stands or stopped.
  The press is the block's own. It draws the list whole and brings the last entry the filter keeps to the foot of the
  page, marks nothing, and asks nobody.
-->
<script lang="ts">
  import { flushSync, tick, untrack } from "svelte";
  import type { HeldValue, TimelineChip, TimelineEntry, ValueWrite } from "../../ipc/entity";
  import type { LooseReads } from "../render/TfLooseDraw.svelte";
  import type { ViewZone } from "../../time/zone";
  import { arrivalAt } from "../opener";
  import { scrollRestoring } from "../return-place";
  import { cut } from "./TfHeldValue.svelte";
  import TfValueDialog from "./TfValueDialog.svelte";
  import { changeWrite, entryClock, entryTitle, firstPart, holdInView, roomOf, shownEntries, shownLine, SHOWS, timelineValues, valueLine, wholeInView, wholeValue, type Part, type TimelineShow } from "./timeline";
  import type { DialogAsk } from "./value-dialog";
  import { nameAsk, rowPressed } from "./values-views";

  let {
    entries,
    total,
    focus,
    start,
    others = [],
    ends = true,
    item = "item",
    loose = null,
    hrefOf,
    zone = null,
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
    /** Whether the entries reach the end of the whole: an older window's last entry is not where the item stands (#2903). */
    ends?: boolean;
    /** The word of the item's kind, which the value dialog names its values by: *Set in the transfer*. */
    item?: string;
    /** How the page reads its loose files, which the value dialog draws a message by; `null` on a detail. */
    loose?: LooseReads | null;
    /** The address a chip opens, as its link's `href`; `null` where the view stands on no page, which draws it unlinked. */
    hrefOf: (chip: TimelineChip) => string | null;
    /** The zone the view says its times in (#3002), `null` for the reader's clock. */
    zone?: ViewZone;
    /**
     * In a panel (#2972): no bar, since the panel's foot says how many it shows; a rule between entries, and each entry's
     * label at the row's end.
     */
    panelled?: boolean;
  } = $props();

  /** What the value dialog is open on (#2973), `null` while it is shut; the trace's changes as a block's writes. */
  let dialog = $state.raw<DialogAsk | null>(null);
  const values = $derived(timelineValues(entries, start ?? 0));

  let show = $state<TimelineShow>("all");
  const shown = $derived(shownEntries(entries, show));
  /** How many entries the first frame draws, more than the window holds (an entry is 28 px high or more), and how many join on each frame after. */
  const FIRST_ENTRIES = Math.max(60, Math.ceil(window.innerHeight / 20));
  const FILL_ENTRIES = 60;
  /** How many entries fill the window. */
  const VIEW = Math.ceil(window.innerHeight / 28) + 1;
  const WHOLE: Part = { from: 0, to: Infinity };
  // A return is known as the address moves: an answer kept in memory draws in that frame (#3058), before the shell
  // begins to put the place back.
  let part = $state.raw<Part>(scrollRestoring() || arrivalAt(location.hash)?.returning === true ? WHOLE : { from: 0, to: FIRST_ENTRIES });
  const drawn = $derived(shown.slice(part.from, part.to));
  /** The room of the entries above the part drawn. */
  const above = $derived(roomOf(shown.slice(0, part.from).map((at) => entries[at]!)));
  /** The entry the address last led to, by its place in the whole, so a read that leaves it the same moves nothing. Not reactive. */
  let aimed: number | undefined;
  // That entry is in the part drawn from the frame that draws it: in the one around it where it is in none yet, and under
  // *Everything* where the filter hides it.
  $effect.pre(() => {
    const at = focus;
    const place = at === undefined ? undefined : (start ?? 0) + at;
    if (place === aimed) return;
    aimed = place;
    if (at === undefined) return;
    untrack(() => {
      if (!shown.includes(at)) show = "all";
      const n = shown.indexOf(at);
      if (n < part.from || n >= part.to) part = firstPart(n, shown.length, FIRST_ENTRIES, VIEW);
      else if (n + VIEW > part.to) part = { from: part.from, to: n + VIEW };
    });
    // After this flush draws the mark, before the frame paints.
    void tick().then(() => {
      if (place !== aimed) return;
      flushSync();
      const entry = list?.querySelector('li[aria-current="true"]');
      if (entry && !wholeInView(entry)) entry.scrollIntoView?.({ block: "start" });
    });
  });
  /** Draws `to` in place of the part drawn now: entries that join above leave the others where the reader sees them. */
  function grow(to: Part) {
    const putBack = part.from > 0 && list !== undefined && !scrollRestoring() ? holdInView(list) : null;
    flushSync(() => (part = to));
    putBack?.();
  }
  $effect(() => {
    const now = part;
    if (now === WHOLE) return;
    // Every entry is drawn, or a return began once the list had landed: one the watch brings from here on draws as it lands.
    const all = drawn.length === shown.length;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      if (all || scrollRestoring()) grow(WHOLE);
      else timer = setTimeout(() => grow(now.from > 0 ? { from: Math.max(0, now.from - FILL_ENTRIES), to: now.to } : { from: 0, to: now.to + FILL_ENTRIES }));
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  });
  function pick(mode: TimelineShow) {
    if (mode === show) return;
    show = mode;
    // Down to the entry the address leads to at least, where the reader may stand.
    part = { from: 0, to: (focus === undefined ? 0 : shown.indexOf(focus) + 1) + FIRST_ENTRIES };
  }
  /** Brings the last entry the filter keeps into view (#2903), the list drawn whole, so nothing is missing on the way back up. */
  function toLast() {
    flushSync(() => (part = WHOLE));
    const last = list?.lastElementChild;
    if (last && !wholeInView(last)) last.scrollIntoView?.({ block: "end" });
  }
  /** The way there: none while the whole list, unfiltered, is in the first frame, or ends short of the whole's end. */
  const far = $derived(ends && entries.length > FIRST_ENTRIES);
  const TO_LAST = "Go to the last entry";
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
    if (was === undefined || now === was) return;
    untrack(() => {
      putBack = list === undefined ? null : holdInView(list);
      // The part drawn stands by places that just moved.
      if (part.from > 0) part = WHOLE;
    });
  });
  $effect(() => {
    void first;
    putBack?.();
    putBack = null;
  });
</script>

{#snippet opened(chip: TimelineChip)}
  {@const href = hrefOf(chip)}
  {#if href !== null}<a class="tf-chip tf-info tf-tl-chip" {href}>{chip.label}</a>{:else}<span class="tf-chip tf-info tf-tl-chip">{chip.label}</span>{/if}
{/snippet}

<!-- `write`: the change it stands in, which a press on a file's chip opens the dialog at. -->
{#snippet held(value: HeldValue, was: boolean, write: ValueWrite)}
  {#if value.type === "file"}<button type="button" class="tf-chip tf-info tf-tl-chip" onclick={(event) => {
      event.stopPropagation();
      dialog = { kind: "file", file: value, write, fromBefore: was };
    }}>{value.opens.label}{#if value.tag !== undefined}{" "}<span class="tf-vbs-tag">{value.tag}</span>{/if}</button>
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
    <!-- Holds its room whether or not it says anything, and the way to the last entry's under a filter that has none, so a
         filter's press never wraps the line and moves nothing under it. -->
    <span class="tf-tl-count">{line ?? ""}{#each others as other, o (o)}{o === 0 ? " " : " · "}<a href={other.href}>{other.label}</a>{/each}{#if far && shown.length > FIRST_ENTRIES}{others.length > 0 ? " · " : " "}<button type="button" onclick={toLast}>{TO_LAST}</button
      >{:else if far}{" "}<span class="tf-wordroom" aria-hidden="true" data-words="{others.length > 0 ? '· ' : ''}{TO_LAST}"></span>{/if}</span>
  </div>{/if}
  {#if entries.length === 0}
    <p class="tf-item-meta">Nothing is recorded yet.</p>
  {:else if shown.length === 0}
    <p class="tf-item-meta">{show === "steps" ? "No entry starts a step." : "No entry is a problem."}</p>
  {:else}
    <ol class="tf-tl-list" bind:this={list}>
      {#if part.from > 0}<li aria-hidden="true" {@attach (node) => void (node.style.height = `${above}px`)}></li>{/if}
      {#each drawn as at (first + at)}
        {@const entry = entries[at]!}
        {@const when = entryClock(entry.at, zone)}
        <li class={["tf-tl-e", `tf-tl-${entry.tone}`, { "tf-tl-head": entry.heading === true }]} aria-current={at === focus ? "true" : undefined}>
          <span class="tf-tl-at"><time datetime={entry.at} title={entryTitle(entry.at, zone)}>{when.clock}<span class="tf-tl-ms">{when.ms}</span></time></span>
          <span class="tf-tl-dot" aria-hidden="true"></span>
          <span class="tf-tl-label">{entry.label}</span>
          <!-- A heading is one to a screen reader too, so the trace reads as steps with their detail under them. -->
          <svelte:element this={entry.heading === true ? "h3" : "span"} class="tf-tl-text"
            >{entry.text}{#each entry.chips ?? [] as chip, c (c)}{" "}{@render opened(chip)}{/each}</svelte:element
          >
          {#if entry.changes !== undefined && entry.changes.length > 0}
            <ul class="tf-tl-changes" aria-label="Changes">
              {#each entry.changes as change, c (c)}
                {@const write = changeWrite(change, first + at, entry.at)}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions: its name is a button, which the keys press -->
                <li class={["tf-tl-change", { "tf-tl-local": change.local !== undefined }]} onclick={(event) => {
                  if (rowPressed(event) !== null) dialog = nameAsk(change, write);
                }}>
                  <button type="button" class="tf-mono tf-tl-name" aria-haspopup="dialog" title={change.local === undefined ? change.name : `${change.name}, ${change.local}`}>{change.name}</button>
                  {#if change.before !== undefined}{@render held(change.before, true, write)}{" "}<span class="tf-tl-to">→</span>{:else}<span class="tf-tl-to">=</span>{/if}
                  {#if change.after !== undefined}{@render held(change.after, false, write)}{:else}<span class="tf-tl-none">gone</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
  {#if dialog !== null}
    {#key dialog}<TfValueDialog block={values} ask={dialog} {item} {loose} hrefOf={(opens) => hrefOf(opens)} {zone} onclose={() => (dialog = null)} />{/key}
  {/if}
</div>
