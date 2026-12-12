<!--
  *Discard your changes?* (spec #2870, #2873): asked before the address changes while something on the page holds
  unsaved input (`leave-guard.svelte.ts`). *Stay* comes first, as a dialog's *Cancel* does, and so do `Esc` and the ×;
  *Discard* drops the input and goes on. Arrival focus is on the ×, by the dialog's own rule, so `Enter` discards nothing.
-->
<script lang="ts">
  import { layers as sharedLayers, type Layers } from "./layers.svelte";
  import { discard, leaving, stay } from "./leave-guard.svelte";
  import TfDialog from "./settings/TfDialog.svelte";

  let { layers = sharedLayers }: { layers?: Layers } = $props();
</script>

{#if leaving.asking !== null}
  <TfDialog title="Discard your changes?" onclose={stay} {layers}>
    {#snippet body()}
      <p>What you changed on this page is not saved. Discarding it drops it and goes on.</p>
    {/snippet}
    {#snippet footer()}
      <button type="button" class="tf-btn tf-ghost" onclick={stay}>Stay</button>
      <button type="button" class="tf-btn tf-primary tf-danger" onclick={discard}>Discard</button>
    {/snippet}
  </TfDialog>
{/if}
