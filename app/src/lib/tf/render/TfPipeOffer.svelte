<!--
  **The viewer's offer** (#2265, #2841): the one line above a file whose bytes look wrapped (gzip, zstd, base64) or not
  UTF-8, with the step that would read them and *Not now*. Nothing is applied until the step is pressed. The Code page
  draws it over a repository's file, and a loose file's viewer over its bytes (`suggestion` in `render/pipeline.ts`
  says which step).
-->
<script lang="ts">
  import { stepName, type Suggestion } from "../../render/pipeline";

  let {
    offer,
    onapply,
    onnotnow,
    face = $bindable(null),
  }: {
    offer: Suggestion;
    /** The step pressed: the caller puts it on the file's pipeline. */
    onapply: () => void;
    /** *Not now*: the caller puts the offer away. */
    onnotnow: () => void;
    /** The step's button, where focus goes back to when the bar it opens is closed. */
    face?: HTMLButtonElement | null;
  } = $props();

  const said = $derived(offer.kind === "windows-1252" ? "These bytes are not UTF-8." : `These bytes look ${offer.kind}.`);
  const press = $derived(offer.kind === "windows-1252" ? "Read as Windows-1252" : `Unwrap with ${stepName(offer.step)}`);
</script>

<div class="tf-suggest" role="status">
  <b>{said}</b>
  <span>Nothing has been applied; you see the file as it is.</span>
  <span class="tf-trail">
    <button type="button" class="tf-btn tf-sm tf-primary" bind:this={face} onclick={onapply}>{press}</button>
    <button type="button" class="tf-btn tf-sm tf-ghost" onclick={onnotnow}>Not now</button>
  </span>
</div>
