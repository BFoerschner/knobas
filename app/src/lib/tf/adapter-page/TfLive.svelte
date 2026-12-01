<!--
  The *Live* control (spec #2719, #2742, ADR-0067): where a page's *Refresh* stands, last in the page head's toolbar.
  It says the pace the shown page is read again at, and its ring empties as the next read comes. *Paused* after `L`,
  *On a press* where the pace reads only on `R`, *No answer* while the source is silent, the ring then counting down
  to the next try. A press reads now, as `R` does. The control is the shell's, never a block's: the adapter names a
  pace, never draws one.
-->
<script lang="ts">
  import { liveWords, type PageWatch } from "./watch.svelte";

  let { watch, source }: { watch: PageWatch; source: string } = $props();

  const words = $derived(liveWords(watch, source, watch.now));
</script>

<button type="button" class="tf-btn tf-live" class:tf-live-off={words.tone === "off"} class:tf-live-bad={words.tone === "bad"} title={words.title} onclick={() => watch.press()}>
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
  ><span class="tf-keepw" data-keep="Live 15 s" data-keep2="No answer"><span class="tf-live-w">{words.word}</span></span>
</button>
