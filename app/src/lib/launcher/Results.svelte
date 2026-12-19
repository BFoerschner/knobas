<!--
  The grouped answer: one heading per kind, then three-cell rows (#2421).

  The group order is the **backend's** — `knobas_search::group` fixes it
  (tickets, PRs, builds, …, unknown kinds last), so a launcher that sorted its
  own groups would be a second opinion about the same question. Same for
  `label`, `plural` and `monogram`: they come off the group, which the engine
  filled from the adapter's declared `KindInfo` (§3a), never from a table here.
-->
<script lang="ts" module>
  /**
   * How many rows the frame an answer lands in draws: what the tallest list shows (*Everything*'s 840 px dialog, a
   * row 31 px), so the rows drawn a frame later are all below the fold. A row with an evidence line is taller (D10), so
   * the first frame draws more than the dialog shows, never less.
   */
  export const FIRST_FRAME_ROWS = 24;
</script>

<script lang="ts">
  import type { SearchResponse } from "../ipc";
  import { marksIn } from "./marks";
  import { clockLabel } from "../time/format";
  import { aimed } from "./aim";
  import Row from "./Row.svelte";
  import { thingOfHash } from "../tf/context/thing";
  import { entityAddress } from "../tf/address";
  import { stateWord } from "../tf/state-word";
  import { prStateOver } from "../tf/pr/pr-state.svelte";
  import { sentence } from "../tf/inbox/inbox";
  import { cellsOf, whyOf } from "./cells";
  import { authorGaps, underGaps } from "./coverage";
  import { holdsAnswer, ticketsFirst, type LauncherRow } from "./rows";
  import type { FilesGoing } from "./files-pass.svelte";
  import { thousands } from "../tf/counted";
  import TfProgress from "../tf/TfProgress.svelte";

  let {
    response,
    rows,
    selected,
    optionId,
    chordOf = () => null,
    sourceOf = () => null,
    within = null,
    filtered = false,
    titles = false,
    files = null,
    now,
    onopen,
    onhover,
  }: {
    response: SearchResponse;
    /** The clock an inbox line's time cell is read against (#2423). */
    now?: Date | undefined;
    /** The flat selectable list, so an index means the same thing everywhere. */
    rows: LauncherRow[];
    selected: number;
    /** The element id of the option at a flat-list index (#1411). */
    optionId: (index: number) => string;
    /** The chord bound to a row (#2429), drawn at its end; none when omitted. */
    chordOf?: (row: LauncherRow) => string | null;
    /** The source a row names, where its key repeats in the list (#1476); none when omitted. */
    sourceOf?: (row: LauncherRow) => string | null;
    /** The section whose filter the box is on, which an empty answer's line names. */
    within?: string | null;
    /** Whether filters narrowed the search, so an empty answer is no claim about everything. */
    filtered?: boolean;
    /** Whether the answer was asked of *Titles*, so it is names that were too many. */
    titles?: boolean;
    /** How far the files pass is, while files this answer looked through are still to read (#3004): they can't be in the list. */
    files?: FilesGoing | null;
    onopen: (row: LauncherRow) => void;
    onhover: (index: number) => void;
  } = $props();

  /** The *Go to* rows, which come first in the flat list. */
  const placeCount = $derived(rows.filter((row) => row.kind === "action").length);

  /** Where each group's hits start in the flat list. */
  const offsets = $derived.by(() => {
    const out: number[] = [];
    let at = placeCount;
    for (const group of ticketsFirst(response)) {
      out.push(at);
      at += group.hits.length;
    }
    return out;
  });

  // -- an answer draws what the list shows first (the one-letter pass, 2026-11-15) --
  /**
   * The first key into an empty box takes the list from nothing to forty rows in one frame, where it shows two dozen
   * at most: about 1 ms a row of a quarter-speed main thread. In the frame the answer lands the list draws its first
   * {@link FIRST_FRAME_ROWS}, and the rest the frame after, below them: nothing drawn moves. A list that already drew
   * that many draws whole at once, so an answer that replaces a full one never takes rows away for a frame.
   */
  /** The answer every row of which has drawn; until the frame after an answer lands, the one before it. */
  let wholeAnswer = $state.raw<SearchResponse | null>(null);
  /** How many rows the list drew when the last answer drew whole. */
  let drewWhole = 0;
  const firstRowsOnly = $derived(response !== wholeAnswer && drewWhole < FIRST_FRAME_ROWS);
  $effect(() => {
    const answer = response;
    if (answer === wholeAnswer) return;
    // After the frame that draws the first rows has painted: a task queued from inside the frame's callback.
    let task: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(
      () =>
        (task = setTimeout(() => {
          drewWhole = answer.groups.reduce((all, group) => all + group.hits.length, 0);
          wholeAnswer = answer;
        }, 0)),
    );
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(task);
    };
  });
  /** Whether the files' line has stood under this list: its room stays, so a list scrolled to its end doesn't slip as it goes. */
  let stood = $state(false);
  $effect.pre(() => {
    if (files !== null) stood = true;
  });
  /** Whether the hit at a flat-list index draws now: every one, or the first frame's share. */
  const drawsNow = (index: number) => !firstRowsOnly || index < placeCount + FIRST_FRAME_ROWS;
  /** Whether every row draws in this frame, so what stands under the last one stays there. */
  const wholeNow = $derived(drawsNow(placeCount + response.groups.reduce((all, group) => all + group.hits.length, 0) - 1));

  /**
   * The sources this query's author filter could not be asked (#141).
   *
   * Drawn above the results rather than below them: an `author:` search that
   * comes back empty is read at the top of an empty list, and an explanation
   * under the fold explains nothing.
   */
  const gaps = $derived(authorGaps(response));
  /** The same report for `under:` (#595), drawn the same way. */
  const parentGaps = $derived(underGaps(response));
