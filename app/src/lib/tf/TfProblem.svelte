<!--
  The problem block (R-9.11; shared since #2791): the one loud thing on a page, saying what failed. A heading, the detail
  as the source wrote it (preformatted), the page's actions, and a quiet context line.

  The Builds run page leads a failed run's *Overview* with it (its actions *Show in log*, *Open the test file* and the
  ticket draft are the run page's own); the repository page's Builds tab draws one per pipeline failing on the branch;
  the *Problem* block draws one too. The actions are the caller's: the block draws them in its row and knows nothing of
  what they do.
-->
<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    heading,
    detail = null,
    context = null,
    contextFirst = false,
    actions,
  }: {
    heading: string;
    /** What the source said, drawn as it wrote it: an assertion, a stack, an error body. */
    detail?: string | null;
    /** The quiet line: how the runs before it went, or where and when it failed. None, or "", draws none. */
    context?: string | null;
    /**
     * The context line above the actions rather than under them: the repository page's Builds tab, where the line says
     * what failed in which run and the actions open that run. The run page and the *Problem* block draw it last.
     */
    contextFirst?: boolean;
    /** The block's buttons and links, drawn in one row. */
    actions?: Snippet | undefined;
  } = $props();
</script>

{#snippet quiet()}
  {#if context !== null && context !== ""}<span class="tf-dim">{context}</span>{/if}
{/snippet}

<div class="tf-problem">
  <h3>{heading}</h3>
  {#if detail !== null}<pre>{detail}</pre>{/if}
  {#if contextFirst}{@render quiet()}{/if}
  {#if actions}<div class="tf-acts">{@render actions()}</div>{/if}
  {#if !contextFirst}{@render quiet()}{/if}
</div>
