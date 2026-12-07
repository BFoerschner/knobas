<!--
  The *Timeline* block (spec #2784, #2794; CONTEXT.md *timeline*): what a source records of one item, entry by entry, as
  the mockup's trace draws it (`mockups/orchestra/`): the time with its milliseconds, a mark in the entry's tone, its label,
  its text and the chips that open an address. A heading starts a step and is drawn as one; an error is tinted and edged.

  Its *Everything / Steps / Problems* filter is the block's own (`timeline.ts`) and calls nobody. The entries are keyed by
  their place, so a read of the watch that adds entries draws them at the end and the drawn ones keep theirs. A timeline
  past the source's limit says it shows the first and how many there are.
-->
<script lang="ts">
  import type { TimelineChip, TimelineEntry } from "../../ipc/entity";
  import { entryClock, shownEntries, shownLine, SHOWS, type TimelineShow } from "./timeline";

  let {
    entries,
    total,
    hrefOf,
  }: {
    entries: TimelineEntry[];
    total: number | undefined;
    /** The address a chip opens, as its link's `href`; `null` where the view stands on no page, which draws it unlinked. */
    hrefOf: (chip: TimelineChip) => string | null;
  } = $props();

  let show = $state<TimelineShow>("all");
  const shown = $derived(shownEntries(entries, show));
  const line = $derived(shownLine(shown.length, entries.length, total));
</script>

<div class="tf-tl">
  <div class="tf-tl-bar">
    <div class="tf-seg" role="group" aria-label="Show">
      {#each SHOWS as [mode, words] (mode)}
        <button type="button" aria-pressed={show === mode} onclick={() => (show = mode)}>{words}</button>
      {/each}
    </div>
    <!-- Holds its room whether or not it says anything, so a press moves nothing under it. -->
    <span class="tf-tl-count">{line ?? ""}</span>
  </div>
  {#if entries.length === 0}
    <p class="tf-item-meta">Nothing is recorded yet.</p>
  {:else if shown.length === 0}
    <p class="tf-item-meta">{show === "steps" ? "No entry starts a step." : "No entry is a problem."}</p>
  {:else}
    <ol class="tf-tl-list">
      {#each shown as at (at)}
        {@const entry = entries[at]!}
        {@const when = entryClock(entry.at)}
        <li class={["tf-tl-e", `tf-tl-${entry.tone}`, { "tf-tl-head": entry.heading === true }]}>
          <span class="tf-tl-at"><time datetime={entry.at}>{when.clock}<span class="tf-tl-ms">{when.ms}</span></time></span>
          <span class="tf-tl-dot" aria-hidden="true"></span>
          <span class="tf-tl-label">{entry.label}</span>
          <!-- A heading is one to a screen reader too, so the trace reads as steps with their detail under them. -->
          <svelte:element this={entry.heading === true ? "h3" : "span"} class="tf-tl-text"
            >{entry.text}{#each entry.chips ?? [] as chip, c (c)}
              {@const href = hrefOf(chip)}
              {" "}{#if href !== null}<a class="tf-chip tf-info tf-tl-chip" {href}>{chip.label}</a>{:else}<span class="tf-chip tf-info tf-tl-chip">{chip.label}</span>{/if}
            {/each}</svelte:element
          >
        </li>
      {/each}
    </ol>
  {/if}
</div>
