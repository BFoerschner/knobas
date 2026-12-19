<!--
  *Mark all as read*, the filter bar's last control (#2575): an icon, two ticks, its words its name and tip, so the bar
  keeps one line at every width. Builds' (`TfReadAll`) and an adapter page's (#3020). Held while it can't act:
  `aria-disabled`, so focus stays on it and nothing moves, and its tip says why.
-->
<script lang="ts">
  let { mark, said }: { mark: (() => void) | null; said: string } = $props();
</script>

<button type="button" class="tf-iconbtn tf-sm tf-readall" aria-label="Mark all as read" aria-disabled={mark === null ? "true" : undefined} title={said} onclick={() => mark?.()}
  ><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
    ><path d="M1.5 8.5l3 3 6-7M7.5 11.5l1 0.5 6-7.5" /></svg
  ></button
>
