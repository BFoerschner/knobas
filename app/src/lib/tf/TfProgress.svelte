<!--
  A wait known to be long, as a bar (#2980; the design system's Controls section, *A long wait's bar*): a 4 px track,
  the update box's (`.tf-upd-track`), and one line of how far under it. With `done` and `total` the fill is that share
  of the track and the line counts (*62,000 of 148,000 items*); with no `total` the track is indeterminate, a segment
  that walks along it, still where the reader asked for less motion.

  Never a `<progress>`: WKWebView drew one as a tall block. The fill's width is set through the element's style
  object, which the CSP allows (an inline `style` attribute it does not). `chrome.css` draws it, and the style gate
  refuses another stylesheet that sizes it.
-->
<script lang="ts">
  let {
    done = null,
    total = null,
    label,
    unit = "items",
    reading = null,
  }: {
    /** How much is done, or `null` before anything is counted. */
    done?: number | null;
    /** How much there is, or `null` when nobody knows: an indeterminate track. */
    total?: number | null;
    /** What the wait is, the bar's accessible name. */
    label: string;
    /** What is counted, after the numbers: *items*, *files*. */
    unit?: string;
    /** The line under the track in the caller's own words, in place of the count. */
    reading?: string | null;
  } = $props();

  const known = $derived(total !== null && total > 0 && done !== null);
  const share = $derived(known ? Math.min(1, Math.max(0, done! / total!)) : 0);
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

<div class="tf-prog">
  <div
    class="tf-prog-track"
    class:tf-prog-any={!known}
    role="progressbar"
    aria-label={label}
    aria-valuemin={known ? 0 : undefined}
    aria-valuemax={known ? total : undefined}
    aria-valuenow={known ? done : undefined}
  >
    {#if known}
      <i class="tf-prog-fill" {@attach filled(share)}></i>
    {:else}
      <i class="tf-prog-fill"></i>
    {/if}
  </div>
  {#if line}
    <p class="tf-prog-n">{line}</p>
  {/if}
</div>
