<!--
  What an open step of *Step by step* shows (spec #2939, #2942; CONTEXT.md *Step by step*): *Passed in* and *Came back*,
  its parameters, side by side in one dashed box with an arrow between them, and what it set in the item in a solid one.
  Each group says itself by a sign and a word as well as its tint, never by colour alone, and counts its values beside
  its heading. An empty *Came back* says *Nothing.*, since a step always has an answer; a step that set nothing in the
  item draws no solid box at all (#2976), as the mockup leaves the group out. A value's expression stands quietly under it on one line, whole on
  hover; a value without one has nothing there. Nothing is drawn as gone: a step's groups list what it left set.

  Its own component so that a loop's pass (#2946) opens into the same groups under its row.

  A parameter that repeats (#2947) is drawn lighter, and its group's heading counts them: *2, 1 as in the pass before*,
  *1, 1 as passed in*. A pass's writes of the names its loop keeps stand in the loop's box under the groups. On a loop's
  own row (`own`), what it wrote at its own entries, only the groups that hold something are drawn.

  A press on a name or a value opens it in the value dialog (#2973), a parameter at each pass where its loop ran more
  than once, and one on a file's chip the dialog on the file; a value's words can be marked with the pointer first.
-->
<script lang="ts">
  import type { PageLink, ValueWrite } from "../../ipc/entity";
  import { held } from "./TfHeldValue.svelte";
  import TfLoopBox from "./TfLoopBox.svelte";
  import { keptRows, repeatWords, type Repeat } from "./loop-own";
  import { groupWords, type StepGroups } from "./step-by-step";
  import { tipWords } from "./values-by-step";
  import { DRAWN, nameAsk, rowPressed, type OpenValue } from "./values-views";

  let {
    groups,
    item,
    hrefOf,
    own = false,
    onvalue = null,
  }: {
    groups: StepGroups;
    /** The word of the item's kind: *Set in the transfer*. */
    item: string;
    hrefOf: (opens: PageLink) => string | null;
    /** What a loop wrote at its own entries, on its row (#2947): an empty group is left out, not said *Nothing.* */
    own?: boolean;
    /** Opens the value dialog (#2973); `null` where none is drawn. */
    onvalue?: OpenValue | null;
  } = $props();

  const words = $derived(groupWords(item));
  /** Why a repeat is drawn lighter, as its title says it. */
  const why: Record<Repeat, string> = { "passed in": "As it was passed in", "pass before": "As in the pass before" };
</script>

<div class="tf-sbs-groups">
  {#if !own || groups.passedIn.length + groups.cameBack.length > 0}<div class="tf-sbs-params">
    <section class="tf-sbs-group tf-sbs-in">
      <h4><span class="tf-sbs-sign" aria-hidden="true">→</span> {words.passedIn} {@render count(groups.passedIn)}</h4>
      {@render values(groups.passedIn)}
    </section>
    <span class="tf-sbs-arrow" aria-hidden="true">→</span>
    <section class="tf-sbs-group tf-sbs-out">
      <h4><span class="tf-sbs-sign" aria-hidden="true">←</span> {words.cameBack} {@render count(groups.cameBack)}</h4>
      {@render values(groups.cameBack)}
    </section>
  </div>{/if}
  {#if groups.set.length > 0}<section class="tf-sbs-group tf-sbs-set">
    <h4><span class="tf-sbs-sign" aria-hidden="true">=</span> {words.set} {@render count(groups.set)}</h4>
    {@render values(groups.set)}
  </section>{/if}
  {#if groups.kept.length > 0}<TfLoopBox rows={keptRows(groups.kept)} until={groups.kept.at(-1)?.entry} {hrefOf} {onvalue} />{/if}
</div>

{#snippet count(writes: readonly ValueWrite[])}
  <span class="tf-sbs-count">{[String(writes.length), ...repeatWords(writes, groups.repeats)].join(", ")}</span>
{/snippet}

{#snippet values(writes: readonly ValueWrite[])}
  {#if writes.length === 0}
    <p class="tf-dim tf-sbs-none">Nothing.</p>
  {:else}
    <dl class="tf-sbs-values">
      {#each writes as write, at (at)}
        {@const again = groups.repeats.get(write)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions: the name in it is a button, which the keys press -->
        <div class={["tf-sbs-w", { "tf-sbs-again": again !== undefined }]} onclick={(event) => {
          if (onvalue !== null && rowPressed(event) !== null) onvalue(nameAsk(write, write));
        }}>
          <dt class="tf-mono" title={again === undefined ? undefined : why[again]}>{#if onvalue !== null}<button type="button" class="tf-vbs-name tf-vbs-said" aria-haspopup="dialog">{write.name}</button>{:else}{write.name}{/if}{#if write.local !== undefined}{" "}<span class="tf-dim">{write.local}</span>{/if}</dt>
          <dd title={write.after === undefined ? undefined : tipWords(write.after)}>{#if write.after !== undefined}{@render held(write.after, hrefOf, DRAWN, onvalue === null ? null : (file) => onvalue({ kind: "file", file, write }))}{/if}</dd>
          {#if write.expression !== undefined}<dd class="tf-sbs-expr tf-mono" title={write.expression}>= {write.expression}</dd>{/if}
        </div>
      {/each}
    </dl>
  {/if}
{/snippet}