</script>

{#if gaps.length > 0}
  <div class="tf-ln-gap">
    <!-- Deliberately not "not every source": that is false in the case a
         reader most needs this, `@jonas in:tc`, where the one source in scope is
         the one that cannot be asked. A heading that does not count is honest
         at one source and at five. -->
    <p class="tf-ln-gap-h">An author search cannot be answered by:</p>
    <ul>
      {#each gaps as gap (gap.sourceId)}
        <li><span class="tf-ln-gap-s">{gap.name}</span> — {gap.reason}</li>
      {/each}
    </ul>
  </div>
{/if}

{#if parentGaps.length > 0}
  <div class="tf-ln-gap">
    <p class="tf-ln-gap-h">An under: search cannot be answered by:</p>
    <ul>
      {#each parentGaps as gap (gap.sourceId)}
        <li><span class="tf-ln-gap-s">{gap.name}</span> — {gap.reason}</li>
      {/each}
    </ul>
  </div>
{/if}

<!-- Places the words name, above their answer: a name is the likeliest thing the reader is after. -->
{#if placeCount > 0}
  <div class="tf-ln-h"><span class="tf-ln-lab">Go to</span></div>
  {#each rows as row, index (row.id)}
    {#if row.kind === "action"}
      <button
        id={optionId(index)}
        class="tf-ln-opt tf-ln-go"
        class:tf-ln-on={index === selected}
        role="option"
        aria-selected={index === selected}
        onclick={() => onopen(row)}
        onpointermove={aimed(() => onhover(index))}
      >
        <span class="tf-ln-nm">{row.action.label}</span>
        <span class="tf-ln-s">{row.action.detail}</span>
      </button>
    {/if}
  {/each}
{/if}

<!-- No count on a heading (#2421): the list is quiet, and the rows are what is read. -->
{#each ticketsFirst(response) as group, g (group.kind)}
  <!-- A kind whose rows the first frame leaves for the next draws its heading with them. -->
  {#if drawsNow(offsets[g] ?? 0)}
    <div class="tf-ln-h"><span class="tf-ln-lab">{group.plural}</span></div>
  {/if}
  {#each group.hits as hit, h (hit.entity_id)}
    {@const index = (offsets[g] ?? 0) + h}
    {@const row = rows[index]}
    {#if row && drawsNow(index)}
      {@const cells = cellsOf(hit, group.label)}
      {@const state = prStateOver(hit.entity_id, hit.state ?? null)}
      <Row
        monogram={group.monogram}
        tone={state?.tone ?? null}
        kindName={state ? `${group.label}: ${stateWord(state.text)}` : group.label}
        cell={cells.cell}
        mono={cells.mono}
        title={cells.title}
        marks={marksIn(hit.marks, hit.title, cells.title)}
        why={whyOf(hit, cells.cell)}
        chord={chordOf(row)}
        source={sourceOf(row)}
        id={optionId(index)}
        selected={index === selected}
        onopen={() => onopen(row)}
        onhover={() => onhover(index)}
        thing={() => thingOfHash(entityAddress(hit.kind, hit.entity_id, hit.title))}
      />
    {/if}
  {/each}
{/each}

<!--
  The inbox's lines behind `#i` (#2423): after the engine's groups, under
  their own heading, the time as the key cell. `rows` holds them only for an
  answer the engine read as `#i`.
-->
{#if rows.some((row) => row.kind === "inbox")}
  <div class="tf-ln-h"><span class="tf-ln-lab">Inbox</span></div>
{/if}
{#each rows as row, index (row.id)}
  {#if row.kind === "inbox"}
    <Row
      monogram="IN"
      kindName="Inbox line"
      cell={clockLabel(row.item.occurred_at, now ?? new Date(), true)}
      mono
      title={sentence(row.item)}
      id={optionId(index)}
      selected={index === selected}
      onopen={() => onopen(row)}
      onhover={() => onhover(index)}
    />
  {/if}
{/each}

<!-- *Search Docs for …* (#2425): last, after every group; `rows` holds it only for a `#d` answer with words. -->
{#each rows as row, index (row.id)}
  {#if row.kind === "docs"}
    <button
      id={optionId(index)}
      class="tf-ln-opt tf-ln-go"
      class:tf-ln-on={index === selected}
      role="option"
      aria-selected={index === selected}
      onclick={() => onopen(row)}
      onpointermove={aimed(() => onhover(index))}
    >
      <span class="tf-ln-nm">Search Docs for “{row.words}”</span>
      <span class="tf-ln-s">Every space, in the Docs area</span>
    </button>
  {/if}
{/each}

{#if !holdsAnswer(rows)}
  <!-- Under any place row, so the line is about the search and not about the row above it. -->
  <p class="tf-ln-none">
    {#if within !== null}Nothing in {within} matches{:else if placeCount > 0 && !filtered}No tickets, code, builds or docs match{:else}Nothing matches{/if}
    <strong>{response.interpreted.text || "these filters"}</strong>.
  </p>
  {#each rows as row, index (row.id)}
    {#if row.kind === "widen"}
      <button
        id={optionId(index)}
        class="tf-ln-opt tf-ln-go"
        class:tf-ln-on={index === selected}
        role="option"
        aria-selected={index === selected}
        onclick={() => onopen(row)}
        onpointermove={aimed(() => onhover(index))}
      >
        <span class="tf-ln-nm">Search everything</span>
        <span class="tf-ln-s">Every field, with no filters.</span>
      </button>
    {/if}
  {/each}
{/if}

<!--
  An answer of the newest and not of the best matches says so (#3119), since the rows can't. Under every row and with the
  last of them, so it moves none. No count (#2421) and no typed word, which a corrected one would make false.
-->
{#if wholeNow && response.order === "newest"}
  <p class="tf-ln-order">
    {#if titles}Too many names match to rank them all. These are the newest of each kind.{:else}Too many items match to rank them all. Matching names come first, then the newest of each kind.{/if}
    Add a word or a filter to get the best matches.
  </p>
{/if}

<!-- Last, under every row, and only with the last of them drawn: it moves nothing as it comes. -->
{#if wholeNow && (files !== null || stood)}
  <div class="tf-ln-pass">
    {#if files !== null}
      {@const owed = files.total - files.done}
      <TfProgress done={files.done} total={files.total} label="Files read" reading="Files of {thousands(owed)} {owed === 1 ? 'repository' : 'repositories'} still to read" since={files.since} />
    {/if}
  </div>
{/if}
