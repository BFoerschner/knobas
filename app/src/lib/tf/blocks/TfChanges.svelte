<!--
  The folded **Changes** (spec #2939, #2948; CONTEXT.md *values by step*): a row per step that wrote something, every row
  folded, as *Step by step* draws its steps. What it says is derived in `changes-folded.ts`.

  - **A folded row**: the step's number, its name with its kind, *Began*, *Took*, the names of the item's values it set,
    and its writes counted in the three groups' tints and signs (`→ 5 ← 1 = 1`). Knobas counts; the adapter hands nothing.
  - **Open**, its writes in order: *At*, *What*, *Name*, *Value*, *Before*. A loop folds once more: it opens to its
    passes that wrote something, each with its own counts, between its own writes, and a pass opens to its writes. A
    loop that ran once, and one that found nothing, open straight to their writes.
  - **The open step** is the block's `pick`, as on *Step by step*, so the two tabs open on the same step, and a press or
    `J` and `K` write it to the address and ask the source nothing. A detail, which has no view state, keeps it here.
  - **The name filter** keeps the writes of a matching name and opens every row that wrote one; cleared, the rows it
    opened close. **The switches** (*Everything* or the item's values, *Clock times*, *Every step open*) are kept for the
    page with *Step by step*'s (`page-switches.svelte.ts`, #2944). With every row open, a press closes one, and `J` and
    `K` move without closing.
  - **A name's history** (#2864) opens from a press on a name or a value, as in the block's other views.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { PageLink } from "../../ipc/entity";
  import { keyHint } from "../../shell/platform";
  import { runClock } from "../builds/run-clock.svelte";
  import { filterKeys } from "../filter-keys";
  import { held, nameButton, wasHeld } from "./TfHeldValue.svelte";
  import type { StepsHost, ViewStateHost } from "./TfBlocks.svelte";
  import type { PageSwitches } from "../adapter-page/page-switches.svelte";
  import { BEFORE_KEY, foldedRows, GROUPS, groupOf, loopParts, shownWords, tally, walkChanges, type FoldedRow, type Group } from "./changes-folded";
  import { isLoop, lengthWords, openRow, passWords, running, runLength, sinceWords, stepRows, stepTimes, timesWords, type StepRow } from "./step-by-step";
  import { entryClock } from "./timeline";
  import { columnWords, windowWords, type ValuesBlock } from "./values-by-step";
  import { DRAWN, narrowed, rowPressed, type Change, type OpenHistory } from "./values-views";

  let {
    block,
    changes,
    place,
    keys,
    item,
    switches: kept,
    filter = $bindable(),
    open: history,
    onopen,
    hrefOf,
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
    /** The key of the name whose history stands beside the view. */
    open: string | null;
    onopen: OpenHistory;
    hrefOf: (opens: PageLink) => string | null;
  } = $props();

  /** *Changes*' switches, each named `changes.<switch>` among the page's (#2944), all off at first. */
  type Switch = "own" | "clock" | "every";
  const switches = $derived({ own: kept.on("changes.own", false), clock: kept.on("changes.clock", false), every: kept.on("changes.every", false) });
  const flip = (name: Switch, on: boolean) => kept.set(`changes.${name}`, on);

  /** The writes the switch keeps, then those the filter keeps. */
  const owned = $derived(switches.own ? changes.filter(({ write }) => write.side === undefined) : changes);
  const filtering = $derived(filter.trim() !== "");
  const shown = $derived(narrowed(owned, filter));
  const folded = $derived(foldedRows(stepRows(block), shown, columnWords({ columns: [], before: block.before?.label }, -1)));
  /** The rows `pick`, `J` and `K` reach: every step listed, not what stood before the first. */
  const rows = $derived(folded.map(({ row }) => row).filter(({ key }) => key !== BEFORE_KEY));

  let own = $state<string | null>(null);
  const writes = $derived(place !== null && block.pick !== undefined);
  const picked = $derived(writes ? (place!.values(block.pick!)[0] ?? null) : own);
  const opened = $derived(openRow(rows, picked, block.window));
  const openKey = $derived(opened === null ? null : (opened.pass ?? opened.step).key);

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
  function write(key: string | null) {
    if (writes) place!.go(block.pick!, key === null ? [] : [key]);
    else own = key;
  }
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

  /** The steps the keys opened that the address does not name yet, oldest first, as on *Step by step* (#2943). */
  let going: string[] = [];
  $effect(() => {
    const landed = openKey;
    untrack(() => {
      const at = landed === null ? -1 : going.indexOf(landed);
      going = at < 0 ? [] : going.slice(at + 1);
    });
  });
  // `J`, `K`, `↑` and `↓` walk the listed rows while *Changes* is drawn, as they walk *Step by step*'s, past a pass that wrote nothing.
  $effect(() => {
    if (keys === null) return;
    const host = keys;
    return untrack(() =>
      host.join({
        step: (by) => {
          // From a step that wrote nothing, which has no row here, the walk goes on from the step `pick` names.
          const next = walkChanges(folded, going.at(-1) ?? openKey ?? picked, by, block.window);
          if (next === null) return false;
          going.push(next.key);
          write(next.key);
          return true;
        },
      }),
    );
  });

  const live = $derived(block.columns.some(running));
  const now = $derived(live ? runClock.now : Date.now());
  const run = $derived(runLength(block.columns, now));
  /** When something happened: since the run began, or the clock's time where *Clock times* is on or the run says no beginning. */
  function when(at: string | undefined): { words: string; ms: string } | null {
    if (at === undefined) return null;
    const instant = Date.parse(at);
    if (Number.isNaN(instant)) return null;
    if (switches.clock || run === null) {
      const { clock, ms } = entryClock(at);
      return { words: clock, ms };
    }
    return { words: sinceWords(instant, run), ms: "" };
  }

  let table = $state<HTMLElement>();
  $effect(() => {
    if (opened === null || table === undefined) return;
    untrack(() => table?.querySelector(".tf-chg-picked")?.scrollIntoView?.({ block: "nearest" }));
  });

  const sign = (group: Group) => GROUPS.find(([one]) => one === group)!;
</script>

{#snippet line({ row, writes }: FoldedRow, on: boolean)}
  {@const times = stepTimes(row.column)}
  {@const loop = row.pass === null && isLoop(row.column)}
  {@const kind = [row.column.kind, loop ? row.column.loop : undefined].filter((said) => said !== undefined).join(", ")}
  {@const { set, counts } = tally(writes, block.columns[row.at]?.keeps)}
  {@const began = when(row.column.began)}
  <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
  <tr class={["tf-sbs-row", "tf-chg-row", `tf-sbs-${row.column.tone}`, { "tf-sbs-on": on, "tf-chg-picked": openKey === row.key, "tf-sbs-pass": row.pass !== null, "tf-sbs-loop": loop }]} onclick={(event) => pressed(event, row, writes)}>
    <td class="tf-sbs-fold" aria-hidden="true">{#if row.pass === null}{@render chevron(on)}{/if}</td>
    <td class="tf-sbs-num tf-mono">{#if row.pass === null}{row.column.number ?? ""}{:else}<span aria-hidden="true">{@render chevron(on)}</span>{/if}</td>
    <th class="tf-sbs-step" scope="row">
      {#if row.pass !== null}
        {@const said = passWords(row.pass)}
        <button type="button" class="tf-sbs-name" aria-expanded={on}>{#if said !== null}<span class="tf-sbs-of">{said}</span>{" "}{/if}<span class="tf-sbs-label tf-mono">{row.column.label}</span></button>
      {:else}
        <button type="button" class="tf-sbs-name" aria-expanded={on}>{row.column.label}</button>{#if loop}{" "}<span class="tf-sbs-times tf-mono" title="How often it ran">{timesWords(row.column, block.window)}</span>{/if}{#if kind !== ""}{" "}<span class="tf-sbs-kind tf-dim">{kind}</span>{/if}
      {/if}
    </th>
    <td class="tf-sbs-t tf-mono">{#if began !== null}<time datetime={row.column.began}>{began.words}{#if began.ms !== ""}<span class="tf-vbs-ms">{began.ms}</span>{/if}</time>{/if}</td>
    <td class="tf-sbs-t tf-mono">{#if times.began !== null}{lengthWords((times.ended ?? now) - times.began)}{/if}</td>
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

{#snippet chevron(unfolded: boolean)}<svg width="10" height="10" viewBox="0 0 10 10"><path d={unfolded ? "M2 3.5 5 6.5 8 3.5" : "M3.5 2 6.5 5 3.5 8"} fill="none" stroke="currentColor" stroke-width="1.5" /></svg>{/snippet}

<!-- An open row's writes, in order, or a loop's own between its passes. -->
{#snippet list(writes: readonly Change[], pass: boolean)}
  <tr class={["tf-chg-open", { "tf-sbs-pass": pass }]}>
    <td colspan="6">
      <table class="tf-chg-writes">
        <thead><tr><th class="tf-chg-at" scope="col">At</th><th scope="col">What</th><th scope="col">Name</th><th scope="col">Value</th><th scope="col">Before</th></tr></thead>
        <tbody>
          {#each writes as change (change.key)}
            {@const { write } = change}
            {@const [group, mark, word] = sign(groupOf(write))}
            {@const at = when(write.at)}
            <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
            <tr class="tf-chg-w tf-chg-{group}" onclick={(event) => {
                const on = rowPressed(event);
                if (on !== null) onopen({ key: change.row, name: write.name, local: write.local, side: write.side }, write, on);
              }}>
              <td class="tf-chg-at tf-mono">{#if at !== null}<time datetime={write.at}>{at.words}{#if at.ms !== ""}<span class="tf-vbs-ms">{at.ms}</span>{/if}</time>{/if}</td>
              <td class="tf-chg-what"><span aria-hidden="true">{mark}</span> {word}</td>
              <td>{@render nameButton(write.name, write.local, change.row === history)}</td>
              <td>{#if write.after !== undefined}{@render held(write.after, hrefOf, DRAWN)}{:else}<span class="tf-dim">gone</span>{/if}</td>
              <td class="tf-dim">{#if write.before !== undefined}{@render wasHeld(write.before, hrefOf, DRAWN)}{/if}</td>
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
      <button type="button" aria-pressed={switches.own} onclick={() => flip("own", true)}>The {item}'s values</button>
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
    {#if keys !== null && rows.length > 0}
      <p class="tf-sbs-keys">
        <span title="Open the next and the previous step"><kbd>J</kbd> <kbd>K</kbd> step</span>
        {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>{keyHint("⇧J")}</kbd> <kbd>{keyHint("⇧K")}</kbd> row</span>{/if}
      </p>
    {/if}
    {#if block.window !== undefined}<span class="tf-vbs-part">Showing {windowWords(block.window)}.</span>{/if}
  </div>
  {#if folded.length === 0}
    <p class="tf-item-meta">{changes.length === 0 ? "Nothing was written yet." : filtering ? `No write to a name with “${filter.trim()}” in it.` : "No step set a value of its own."}</p>
  {:else}
    <table class="tf-sbs-table tf-chg-table" aria-label="Changes" bind:this={table}>
      <thead>
        <tr>
          <th class="tf-sbs-fold" aria-hidden="true"></th>
          <th class="tf-sbs-num" scope="col"><span class="tf-sr">Number</span></th>
          <th scope="col">Step</th>
          <th class="tf-sbs-t" scope="col">Began</th>
          <th class="tf-sbs-t" scope="col">Took</th>
          <th class="tf-chg-sum" scope="col">What it set in the {item}, and its writes</th>
        </tr>
      </thead>
      <tbody>
        {#each folded as one (one.row.key)}
          {@const on = isOpen(one.row.key, one.writes)}
          {@render line(one, on)}
          {#if on}
            {@const parts = loopParts(one, block.window)}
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
