<!--
  **Step by step** (spec #2939, #2942; CONTEXT.md *Step by step*): a *values by step* block whose `view` fixes it, drawn
  as the run's table with a row for each step, every row folded, one open at a time. What the table says is derived in
  `step-by-step.ts`; the open step's groups are `TfStepGroups.svelte`.

  - **Columns**: the step's number as the adapter hands it, its name with its kind, *Began* (time since the run began),
    *Took* (counting on while it runs) and *Of the run*, a bar of its span on the run's length. Every bar is drawn on that
    one length, so a step that runs moves its own bar and the run's end with it.
  - **A press anywhere on a row** opens it and closes the one that was open; a press on the open one closes it. Its name
    is the button the keys reach. The open step is in the address, under the key the block names (`pick`): knobas writes
    it and asks the source nothing (`onlyPicked`), so Back, a reload and a copied address bring it back. A detail, which
    has no view state, keeps it here.
  - **The page's keys** (#2943, Björn's ruling of 2026-12-13): `J` and `↓` open the next step, `K` and `↑` the one
    before, closing the open one as a press does, and stop at the first and the last; with none open, `J` opens the first
    and `K` the last. Each writes the address as a press does. `⇧J` and `⇧K` walk the items of the list the page was
    opened from (`TfAdapterPage.svelte`). The keys strip above the table says both.
  - **The window** of a long record is said above the table, as the block says it in its other views.

  - **The switches** (#2944), pill toggles in the toolbar line, kept for the page (`page-switches.svelte.ts`), never in
    the address: *Clock times* says *Began* on the clock in place of the time since the run began; *Every step open*
    opens every row, each step and each pass, and a press then closes one (a press on a closed one opens it again and
    stands there), while `J` and `K` move over every row without closing any; and the panel, shown or hidden.
  - **The panel** (#2944, `TfStepPanel.svelte`) stands beside the table, stacked under it below 900 px: the item's own
    values as the row the address holds left them, *at the end* with none.

  - **What a step called** (#2945): *It called*, after *Of the run*, its chips (`TfChip.svelte`), each opening its address
    on the page; a gone one says *no longer on the server* and leads nowhere. A press on a chip is the chip's, never the
    row's. A step's errors and warnings stand under its name in their tone with their chips, the first on the folded row
    and all of them open, and an `err` line draws its row and its bar in that tone (`step-calls.ts`). *Only problems*,
    a switch beside the others, keeps the rows whose column has an `err` or `warn` tone or a line.

  - **A loop's own box** (#2947, `TfLoopBox.svelte`): unfolded, a loop's row draws its writes at its own entries where
    they fall, before its passes, between two and after them (`ownGroups`): the names it keeps in a muted box, any other
    write in the three groups above it. An open pass draws its own kept names in a box under its groups. Those names
    never stand among the item's values. A parameter that repeats the pass before, or came back as passed in, is drawn
    lighter (`loop-own.ts`).
-->
<script lang="ts">
  import { untrack } from "svelte";
  import type { PageLink } from "../../ipc/entity";
  import { keyHint } from "../../shell/platform";
  import { runClock } from "../builds/run-clock.svelte";
  import type { StepsHost, ViewStateHost } from "./TfBlocks.svelte";
  import TfStepGroups from "./TfStepGroups.svelte";
  import TfStepPanel from "./TfStepPanel.svelte";
  import TfLoopBox from "./TfLoopBox.svelte";
  import { keptRows } from "./loop-own";
  import { SvelteSet } from "svelte/reactivity";
  import type { PageSwitches } from "../adapter-page/page-switches.svelte";
  import { panelOf } from "./step-panel";
  import { chipHref as hrefOfChip } from "./chip-href";
  import TfChip from "./TfChip.svelte";
  import { problem, problemRows, rowTone } from "./step-calls";
  import type { Chip, ValueLine } from "../../ipc/entity";
  import {
    barOf,
    clockWords,
    isLoop,
    lengthWords,
    keptOnly,
    openGroups,
    openRow,
    ownGroups,
    passRows,
    passWords,
    running,
    runLength,
    sinceWords,
    stepRows,
    stepTimes,
    timesWords,
    walk,
    type OpenRows,
    type StepGroups,
    type StepRow,
  } from "./step-by-step";
  import { windowWords, type ValuesBlock } from "./values-by-step";
  import { rowPressed } from "./values-views";

  let {
    block,
    place,
    keys,
    item,
    hrefOf,
    switches,
  }: {
    block: ValuesBlock;
    /** The address's view state, which the block's `pick` names the open step in; `null` on a detail. */
    place: ViewStateHost | null;
    /** The page's keys (#2943); `null` where none reach it, as on a detail. */
    keys: StepsHost | null;
    item: string;
    hrefOf: (opens: PageLink) => string | null;
    /** The toolbar's switches (#2944), kept for the page. */
    switches: PageSwitches;
  } = $props();

  /** The switches' states (#2944), each by its name on the page: `<view>.<switch>`. */
  const clock = $derived(switches.on("step_by_step.clock", false));
  const every = $derived(switches.on("step_by_step.every", false));
  const paneled = $derived(switches.on("step_by_step.panel", true));
  const problems = $derived(switches.on("step_by_step.problems", false));
  /** With every step open, the rows a press closed, by key: they open again with the switch. */
  const closed = new SvelteSet<string>();

  const rows = $derived(stepRows(block));
  /** The rows drawn: every one, or with *Only problems* those with a problem (#2945). `J` and `K` walk these. */
  const drawn = $derived(problemRows(rows, problems));
  const shownKeys = $derived(new Set(drawn.map(({ key }) => key)));
  /** A loop's passes drawn under it: with *Only problems*, those with a problem. */
  const passesOf = (row: StepRow): StepRow[] => passRows(row, block.window).filter((pass) => !problems || problem(pass.column));
  /** The open step where the block's pick can't be written to an address: a detail, or a block that names no key. */
  let own = $state<string | null>(null);
  const writes = $derived(place !== null && block.pick !== undefined);
  const picked = $derived(writes ? (place!.values(block.pick!)[0] ?? null) : own);
  const open = $derived(openRow(rows, picked, block.window));
  /** The key of the open row: the open pass's, else its step's. */
  const openKey = $derived(open === null ? null : (open.pass ?? open.step).key);
  const groups = $derived(openGroups(block, open));
  /** What the panel lists, as the open row left the item (#2944). */
  const panel = $derived(paneled ? panelOf(block, open) : null);
  /** Whether `row` is the one the address holds. */
  const isOn = (row: StepRow): boolean => (row.pass === null ? open?.step.key === row.key && open.pass === null : open?.pass?.key === row.key);
  /** Whether `row` shows what is under it: the open one and its loop, or, with every step open, each one not closed. */
  const unfolded = (row: StepRow): boolean => (every ? !closed.has(row.key) : row.pass === null ? open?.step.key === row.key : open?.pass?.key === row.key);

  /** Whether a step still runs: then the clock moves *Took* and the run's end on, each second. */
  const live = $derived(block.columns.some(running));
  const now = $derived(live ? runClock.now : Date.now());
  const run = $derived(runLength(block.columns, now));

  /** Opens the step keyed `key`, closing the open one; `null` closes every one. */
  function write(key: string | null) {
    if (writes) place!.go(block.pick!, key === null ? [] : [key]);
    else own = key;
  }
  /** Opens `row`, closing the open one, or closes it where it is the open one: a pass closes to its loop. */
  function toggle(row: StepRow) {
    if (every) {
      // Every step open: a press closes one, and one closed opens again, the address standing on it.
      if (closed.has(row.key)) {
        closed.delete(row.key);
        write(row.key);
      } else closed.add(row.key);
      return;
    }
    if (openKey !== row.key) write(row.key);
    else write(row.pass === null ? null : open!.step.key);
  }
  /**
   * The steps the keys opened that the address does not name yet, oldest first (#2943): a press moves on from the last
   * of them, so presses faster than the address lands each move one step.
   */
  let going: string[] = [];
  // The address landed: the keys up to the one it names are done, and one it names that no key wrote ends them all.
  $effect(() => {
    const landed = openKey;
    untrack(() => {
      const at = landed === null ? -1 : going.indexOf(landed);
      going = at < 0 ? [] : going.slice(at + 1);
    });
  });
  // `J`, `K`, `↑` and `↓` reach the steps while they are drawn (#2943): the page's keys, never the adapter's.
  $effect(() => {
    if (keys === null) return;
    const host = keys;
    return untrack(() =>
      host.join({
        step: (by) => {
          const from = going.at(-1) ?? openKey;
          // Over every row, landing only on one drawn: a row *Only problems* hides and a pass of a loop closed with every
          // step open are stepped over, and from a row hidden since it opened the keys still move.
          const next = walk(rows, from, by, block.window, every, (row, step) => shownKeys.has(step.key) && (row.pass === null || ((!problems || problem(row.column)) && (!every || !closed.has(step.key)))));
          if (next === null) return false;
          closed.delete(next.key);
          going.push(next.key);
          write(next.key);
          return true;
        },
      }),
    );
  });
  /** Puts a step's bar at its place on the run's length, through the CSSOM: the CSP refuses an inline `style`. */
  const spanAt =
    ({ left, width }: { left: number; width: number }) =>
    (node: HTMLElement) => {
      node.style.left = `${left * 100}%`;
      node.style.width = `max(3px, ${width * 100}%)`;
    };
  function pressed(event: MouseEvent, row: StepRow) {
    // A press on a chip is the chip's (#2945): a link opens its address, a gone one leads nowhere.
    if (event.target instanceof Element && event.target.closest(".tf-cchip") !== null) return;
    if (rowPressed(event) !== null) toggle(row);
  }
  /** The address a chip opens on the page, `null` for a gone one or one that names none. */
  const chipHref = (chip: Chip): string | null => hrefOfChip(chip, (path, state) => hrefOf({ label: chip.name, path, state }));

  // The open step is brought into view: the one the address names as the table first draws, and each a key opens.
  let table = $state<HTMLElement>();
  $effect(() => {
    if (open === null || table === undefined) return;
    untrack(() => table?.querySelector(".tf-sbs-on")?.scrollIntoView?.({ block: "nearest" }));
  });
</script>

<!-- A row: `on` where it is the one open, `unfolded` where it shows what is under it, a loop's passes too. -->
{#snippet line(row: StepRow, on: boolean, unfolded: boolean)}
  {@const times = stepTimes(row.column)}
  {@const loop = row.pass === null && isLoop(row.column)}
  {@const pieces = loop ? (row.column.passes ?? []).map(stepTimes) : [times]}
  {@const kind = [row.column.kind, loop ? row.column.loop : undefined].filter((said) => said !== undefined).join(", ")}
  <!-- svelte-ignore a11y_click_events_have_key_events: the name in it is a button, which the keys press -->
  <tr class={["tf-sbs-row", `tf-sbs-${rowTone(row.column)}`, { "tf-sbs-on": on, "tf-sbs-pass": row.pass !== null, "tf-sbs-loop": loop }]} onclick={(event) => pressed(event, row)}>
    <!-- A pass's fold stands where a step's number does, set in under its loop. -->
    <td class="tf-sbs-fold" aria-hidden="true">{#if row.pass === null}{@render chevron(unfolded)}{/if}</td>
    <td class="tf-sbs-num tf-mono">{#if row.pass === null}{row.column.number ?? ""}{:else}<span aria-hidden="true">{@render chevron(unfolded)}</span>{/if}</td>
    <th class="tf-sbs-step" scope="row">
      {#if row.pass !== null}
        {@const said = passWords(row.pass)}
        <button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{#if said !== null}<span class="tf-sbs-of">{said}</span>{" "}{/if}<span class="tf-sbs-label tf-mono">{row.column.label}</span></button>
      {:else}
        <button type="button" class="tf-sbs-name" aria-expanded={unfolded}>{row.column.label}</button>{#if loop}{" "}<span class="tf-sbs-times tf-mono" title="How often it ran">{timesWords(row.column, block.window)}</span>{/if}{#if kind !== ""}{" "}<span class="tf-sbs-kind tf-dim">{kind}</span>{/if}
      {/if}
      {#if (row.column.lines?.length ?? 0) > 0}{@render lines(unfolded ? row.column.lines! : row.column.lines!.slice(0, 1))}{/if}
    </th>
    <td class="tf-sbs-t tf-mono">{#if times.began !== null && run !== null}<time datetime={row.column.began}>{clock ? clockWords(times.began) : sinceWords(times.began, run)}</time>{/if}</td>
    <td class="tf-sbs-t tf-mono">{#if times.began !== null}{lengthWords((times.ended ?? now) - times.began)}{/if}</td>
    <td class="tf-sbs-run">
      {#if run !== null && times.began !== null}
        <span class="tf-sbs-span">
          <!-- A loop's bar is in a piece a pass (#2946); one that found nothing is its own. -->
          {#each pieces.length > 0 ? pieces : [times] as piece, n (n)}
            {@const bar = barOf(piece, run, now)}
            {#if bar !== null}<i {@attach spanAt(bar)}></i>{/if}
          {/each}
        </span>
      {/if}
    </td>
    <td class="tf-sbs-call">{#each row.column.called ?? [] as chip, n (n)}<TfChip {chip} href={chipHref(chip)} />{/each}</td>
  </tr>
{/snippet}

<!-- A step's errors and warnings (#2945), each in its tone with its chips. -->
{#snippet lines(said: readonly ValueLine[])}
  <ul class="tf-sbs-lines">
    {#each said as line, n (n)}
      <li class={`tf-sbs-l-${line.tone}`}><span class="tf-sr">{line.tone === "err" ? "Error: " : "Warning: "}</span>{line.text}{#each line.chips ?? [] as chip, c (c)}{" "}<TfChip {chip} href={chipHref(chip)} />{/each}</li>
    {/each}
  </ul>
{/snippet}

{#snippet chevron(unfolded: boolean)}<svg width="10" height="10" viewBox="0 0 10 10"><path d={unfolded ? "M2 3.5 5 6.5 8 3.5" : "M3.5 2 6.5 5 3.5 8"} fill="none" stroke="currentColor" stroke-width="1.5" /></svg>{/snippet}

{#snippet opened(groups: StepGroups, pass: boolean)}
  <tr class={["tf-sbs-open", { "tf-sbs-pass": pass }]}>
    <td colspan="7"><TfStepGroups {groups} {item} {hrefOf} /></td>
  </tr>
{/snippet}

<div class="tf-sbs">
  {#if block.window !== undefined || rows.length > 0}
    <div class="tf-sbs-bar">
      {#if rows.length > 0}
        <div class="tf-fchips" role="group" aria-label="Show">
          {@render pill("step_by_step.clock", clock, "Clock times", "Say when each step began on the clock, not since the run began")}
          {@render pill("step_by_step.problems", problems, "Only problems", "Show only the steps with an error or a warning")}
          {@render pill("step_by_step.every", every, "Every step open", "Open every step and pass")}
          {@render pill("step_by_step.panel", paneled, `Values of the ${item}`, `Show the ${item}'s values beside the steps`)}
        </div>
      {/if}
      {#if keys !== null && rows.length > 0}
        <p class="tf-sbs-keys">
          <span title="Open the next and the previous step"><kbd>J</kbd> <kbd>K</kbd> step</span>
          {#if keys.walks()}<span title="The next and the previous row of the table this was opened from"><kbd>{keyHint("⇧J")}</kbd> <kbd>{keyHint("⇧K")}</kbd> row</span>{/if}
        </p>
      {/if}
      {#if block.window !== undefined}<span class="tf-vbs-part">Showing {windowWords(block.window)}.</span>{/if}
    </div>
  {/if}
  <div class={["tf-sbs-body", { "tf-sbs-paneled": panel !== null }]}>
    <table class={["tf-sbs-table", { "tf-sbs-clocked": clock }]} bind:this={table}>
      <thead>
        <tr>
          <th class="tf-sbs-fold" aria-hidden="true"></th>
          <th class="tf-sbs-num" scope="col"><span class="tf-sr">Number</span></th>
          <th scope="col">Step</th>
          <th class="tf-sbs-t tf-sbs-began" scope="col">Began</th>
          <th class="tf-sbs-t" scope="col">Took</th>
          <th class="tf-sbs-run" scope="col">Of the run</th>
          <th class="tf-sbs-call" scope="col">It called</th>
        </tr>
      </thead>
      <tbody>
        {#each drawn as row (row.key)}
          {@const shows = unfolded(row)}
          {@render line(row, isOn(row), shows)}
          {#if shows}
            {@const own = isLoop(row.column) ? ownGroups(block, row.column) : []}
            {@const passes = every || open?.step.key === row.key ? passesOf(row) : []}
            {@render ownAt(own[0])}
            {#each passes as pass (pass.key)}
              {@const passShows = unfolded(pass)}
              {@render line(pass, isOn(pass), passShows)}
              {#if passShows}{@render groupsOf({ step: row, pass }, true)}{/if}
              {#if pass.pass!.n < own.length - 1}{@render ownAt(own[pass.pass!.n])}{/if}
            {/each}
            {#if every || open?.pass === null}{@render groupsOf({ step: row, pass: null }, false)}{/if}
            {#if own.length > 1}{@render ownAt(own.at(-1))}{/if}
          {/if}
        {/each}
      </tbody>
    </table>
    {#if panel !== null}<TfStepPanel {panel} {item} {hrefOf} />{/if}
  </div>
</div>

{#snippet groupsOf(at: OpenRows, pass: boolean)}
  {@const shown = every ? openGroups(block, at) : groups}
  {#if shown !== null}{@render opened(shown, pass)}{/if}
{/snippet}

<!-- What a loop wrote at its own entries (#2947), on its row where it falls: its box alone, or the groups with it. -->
{#snippet ownAt(groups: StepGroups | null | undefined)}
  {#if groups}
    <tr class="tf-sbs-own">
      <td colspan="7">
        {#if keptOnly(groups)}<TfLoopBox rows={keptRows(groups.kept)} {hrefOf} />{:else}<TfStepGroups {groups} {item} {hrefOf} own />{/if}
      </td>
    </tr>
  {/if}
{/snippet}

{#snippet pill(name: string, on: boolean, words: string, title: string)}
  <button type="button" aria-pressed={on} {title} onclick={() => switches.set(name, !on)}>{words}</button>
{/snippet}
