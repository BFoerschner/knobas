<!--
  **A name's life** (#2972): the third fixed view of a *values by step* block, `lives`, as the mockup's *Process variables,
  from start to end*. A row a name of the item's own, its values in the order written with an arrow between two, under
  each the step that wrote it (a link to that step where its column opens one). A list is one row of its entries; a life
  of more than five writes shows its first two and its last two and how many stand between, which opens the name's
  history, as a press on the name does. The loop's own names stand last in a box of their own, quieter. What it lists is
  `lives.ts`'s.
-->
<script lang="ts">
  import type { PageLink } from "../../ipc/entity";
  import { counted, thousands } from "../counted";
  import { held } from "./TfHeldValue.svelte";
  import { byWords, type Life, type LifeValue, type Lives } from "./lives";
  import { tipWords } from "./values-by-step";
  import { DRAWN, type OpenHistory } from "./values-views";

  let {
    lives,
    before,
    open,
    onopen,
    hrefOf,
    hrefAt,
  }: {
    lives: Lives;
    /** The label of what stood before the first step. */
    before: string | undefined;
    /** The name whose history is open, by its row's key. */
    open: string | null;
    onopen: OpenHistory;
    hrefOf: (opens: PageLink) => string | null;
    hrefAt: ((state: Record<string, string[]>) => string) | null;
  } = $props();

  /** Opens `life`'s history, from its name or from how many writes stand between. */
  const history = (life: Life) => onopen({ key: life.name, name: life.name, local: undefined }, undefined, "name");
</script>

{#snippet value(one: LifeValue)}
  {@const by = byWords(one, before)}
  {@const href = one.by?.state === undefined || hrefAt === null ? null : hrefAt(one.by.state)}
  <span class="tf-life-v">
    <span class="tf-life-held" title={one.value === undefined ? "gone" : tipWords(one.value)}
      >{#if one.value === undefined}<span class="tf-dim">gone</span>{:else}{@render held(one.value, hrefOf, DRAWN)}{/if}</span
    >
    {#if href !== null}<a class="tf-life-by" {href}>{by}</a>{:else}<span class="tf-life-by">{by}</span>{/if}
  </span>
{/snippet}

{#snippet rows(list: readonly Life[])}
  <dl class="tf-lives">
    {#each list as life (life.name)}
      <div class="tf-life">
        <dt>
          {#if life.unset || life.list !== null}<span class="tf-mono">{life.name}</span>{:else}<button type="button" class="tf-vbs-name tf-mono" aria-expanded={open === life.name} onclick={() => history(life)}>{life.name}</button>{/if}
          {#if life.key}{" "}<span class="tf-sbs-key">key</span>{/if}
        </dt>
        <dd>
          {#if life.unset}
            <span class="tf-dim">not set yet</span>
          {:else if life.list !== null}
            <span class="tf-sbs-entries tf-dim">{counted(life.list.length, "entry", "entries", thousands)}</span>
            {#each life.list as entry (entry.at)}{" "}<span class="tf-sbs-entry" title={tipWords(entry.value)}><span class="tf-mono tf-dim">[{entry.at}]</span>{" "}{@render held(entry.value, hrefOf, DRAWN)}</span>{/each}
          {:else}
            {#each life.drawn.head as one, n (n)}{#if n > 0}<span class="tf-life-to" aria-hidden="true">→</span>{/if}{@render value(one)}{/each}
            {#if life.drawn.between > 0}
              <span class="tf-life-to" aria-hidden="true">→</span>
              <button type="button" class="tf-btn tf-sm tf-ghost tf-life-more" onclick={() => history(life)}>{counted(life.drawn.between, "more write", "more writes", thousands)}</button>
            {/if}
            {#each life.drawn.tail as one, n (n)}<span class="tf-life-to" aria-hidden="true">→</span>{@render value(one)}{/each}
          {/if}
        </dd>
      </div>
    {/each}
  </dl>
{/snippet}

{@render rows(lives.own)}
{#if lives.loop.length > 0}
  <section class="tf-sbs-kept tf-lives-loop">
    <h4>The loop's own, set by the engine <span class="tf-sbs-count">{thousands(lives.loop.length)}</span></h4>
    {@render rows(lives.loop)}
  </section>
{/if}
