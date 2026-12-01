<!--
  The *Live* control (spec #2719, #2742, #2743, ADR-0067): where a page's *Refresh* stands, last in the page head's
  toolbar. It says the pace the shown page is read again at, and its ring empties as the next read comes. *Paused*
  after `L`, *On a press* where the pace reads only on `R`, *No answer* while the source is silent, the ring then
  counting down to the next try.

  Its menu is the reader's say over what the server bears: the paces, the source's default marked, the choice kept per
  source (`paces.svelte.ts`); *Paused* with its key; that this is not the sync and when the source last synced; *Read
  now* and *Sync now*. A view that names a pace of its own wins while it is shown, and the control and the menu say so.
  The control is the shell's, never a block's: the adapter names a pace, never draws one.
-->
<script lang="ts">
  import type { Pace } from "../../ipc/entity";
  import { ipcErrorMessage } from "../../ipc";
  import { syncStatus } from "../../ipc/sources";
  import { push } from "../../shell/toasts.svelte";
  import { ago } from "../../shell/time";
  import TfMenu from "../TfMenu.svelte";
  import { sourceSyncs } from "../role-sync.svelte";
  import { choosePace } from "./paces.svelte";
  import { IN_FLIGHT_MOST, liveWords, PACE_LABEL, PACE_MS, PACES, paceWords, type PageWatch } from "./watch.svelte";

  let {
    watch,
    source,
    sourceId,
    fallback,
    choice,
    own,
  }: {
    watch: PageWatch;
    /** The source's name. */
    source: string;
    sourceId: string;
    /** The source's default pace, the descriptor's. */
    fallback: Pace;
    /** The reader's choice for the source; `null` for none. */
    choice: Pace | null;
    /** The view's own pace, while it names one. */
    own: Pace | null;
  } = $props();

  const words = $derived(liveWords(watch, source, watch.now, own !== null));
  /** What the menu marks: the reader's choice for the source, else its default. */
  const picked = $derived(choice ?? fallback);

  let open = $state(false);
  let opener: HTMLButtonElement | null = $state(null);
  /** When the source last synced, read as the menu opens: `undefined` until it answers. */
  let synced = $state<string | null | undefined>(undefined);
  $effect(() => {
    if (!open) return;
    let live = true;
    synced = undefined;
    syncStatus().then(
      (rows) => {
        if (live) synced = rows.find((row) => row.source_id === sourceId)?.last_finished_at ?? null;
      },
      () => {
        if (live) synced = null;
      },
    );
    return () => (live = false);
  });
  const lastSynced = $derived(synced === undefined ? "" : synced === null ? `${source} has not synced yet.` : `${source} last synced ${ago(synced)}.`);

  function pick(pace: Pace) {
    open = false;
    if (watch.paused) watch.toggle();
    // A failed save puts back the pace stored, which the control then shows, and says so (#2770).
    choosePace(sourceId, pace === fallback ? null : pace).catch((cause: unknown) => push({ text: `Could not save ${source}: ${ipcErrorMessage(cause)}`, tone: "err" }));
  }
  function pause() {
    open = false;
    watch.toggle();
  }
  function readNow() {
    open = false;
    watch.press();
  }
  function syncNow() {
    open = false;
    void sourceSyncs.of(sourceId).start(source);
  }
</script>

<span class="tf-live-at">
  <button
    bind:this={opener}
    type="button"
    class="tf-btn tf-live"
    class:tf-live-off={words.tone === "off"}
    class:tf-live-bad={words.tone === "bad"}
    title={words.title}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={() => (open = !open)}
  >
    <svg class="tf-live-ring" viewBox="0 0 16 16" aria-hidden="true"
      ><circle class="tf-live-track" cx="8" cy="8" r="6" /><circle
        class="tf-live-left"
        cx="8"
        cy="8"
        r="6"
        pathLength="100"
        stroke-dasharray="100"
        stroke-dashoffset={Math.round(100 * (1 - words.left))}
        transform="rotate(-90 8 8)"
      /></svg
    ><!-- The room of its widest words, so a word that changes by itself (a follow ending at 1 min, No answer) moves nothing beside it. --><span
      class="tf-keepw"
      data-keep="Live 15s"
      data-keep2="No answer"><span class="tf-keepw" data-keep="Live 1m" data-keep2="On a press"><span class="tf-live-w">{words.word}</span></span></span
    ><svg
      class="tf-caret"
      width="12"
      height="12"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      stroke-width="1.8"
      aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg
    >
  </button>
  <TfMenu bind:open {opener} label="Live" className="tf-rsw-m tf-live-m" focusOn="button.tf-on">
    <div class="tf-rsw-mh">While this page is shown, read it</div>
    {#each PACES as pace (pace)}
      {@const on = !watch.paused && pace === picked}
      <button type="button" role="menuitemradio" aria-checked={on} class:tf-on={on} onclick={() => pick(pace)}
        ><span class="tf-rsw-tick" aria-hidden="true">{on ? "✓" : ""}</span><span>{PACE_LABEL[pace]}</span
        >{#if pace === fallback}{" "}<span class="tf-rsw-tag">Default for {source}</span>{/if}</button
      >
    {/each}
    <button type="button" role="menuitemcheckbox" aria-checked={watch.paused} class:tf-on={watch.paused} onclick={pause}
      ><span class="tf-rsw-tick" aria-hidden="true">{watch.paused ? "✓" : ""}</span><span>Paused</span><span class="tf-rsw-kb"><kbd>L</kbd></span></button
    >
    {#if own !== null}
      {@const every = PACE_MS[own]}
      <div class="tf-live-note">
        This view {every === null ? "is read only when you press R" : `is read every ${paceWords(every)}`} of its own while it is shown. Your
        choice holds on the rest of the page.
      </div>
    {/if}
    <hr />
    <div class="tf-live-note">
      <p><b>This is not the sync.</b> {lastSynced} The sync brings what search, links and the counts need.</p>
      <p>A live read asks {source} for this page only, at most {IN_FLIGHT_MOST} requests at once, and stops when you leave.</p>
    </div>
    <button type="button" role="menuitem" onclick={readNow}
      ><span class="tf-rsw-tick" aria-hidden="true"></span><span>Read now</span><span class="tf-rsw-kb"><kbd>R</kbd></span></button
    >
    <button type="button" role="menuitem" onclick={syncNow}><span class="tf-rsw-tick" aria-hidden="true"></span><span>Sync {source} now</span></button>
  </TfMenu>
</span>
