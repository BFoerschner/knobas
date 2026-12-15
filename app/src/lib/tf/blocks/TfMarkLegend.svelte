<!--
  **What a model's marks say** (spec #2939, #2949; #2972): the legend under the picture of a process model, in the model's
  dialog and under its inline copy on a page (a picture that shares its file `key` with the view's dialog picture). The
  words are knobas': a number is a step it reached, a mark in the error's tone reported an error, `×n` ran n times. The
  inline legend names only what its marks show; the dialog's always says the number and `×n`, and the ring of the step
  the reader is on, which only the dialog draws.
-->
<script lang="ts">
  import type { PictureMark } from "../../ipc/entity";

  let { marks, dialog = false }: { marks: readonly PictureMark[]; dialog?: boolean } = $props();

  const counted = $derived(dialog || marks.some((mark) => mark.count !== undefined && mark.count !== null));
  const failed = $derived(marks.some((mark) => mark.tone === "err"));
</script>

<ul class="tf-model-legend" class:tf-model-legend-inline={!dialog} aria-label="What the marks say">
  <li><span class="tf-picture-badge">3</span> a step it reached, by its number</li>
  {#if failed}<li><span class="tf-picture-badge tf-err">4</span> reported an error</li>{/if}
  {#if counted}<li><span class="tf-picture-count">×n</span> ran n times</li>{/if}
  {#if dialog}<li><span class="tf-model-ringed" aria-hidden="true"></span> the step you are on, then the one you pick</li>{/if}
</ul>
