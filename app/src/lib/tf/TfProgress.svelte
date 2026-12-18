<!--
  A wait known to be long, as a bar (#2980, #3004; the design system's Controls section, *A long wait's bar*): a 4 px
  track and one line of how far under it. With `done` and `total` the fill is that share of the track and the line
  counts (*62,000 of 148,000 items*); with no `total` the track is indeterminate, a segment that walks along it, still
  where the reader asked for less motion.

  It draws nothing until the wait has run `WAIT_MS`, so a quick read flashes no bar. `since` is when the wait began,
  where that was before this place opened; `long` is a wait knobas knows is long, which draws at once. The room it takes
  is its place's to hold: nothing already drawn may move when it comes or goes. `row` is the track alone, for a row or a
  line with no room for words. `arrow` ends the track in an arrowhead, the update box's: there is somewhere to go. With no
  `label` nothing is measured now, and the track stands empty.

  Never a `<progress>`: WKWebView drew one as a tall block. The fill's width is set through the element's style
  object, which the CSP allows (an inline `style` attribute it does not). `chrome.css` draws it, and the style gate
  refuses another stylesheet that sizes it.
-->
<script module lang="ts">
  /** How long a wait runs before its bar draws, in ms, unless its caller says it is long (#3004). */
  export const WAIT_MS = 400;
</script>

<script lang="ts">
  import { untrack } from "svelte";

  let {
    done = null,
    total = null,
    label,
    unit = "items",
    reading = null,
    long = false,
    since = null,
    row = false,
    arrow = false,
  }: {
    /** How much is done, or `null` before anything is counted. */
    done?: number | null;
    /** How much there is, or `null` when nobody knows: an indeterminate track. */
    total?: number | null;
    /** What the wait is, the bar's accessible name; `null` while nothing is measured, for a track that stands all the time. */
    label: string | null;
    /** What is counted, after the numbers: *items*, *files*. */
    unit?: string;
    /** The line under the track in the caller's own words, in place of the count. */
    reading?: string | null;
    /** The wait is known to be long: the bar draws at once. */
    long?: boolean;
    /** When the wait began (`performance.now()`); as this place opened when left out. */
    since?: number | null;
    /** The track alone, with no line under it. */
    row?: boolean;
    /** An arrowhead at the track's end, whole once the track is. */
    arrow?: boolean;
  } = $props();

  const left = untrack(() => (since === null ? WAIT_MS : WAIT_MS - (performance.now() - since)));
  /** Whether the wait has run long enough to say so. */
  let waited = $state(left <= 0);
  $effect(() => {
    if (left <= 0) return;
    const timer = setTimeout(() => (waited = true), left);
    return () => clearTimeout(timer);
  });

  const known = $derived(total !== null && total > 0 && done !== null);
  const share = $derived(known ? Math.min(1, Math.max(0, done! / total!)) : 0);
  /** Counted by nobody, and going: the segment walks. */
  const walks = $derived(!known && label !== null);
  const line = $derived(
    reading ??
      (known
        ? `${done!.toLocaleString("en")} of ${total!.toLocaleString("en")} ${unit}`
        : done !== null
          ? `${done.toLocaleString("en")} ${unit}`
          : ""),
  );

  function filled(part: number) {
    return (node: HTMLElement) => {
      node.style.width = `${Math.round(part * 1000) / 10}%`;
    };
  }
</script>

{#if long || waited}
  <div class="tf-prog" class:tf-prog-row={row}>
    <div
      class="tf-prog-track"
      class:tf-prog-any={walks}
      class:tf-prog-go={arrow}
      class:tf-prog-whole={arrow && share === 1}
      role={label === null ? undefined : "progressbar"}
      aria-label={label}
      aria-valuemin={known && label !== null ? 0 : undefined}
      aria-valuemax={known && label !== null ? total : undefined}
      aria-valuenow={known && label !== null ? done : undefined}
    >
      {#if walks}
        <i class="tf-prog-fill"></i>
      {:else}
        <i class="tf-prog-fill" {@attach filled(share)}></i>
      {/if}
    </div>
    {#if line && !row}
      <p class="tf-prog-n">{line}</p>
    {/if}
  </div>
{/if}
