<!--
  The folded **Changes** (spec #2939, #2948; CONTEXT.md *values by step*): a row per step that wrote something, every row
  folded, as *Step by step* draws its steps. What it says is derived in `changes-folded.ts`.

  - **A folded row**: the step's number, its name with its kind, *Began*, *Took*, the names of the item's values it set,
    and its writes counted in the three groups' tints and signs (`→ 5 ← 1 = 1`). Knobas counts; the adapter hands nothing.
    A legend at the bar's right says what each tint is (#2976).
  - **Open**, its writes in order: *At*, *What*, *Name*, *Value*, *Before*. A loop folds once more: it opens to its
    passes that wrote something, each with its own counts, between its own writes, and a pass opens to its writes. A
    loop that ran once, and one that found nothing, open straight to their writes.
  - **The open step** is the block's `pick`, as on *Step by step*, so the two tabs open on the same step, and a press or
    `J` and `K` write it to the address and ask the source nothing. A detail, which has no view state, keeps it here.
  - **The name filter** keeps the writes of a matching name and opens every row that wrote one; cleared, the rows it
    opened close. *The item's values* leaves out every parameter and every name a loop keeps (#2947), which are the
    loop's, not the item's; *Everything* lists them. **The switches** (*Everything* or the item's values, *Clock times*,
    *Every step open*) are kept for the page with *Step by step*'s (`page-switches.svelte.ts`, #2944). With every row
    open, a press closes one, and `J` and `K` move without closing; a row a key lands on is open again.
  - **The value dialog** (#2973) opens from a press on a name, a value or a file's chip, as in the block's other views.
-->
<script lang="ts">
  import type { ViewZone } from "../../time/zone";
  import { untrack } from "svelte";
  import type { PageLink } from "../../ipc/entity";
  import { filterKeys } from "../filter-keys";
  import { held, nameButton, wasHeld } from "./TfHeldValue.svelte";
  import type { StepsHost, ViewStateHost } from "./TfBlocks.svelte";
  import type { PageSwitches } from "../adapter-page/page-switches.svelte";
  import { BEFORE_KEY, changesParts, foldedRows, GROUPS, groupOf, listedBy, shownWords, tally, type FoldedRow, type Group } from "./changes-folded";
  import { columnOf, loopKeeps } from "./loop-own";
  import { isLoop, openRow, stepRows, walk, whenWords, type StepRow } from "./step-by-step";
  import { joinStepKeys, keepInView, runNow, stepPick } from "./step-pick.svelte";
  import { stepHead, stepHeads, stepKeys, when as whenCell } from "./TfStepRow.svelte";
  import { columnWords, ownWords, type ValuesBlock } from "./values-by-step";
  import TfWindowPart from "./TfWindowPart.svelte";
  import { DRAWN, narrowed, nameAsk, rowPressed, type Change, type OpenValue } from "./values-views";

  let {
    block,
    changes,
    place,
    keys,
    item,
    switches: kept,
    filter = $bindable(),
    onvalue,
    hrefOf,
    zone = null,
  }: {
    /** The block as the adapter nests it: a loop's passes under it (#2946). */
    block: ValuesBlock;
    /** Every write of the block, in order, as the block's other views list them. */
    changes: readonly Change[];
    place: ViewStateHost | null;
    /** The page's keys, where the block fixes *Changes* (`view`); `null` on a block without `view`, whose `J` and `K` stay with the items (story 75). */
    keys: StepsHost | null;
    /** The word of the item's kind: *Set in the transfer*. */
    item: string;
    /** The switches as the page keeps them (#2944), or the block's own on a detail. */
    switches: PageSwitches;
    filter: string;
    /** Opens the value dialog on a name, a value or a file's chip (#2973). */
    onvalue: OpenValue;
    hrefOf: (opens: PageLink) => string | null;
    /** The zone the view says its times in (#3002), which *Clock times* follows; `null` for the reader's clock. */
    zone?: ViewZone;
  } = $props();

  /** *Changes*' switches, each named `changes.<switch>` among the page's (#2944), all off at first. */
  type Switch = "own" | "clock" | "every";
  const switches = $derived({ own: kept.on("changes.own", false), clock: kept.on("changes.clock", false), every: kept.on("changes.every", false) });
  const flip = (name: Switch, on: boolean) => kept.set(`changes.${name}`, on);

  /** The writes the switch keeps, then those the filter keeps: the item's own values leave out what a loop keeps (#2947). */
  const owned = $derived(switches.own ? changes.filter(({ write }) => write.side === undefined && !loopKeeps(columnOf(block.columns, write.entry), write)) : changes);
  const filtering = $derived(filter.trim() !== "");
  const shown = $derived(narrowed(owned, filter));
  /** Every step of the block, as *Step by step* has them: `pick` opens one of these, listed here or not. */
  const steps = $derived(stepRows(block));
  const folded = $derived(foldedRows(steps, shown, columnWords({ columns: [], before: block.before?.label }, -1)));
  /** Whether a step is listed, not what stood before the first: the keys strip shows where one is. */
  const listing = $derived(folded.some(({ row }) => row.key !== BEFORE_KEY));

  const pick = stepPick(() => ({ block, place, rows: steps }));
  /** The open step and pass, among every step: one that wrote nothing is open and has no row (#2948, S2). */
  const opened = $derived(pick.open);
  const openKey = $derived(pick.openKey);

  /**
   * The rows a press closed that *Every step open* or the filter opened; the row of the writes before the first step,
   * which no `pick` names, where a press opened it. Both start over with the filter's words and the switch.
   */
  let shut = $state.raw<ReadonlySet<string>>(new Set());
  let ahead = $state(false);
  $effect(() => {
    void [filter.trim(), switches.every];
    untrack(() => (shut = new Set()));
  });
  const pickedOpen = (key: string): boolean => opened !== null && (opened.step.key === key || opened.pass?.key === key);
  /** Whether *Every step open* or the filter opens a row that holds `writes`. */
  const unfolds = (writes: readonly Change[]): boolean => switches.every || (filtering && writes.length > 0);
  function isOpen(key: string, writes: readonly Change[]): boolean {
    if (pickedOpen(key)) return true;
    if (shut.has(key)) return false;
    return unfolds(writes) || (key === BEFORE_KEY && ahead);
  }

  /** Opens the step keyed `key`, closing the picked one; `null` closes it. */
  const write = (key: string | null) => pick.write(key);
  function toggle(row: StepRow, writes: readonly Change[]) {
    const { key } = row;
    if (key === BEFORE_KEY) {
      if (isOpen(key, writes)) {
        ahead = false;
        if (unfolds(writes)) shut = new Set([...shut, key]);
      } else {
        ahead = true;
        shut = new Set([...shut].filter((one) => one !== key));
      }
      return;
    }
    if (!isOpen(key, writes)) {
      shut = new Set([...shut].filter((one) => one !== key));
      write(key);
      return;
    }
    // A press on the loop of the open pass closes the pass, as on *Step by step*.
    if (opened !== null && opened.pass !== null && opened.step.key === key) return write(key);
    if (pickedOpen(key)) write(row.pass === null ? null : opened!.step.key);
    if (unfolds(writes)) shut = new Set([...shut, key]);
  }
  function pressed(event: MouseEvent, row: StepRow, writes: readonly Change[]) {
    if (rowPressed(event) !== null) toggle(row, writes);
  }

  // `J`, `K`, `↑` and `↓` walk the listed rows while *Changes* is drawn with *Step by step*'s `walk`, over every step and
  // every pass, landing only on a listed row drawn: past a pass that wrote nothing or whose loop is closed, and from a step
  // that wrote nothing, which *Step by step* opened and has no row here, to the listed row next to it. A loop *Every step
  // open* or the filter opens is walked into both ways, as on *Step by step*. The loop the keys stand in is open, landed
  // or not, so presses faster than the address go on into its passes; and a row a key lands on is no longer closed.
  const listed = $derived(listedBy(folded));
  joinStepKeys(
    () => keys,
    pick,
    (from, by) => {
      const at = openRow(steps, from, block.window)?.step.key;
      return walk(steps, from, by, block.window, true, listed((key, writes) => key === at || isOpen(key, writes)));
    },
    ({ key }) => {
      if (shut.has(key)) shut = new Set([...shut].filter((one) => one !== key));
    },
  );

  const clocked = runNow(() => block);
  /** When something happened: since the run began, or the clock's time where *Clock times* is on or the run says no beginning. */
  const when = (at: string | undefined) => whenWords(at, switches.clock, clocked.run, zone);

  let table = $state<HTMLElement>();
  keepInView(() => table, pick, ".tf-chg-picked");

  const sign = (group: Group) => GROUPS.find(([one]) => one === group)!;
</script>

{#snippet line({ row, writes }: FoldedRow, on: boolean)}
  {@const loop = row.pass === null && isLoop(row.column)}
  {@const { set, counts } = tally(writes, block.columns[row.at])}
  <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
  <tr class={["tf-sbs-row", "tf-chg-row", `tf-sbs-${row.column.tone}`, { "tf-sbs-on": on, "tf-chg-picked": openKey === row.key, "tf-sbs-pass": row.pass !== null, "tf-sbs-loop": loop }]} onclick={(event) => pressed(event, row, writes)}>
    {@render stepHead(row, on, block.window, when(row.column.began), clocked.now)}
    <!-- The counts never give way to the names, which end in an ellipsis with all of them in their title. -->
    <td class="tf-chg-sum">
      <span class="tf-chg-line">
        {#if set.length > 0}<span class="tf-chg-set tf-mono" title={set.join(", ")}>{set.join(", ")}</span>{" "}{/if}
        {#each GROUPS as [group, mark, word] (group)}
          {#if counts[group] > 0}<span class="tf-chg-n tf-chg-{group}" title="{counts[group]} {word}"><span aria-hidden="true">{mark}</span> {counts[group]}</span>{" "}{/if}
        {/each}
      </span>
    </td>
  </tr>
{/snippet}

<!-- An open row's writes, in order, or a loop's own between its passes. -->
{#snippet list(writes: readonly Change[], pass: boolean)}
  <tr class={["tf-chg-open", { "tf-sbs-pass": pass }]}>
    <td colspan="6">
      <table class="tf-chg-writes">
        <thead><tr><th class="tf-chg-at" scope="col">At</th><th scope="col">What</th><th scope="col">Name</th><th scope="col">Value</th><th scope="col">Before</th></tr></thead>
        <tbody>
          {#each writes as change (change.key)}
            {@const [group, mark, word] = sign(groupOf(change.write))}
            <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
            <tr class="tf-chg-w tf-chg-{group}" onclick={(event) => {
                if (rowPressed(event) !== null) onvalue(nameAsk(change.write, change.write));
              }}>
              <td class="tf-chg-at tf-mono">{@render whenCell(change.write.at, when(change.write.at))}</td>
              <td class="tf-chg-what"><span aria-hidden="true">{mark}</span> {word}</td>
              <td>{@render nameButton(change.write.name, change.write.local)}</td>
              <td>{#if change.write.after !== undefined}{@render held(change.write.after, hrefOf, DRAWN, (file) => onvalue({ kind: "file", file, write: change.write }))}{:else}<span class="tf-dim">gone</span>{/if}</td>
              <td class="tf-dim">{#if change.write.before !== undefined}{@render wasHeld(change.write.before, hrefOf, DRAWN, (file) => onvalue({ kind: "file", file, write: change.write, fromBefore: true }))}{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </td>
  </tr>
{/snippet}

<div class="tf-chg">
  <div class="tf-fbar tf-chg-bar">
    <div class="tf-seg" role="group" aria-label="Which writes">
      <button type="button" aria-pressed={!switches.own} onclick={() => flip("own", false)}>Everything</button>
      <button type="button" aria-pressed={switches.own} onclick={() => flip("own", true)}>{ownWords(block, item).choice}</button>
    </div>
    <!-- Its words are this block's own and narrow what is drawn alone, so a read lands under them (`data-own-words`). -->
    <label class="tf-fsearch"
      ><svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><circle cx="7" cy="7" r="5" /><path d="M11 11l3.5 3.5" /></svg
      ><input bind:value={filter} placeholder="Filter by name" aria-label="Filter by name" autocomplete="off" spellcheck="false" data-own-words {@attach filterKeys()} /></label
    >
    <div class="tf-fchips">
      <button type="button" aria-pressed={switches.clock} onclick={() => flip("clock", !switches.clock)}>Clock times</button>
      <button type="button" aria-pressed={switches.every} onclick={() => flip("every", !switches.every)}>Every step open</button>
    </div>
    <span class="tf-vbs-says tf-chg-count">{shownWords(shown.length, changes.length)}</span>
    {#if keys !== null && listing}{@render stepKeys(keys)}{/if}
    {#if block.window !== undefined}<TfWindowPart part={block.window} earlier={block.earlier} later={block.later} hrefAt={place?.hrefAt ?? null} />{/if}
    <!-- What the three tints say (#2976), each by its sign and words besides its tint, at the bar's right. -->
    <ul class="tf-chg-legend" aria-label="What the counts' tints say">
      {#each GROUPS as [group, mark, word] (group)}
        <li><span class="tf-chg-n tf-chg-{group}" aria-hidden="true">{mark}</span> {group === "set" ? `${word} in the ${item}` : word}</li>
      {/each}
    </ul>
  </div>
  {#if folded.length === 0}
    <p class="tf-item-meta">{changes.length === 0 ? "Nothing was written yet." : filtering ? `No write to a name with “${filter.trim()}” in it.` : "No step set a value of its own."}</p>
  {:else}
    <table class="tf-sbs-table tf-chg-table" aria-label="Changes" bind:this={table}>
      <thead>
        <tr>
          {@render stepHeads()}
          <th class="tf-chg-sum" scope="col">What it set in the {item}, and its writes</th>
        </tr>
      </thead>
      <tbody>
        {#each folded as one (one.row.key)}
          {@const on = isOpen(one.row.key, one.writes)}
          {@render line(one, on)}
          {#if on}
            {@const parts = changesParts(one, block.window)}
            {#if parts === null}
              {@render list(one.writes, false)}
            {:else}
              {#each parts as part, n ("pass" in part ? part.pass.key : `own-${n}`)}
                {#if "pass" in part}
                  {@const unfolded = isOpen(part.pass.key, part.writes)}
                  {@render line({ row: part.pass, writes: part.writes }, unfolded)}
                  {#if unfolded}{@render list(part.writes, true)}{/if}
                {:else}
                  {@render list(part.own, false)}
                {/if}
              {/each}
            {/if}
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
</div>
