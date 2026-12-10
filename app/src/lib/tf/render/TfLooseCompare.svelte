<!--
  **Compare with before** on a loose file (spec #2838, #2848): what the chain in the bar gave for the loose file and for
  the one it follows, compared (`loose-compare.ts`). Two XML or two JSON sides open on *Rendered*, the app's comparison
  by element (`TfDocDiff`), with *Lines* beside it; anything else is drawn by line (`TfDiffView`, as *Commit change…*
  draws an edit). A side whose read or chain failed is named with its reason in place of the diff.
-->
<script lang="ts">
  import TfDiffView from "../diff/TfDiffView.svelte";
  import TfDocDiff from "./doc/TfDocDiff.svelte";
  import { compareSides, type CompareSide } from "./loose-compare";

  let {
    path,
    before,
    after,
  }: {
    /** The loose file's path: the diff's file. */
    path: string;
    /** The loose file it follows, and itself. */
    before: CompareSide;
    after: CompareSide;
  } = $props();

  const compared = $derived(compareSides(path, before, after));
  /** *Rendered* or *Lines*, where both sides compare by element. */
  let lines = $state(false);
</script>

<div class="tf-lcmp">
  {#if compared.kind === "waiting"}
    <p class="tf-empty tf-dim tf-fpad" role="status">Reading both versions…</p>
  {:else if compared.kind === "failed"}
    <div class="tf-banner tf-err" role="alert">
      <div><b>Could not compare the two versions.</b></div>
      {#if compared.before !== null}<div>The version before: {compared.before}.</div>{/if}
      {#if compared.after !== null}<div>This version: {compared.after}.</div>{/if}
    </div>
  {:else}
    {#if compared.as !== null}
      <div class="tf-fpad">
        <span class="tf-seg" role="group" aria-label="Compare as">
          <button type="button" aria-pressed={!lines} onclick={() => (lines = false)}>Rendered</button>
          <button type="button" aria-pressed={lines} onclick={() => (lines = true)}>Lines</button>
        </span>
      </div>
    {/if}
    {#if compared.as !== null && !lines}
      <TfDocDiff before={compared.before} after={compared.after} kind={compared.as} />
    {:else if compared.lines.hunks.length === 0}
      <p class="tf-empty tf-dim tf-fpad" role="status">The two versions are the same, line for line.</p>
    {:else}
      <TfDiffView files={[compared.lines]} list={false} />
    {/if}
  {/if}
</div>
