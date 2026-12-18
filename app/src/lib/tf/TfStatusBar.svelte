<!--
  The ticket-first status bar (#809, R-1.5): *Sources*, each source's sync age,
  a credential the reader has to fix in err tone with *Re-enter password* (or
  *token*, the source's noun: #1405), and
  the write queue's count, which opens the queue. The count names the writes
  that need a decision too (#1409), *1 queued write · 3 need you*: a held or
  refused write never moves on its own, and the bar is the one lasting way
  into the queue.

  It never scrolls and never draws past its right edge (#1410). The healthy
  readings share one run that shrinks first: two are named, more are one rollup
  (`healthyRollup`), and its title carries every reading's words, though a run
  in flight keeps its place so the bar and the Sources rows agree. A failed
  credential gives up its words next, never its *Re-enter password*, and the
  queue control never shrinks.

  A source a shown adapter page found silent (#2744) is named after the
  healthy run, in warn tone, while its page keeps its last answer under the
  held line: *Harbour yard does not answer*. While writes wait for a source that
  does not answer, the queue control says so by name (#2748, `waitingWords`):
  *1 write waits for Harbour yard*.

  While a source syncs, one bar under *Sources* says how far (#3004): the sum of the walks of every source read as
  syncing. It stands in the bar's bottom padding, over nothing, so nothing moves when it comes or goes. Nor do the readings
  beside the healthy line: while a sync goes the line says so in the room of the words it has without one (`settled`),
  which stay in it unseen.

  Drawn from what the shell hands it; the readings are `status.ts`'s.
-->
<script lang="ts">
  import { keyHint } from "../shell/platform";
  import { healthyRollup, queueLabel, type SourceReading } from "./status";
  import { percent, zoom as windowZoom, type Zoom } from "./zoom.svelte";
  import { clip as clipNow } from "./passwords/clip.svelte";
  import { clipboardClear } from "../ipc/passwords";
  import TfPwComb from "./passwords/TfPwComb.svelte";
  import TfRunChip from "./oneoff/TfRunChip.svelte";
  import TfProgress from "./TfProgress.svelte";
  import { syncRuns, walkOfAll, type SyncRuns } from "./sync-runs.svelte";
  import type { ClipState } from "../ipc/passwords";

  let {
    readings,
    settled = readings,
    pending,
    decisions,
    onqueue,
    zoom = windowZoom,
    clip = clipNow,
    onclearclip = () => void clipboardClear().catch(() => {}),
    silent = [],
    waits = null,
    syncs = syncRuns,
  }: {
    readings: SourceReading[];
    /** The same sources as they read with no run going, whose words keep the healthy line's width during one. */
    settled?: SourceReading[];
    /** Writes still waiting to be sent. */
    pending: number;
    /** Held and refused writes, which wait on the reader (`decisionsIn`). */
    decisions: number;
    onqueue: () => void;
    /** The window's zoom (`zoom.svelte.ts`): while it is not 100 % the bar ends in it, and a press puts it back. */
    zoom?: Pick<Zoom, "level" | "reset">;
    /** What the clipboard holds for knobas (ADR-0056): a secret it put there, until it clears. */
    clip?: () => ClipState;
    onclearclip?: () => void;
    /** The names of the sources a shown page's watch found silent (`adapter-page/watch.svelte.ts`). */
    silent?: readonly string[];
    /** How many writes wait for a source that does not answer, and for which (`waitingWords`, #2748); `null` for none. */
    waits?: string | null;
    /** The syncs under way, read once for the window. */
    syncs?: Pick<SyncRuns, "of">;
  } = $props();
  const held = $derived(clip());
  const clipUntil = $derived(held.until ? Date.parse(held.until) : 0);

  const label = $derived(queueLabel(pending, decisions));
  const healthy = $derived(readings.filter((reading) => reading.fix === null));
  const failed = $derived(readings.filter((reading) => reading.fix !== null));
  const syncing = $derived(healthy.some((reading) => reading.tone === "info"));
  /** The runs of the sources the line reads as syncing, and how far they are together. */
  const going = $derived(healthy.filter((reading) => reading.tone === "info").flatMap((reading) => syncs.of(reading.id) ?? []));
  const walk = $derived(walkOfAll(going));
</script>

{#snippet line(list: SourceReading[])}
  {@const rollup = healthyRollup(list)}
  {#if rollup !== null}<span class={`tf-read tf-${rollup.tone}`}>{rollup.text}</span>{#if rollup.rest !== null}<span>, {rollup.rest}</span>{/if}
  {:else}{#each list as reading (reading.id)}<span class={`tf-read tf-${reading.tone}`}>{reading.text}</span>{/each}{/if}
{/snippet}

<footer class="tf-status">
  <a class="tf-sources" href="#/settings">Sources</a>
  {#if going.length > 0}
    <TfProgress {...walk} label={going.length === 1 ? "Syncing 1 source" : `Syncing ${going.length} sources`} row long={going.some((run) => run.first)} since={Math.min(...going.map((run) => run.since))} />
  {/if}
  {#if healthy.length > 0}
    <span class="tf-healthy" class:tf-syncing={syncing} title={healthy.map((reading) => reading.text).join(" · ")}>
      {#if syncing}
        {@render line(settled.filter((reading) => reading.fix === null))}
        <span class="tf-now">{@render line(healthy)}</span>
      {:else}
        {@render line(healthy)}
      {/if}
    </span>
  {/if}
  {#each silent as name (name)}
    <span class="tf-read tf-warn tf-silent" title="A live read of {name} found no answer. The page keeps what it last read.">{name} does not answer</span>
  {/each}
  {#each failed as reading (reading.id)}
    <span class="tf-bad">
      <span class="tf-bad-t" title={reading.text}>{reading.text}</span>
      <!-- It opens the credential's dialog, so it says there is more to come. -->
      <a href="#/settings/source/{encodeURIComponent(reading.id)}/reenter">{reading.fix}…</a>
    </span>
  {/each}
  {#if held.what !== null && clipUntil > 0}
    <!-- A secret on the clipboard and how long it stays (ADR-0056): before the queue control, never pushing it off. -->
    <span class="tf-pw-clip" role="status">
      <span class="tf-pw-what">Clipboard: <b>{held.what}</b></span>
      <TfPwComb until={clipUntil} size="sm" label={["", ""]} />
      <button type="button" class="tf-linkish" onclick={onclearclip}>Clear now</button>
    </span>
  {/if}
  <TfRunChip />
  <span class="tf-queue">

    {#if pending > 0 || decisions > 0}
      <button class="tf-queued" title="Writes knobas still owes a source. Open to see what is queued." onclick={onqueue}>
        {waits ?? label.queued}{#if label.decide !== null}{" · "}<span class="tf-need">{label.decide}</span>{/if}
      </button>
    {:else}
      {label.queued}
    {/if}
  </span>
  {#if zoom.level !== 1}
    <button class="tf-zoomed" title={keyHint("Back to 100 % (⌘0)")} onclick={() => zoom.reset()}>Zoom {percent(zoom.level)}</button>
  {/if}
</footer>
