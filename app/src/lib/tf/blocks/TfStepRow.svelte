<!--
  What *Step by step* and the folded *Changes* draw alike of a step's row (spec #2939, #2942, #2948), as snippets, no
  component: the head of the row, the table's head over it, when something happened, and the keys strip above the table.
  Each view draws the rest of its row after the head, and the rest of the table's head after `stepHeads`.

  - **The head**: the fold, the step's number as the adapter hands it (a pass's fold in its place, set in under its
    loop), its name with how often a loop ran and its kind (quieter and in the text's weight, giving way first where room is short, #2976), or a pass's words and name, *Began* and *Took*.
  - **The table's head**: the five cells over a row's head, so a cell added to the head is added to both views at once.
  - **When**: an instant as `whenWords` says it, its milliseconds drawn quieter: a row's *Began*, a write's *At*.
  - **The keys strip**: `J` and `K` walk the steps, `⇧J` and `⇧K` the rows of the table the page was opened from, and
    `M` opens the picture the view holds as a dialog, said by its button's words (#2976).
-->
<script module lang="ts">
  import type { ViewWindow } from "../../ipc/entity";
  import { keyHint } from "../../shell/platform";
  import { inSentence } from "../adapter-page/address";
  import type { StepsHost } from "./TfBlocks.svelte";
  import { isLoop, lengthWords, passHead, stepTimes, timesWords, type StepRow } from "./step-by-step";

  export { stepHead, stepHeads, stepKeys, when };
</script>

<!-- `unfolded`: whether the row shows what is under it. `began`: its *Began*, as `whenWords` says it. `now`: the clock *Took* counts to while it runs. -->
{#snippet stepHead(row: StepRow, unfolded: boolean, window: ViewWindow | undefined, began: { words: string; ms: string } | null, now: number)}
  {@const times = stepTimes(row.column)}
  {@const loop = row.pass === null && isLoop(row.column)}
  {@const kind = [row.column.kind, loop ? row.column.loop : undefined].filter((said) => said !== undefined).join(", ")}
  <td class="tf-sbs-fold" aria-hidden="true">{#if row.pass === null}{@render chevron(unfolded)}{/if}</td>
  <td class="tf-sbs-num tf-mono">{#if row.pass === null}{row.column.number ?? ""}{:else}<span aria-hidden="true">{@render chevron(unfolded)}</span>{/if}</td>
  <th class="tf-sbs-step" scope="row">
    {#if row.pass !== null}
      {@const { said, label } = passHead(row.pass, row.column)}
      <button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{#if said !== null}<span class="tf-sbs-of">{said}</span>{/if}{#if said !== null && label !== null}{" "}{/if}{#if label !== null}<span class="tf-sbs-label tf-mono">{label}</span>{/if}</button>
    {:else}
      <!-- The name whole first, then as much of the kind as fits (#2976): the kind gives way before the name does. -->
      <span class="tf-sbs-head"><button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{row.column.label}</button>{#if loop}{" "}<span class="tf-sbs-times tf-mono" title="How often it ran">{timesWords(row.column, window)}</span>{/if}{#if kind !== ""}{" "}<span class="tf-sbs-kind" title={kind}>{kind}</span>{/if}</span>
    {/if}
  </th>
  <td class="tf-sbs-t tf-mono">{@render when(row.column.began, began)}</td>
  <td class="tf-sbs-t tf-mono">{#if times.began !== null}{lengthWords((times.ended ?? now) - times.began, times.ended === null)}{/if}</td>
{/snippet}

<!-- The cells over `stepHead`'s, in its order. -->
{#snippet stepHeads()}
  <th class="tf-sbs-fold" aria-hidden="true"></th>
  <th class="tf-sbs-num" scope="col"><span class="tf-sr">Number</span></th>
  <th scope="col">Step</th>
  <th class="tf-sbs-t tf-sbs-began" scope="col">Began</th>
  <th class="tf-sbs-t" scope="col">Took</th>
{/snippet}

<!-- `at` as `said` says it, nothing where it says none. -->
{#snippet when(at: string | undefined, said: { words: string; ms: string } | null)}{#if said !== null}<time datetime={at}>{said.words}{#if said.ms !== ""}<span class="tf-vbs-ms">{said.ms}</span>{/if}</time>{/if}{/snippet}

{#snippet chevron(unfolded: boolean)}<svg width="10" height="10" viewBox="0 0 10 10"><path d={unfolded ? "M2 3.5 5 6.5 8 3.5" : "M3.5 2 6.5 5 3.5 8"} fill="none" stroke="currentColor" stroke-width="1.5" /></svg>{/snippet}

{#snippet stepKeys(keys: StepsHost)}
  <p class="tf-sbs-keys">
    <span title="Open the next and the previous step"><kbd>J</kbd> <kbd>K</kbd> step</span>
    {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>{keyHint("⇧J")}</kbd> <kbd>{keyHint("⇧K")}</kbd> row</span>{/if}
    {#if keys.model() !== null}<span title="The {keys.model()} button, in the page head"><kbd>M</kbd> {inSentence(keys.model()!)}</span>{/if}
  </p>
{/snippet}
