<!--
  What *Step by step* and the folded *Changes* draw alike of a step's row (spec #2939, #2942, #2948), as snippets, no
  component: the head of the row and the keys strip above the table. Each view draws the rest of its row after the head.

  - **The head**: the fold, the step's number as the adapter hands it (a pass's fold in its place, set in under its
    loop), its name with how often a loop ran and its kind, or a pass's words and name, *Began* and *Took*. `under`
    stands under the name, as *Step by step*'s errors and warnings do.
  - **The keys strip**: `J` and `K` walk the steps, and `⇧J` and `⇧K` the rows of the table the page was opened from.
-->
<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { ViewWindow } from "../../ipc/entity";
  import { keyHint } from "../../shell/platform";
  import type { StepsHost } from "./TfBlocks.svelte";
  import { isLoop, lengthWords, passWords, stepTimes, timesWords, type StepRow } from "./step-by-step";

  export { stepHead, stepKeys };
</script>

<!-- `unfolded`: whether the row shows what is under it. `began`: its *Began*, as `whenWords` says it. `now`: the clock *Took* counts to while it runs. -->
{#snippet stepHead(row: StepRow, unfolded: boolean, window: ViewWindow | undefined, began: { words: string; ms: string } | null, now: number, under?: Snippet)}
  {@const times = stepTimes(row.column)}
  {@const loop = row.pass === null && isLoop(row.column)}
  {@const kind = [row.column.kind, loop ? row.column.loop : undefined].filter((said) => said !== undefined).join(", ")}
  <td class="tf-sbs-fold" aria-hidden="true">{#if row.pass === null}{@render chevron(unfolded)}{/if}</td>
  <td class="tf-sbs-num tf-mono">{#if row.pass === null}{row.column.number ?? ""}{:else}<span aria-hidden="true">{@render chevron(unfolded)}</span>{/if}</td>
  <th class="tf-sbs-step" scope="row">
    {#if row.pass !== null}
      {@const said = passWords(row.pass)}
      <button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{#if said !== null}<span class="tf-sbs-of">{said}</span>{" "}{/if}<span class="tf-sbs-label tf-mono">{row.column.label}</span></button>
    {:else}
      <button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{row.column.label}</button>{#if loop}{" "}<span class="tf-sbs-times tf-mono" title="How often it ran">{timesWords(row.column, window)}</span>{/if}{#if kind !== ""}{" "}<span class="tf-sbs-kind tf-dim">{kind}</span>{/if}
    {/if}
    {@render under?.()}
  </th>
  <td class="tf-sbs-t tf-mono">{#if began !== null}<time datetime={row.column.began}>{began.words}{#if began.ms !== ""}<span class="tf-vbs-ms">{began.ms}</span>{/if}</time>{/if}</td>
  <td class="tf-sbs-t tf-mono">{#if times.began !== null}{lengthWords((times.ended ?? now) - times.began)}{/if}</td>
{/snippet}

{#snippet chevron(unfolded: boolean)}<svg width="10" height="10" viewBox="0 0 10 10"><path d={unfolded ? "M2 3.5 5 6.5 8 3.5" : "M3.5 2 6.5 5 3.5 8"} fill="none" stroke="currentColor" stroke-width="1.5" /></svg>{/snippet}

{#snippet stepKeys(keys: StepsHost)}
  <p class="tf-sbs-keys">
    <span title="Open the next and the previous step"><kbd>J</kbd> <kbd>K</kbd> step</span>
    {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>{keyHint("⇧J")}</kbd> <kbd>{keyHint("⇧K")}</kbd> row</span>{/if}
  </p>
{/snippet}
