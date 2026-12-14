<!--
  What an open step of *Step by step* shows (spec #2939, #2942; CONTEXT.md *Step by step*): *Passed in* and *Came back*,
  its parameters, side by side in one dashed box with an arrow between them, and what it set in the item in a solid one.
  Each group says itself by a sign and a word as well as its tint, never by colour alone, and counts its values beside
  its heading. An empty *Came back* says *Nothing.* A value's expression stands quietly under it on one line, whole on
  hover; a value without one has nothing there. Nothing is drawn as gone: a step's groups list what it left set.

  Its own component so that a loop's pass (#2946) opens into the same groups under its row.
-->
<script lang="ts">
  import type { PageLink, ValueWrite } from "../../ipc/entity";
  import { held } from "./TfHeldValue.svelte";
  import { groupWords, type StepGroups } from "./step-by-step";
  import { tipWords } from "./values-by-step";
  import { DRAWN } from "./values-views";

  let {
    groups,
    item,
    hrefOf,
  }: {
    groups: StepGroups;
    /** The word of the item's kind: *Set in the transfer*. */
    item: string;
    hrefOf: (opens: PageLink) => string | null;
  } = $props();

  const words = $derived(groupWords(item));
</script>

<div class="tf-sbs-groups">
  <div class="tf-sbs-params">
    <section class="tf-sbs-group tf-sbs-in">
      <h4><span class="tf-sbs-sign" aria-hidden="true">→</span> {words.passedIn} <span class="tf-sbs-count">{groups.passedIn.length}</span></h4>
      {@render values(groups.passedIn)}
    </section>
    <span class="tf-sbs-arrow" aria-hidden="true">→</span>
    <section class="tf-sbs-group tf-sbs-out">
      <h4><span class="tf-sbs-sign" aria-hidden="true">←</span> {words.cameBack} <span class="tf-sbs-count">{groups.cameBack.length}</span></h4>
      {@render values(groups.cameBack)}
    </section>
  </div>
  <section class="tf-sbs-group tf-sbs-set">
    <h4><span class="tf-sbs-sign" aria-hidden="true">=</span> {words.set} <span class="tf-sbs-count">{groups.set.length}</span></h4>
    {@render values(groups.set)}
  </section>
</div>

{#snippet values(writes: readonly ValueWrite[])}
  {#if writes.length === 0}
    <p class="tf-dim tf-sbs-none">Nothing.</p>
  {:else}
    <dl class="tf-sbs-values">
      {#each writes as write, at (at)}
        <div class="tf-sbs-w">
          <dt class="tf-mono">{write.name}{#if write.local !== undefined}{" "}<span class="tf-dim">{write.local}</span>{/if}</dt>
          <dd title={write.after === undefined ? undefined : tipWords(write.after)}>{#if write.after !== undefined}{@render held(write.after, hrefOf, DRAWN)}{/if}</dd>
          {#if write.expression !== undefined}<dd class="tf-sbs-expr tf-mono" title={write.expression}>= {write.expression}</dd>{/if}
        </div>
      {/each}
    </dl>
  {/if}
{/snippet}
