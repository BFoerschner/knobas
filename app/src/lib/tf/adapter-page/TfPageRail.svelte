<!--
  An adapter page's rail (spec #2719, #2735): one tree, each source that fills the page's role a top row named as the
  reader named it in Settings, and under it the rows its adapter answered for it (`rail.svelte.ts`). The rail of Builds
  (`.tf-pl`): one-line rows indented by depth, a fold's chevron, a mark by the tone of what is in a row, and the row
  picked drawn as the rail's pill. A press on a row with rows under it opens its address and toggles its fold (#2971),
  on a source's row shutting or opening the source, which is not read while shut; the chevron folds alone, a count opens
  its own address, and a press that opens elsewhere folds nothing. Folds and shut sources are kept per page. Up to
  three counts stand in fixed columns at a row's end (#2736), each a bubble that opens its address: the row's scope
  with that state on. A row's right-click menu is the scope's (#2753): one that is a parent of an expiring kind's items
  offers *Keep finished…*, which the page opens in the shell's dialog. One whose counts name what can be read offers
  *Mark 88 as read* (#3020), the number its bubbles draw. While a source syncs its top row has the sync's bar along its
  foot (#3004), under the name and the counts and out of the row's line, so nothing in it moves.
-->
<script module lang="ts">
  import type { Tone } from "../../ipc/entity";

  /** What a row's mark says to a reader who cannot see its colour. */
  export const MARK_WORDS: Record<Tone, string> = {
    err: "Something here failed",
    warn: "Something here waits",
    info: "Something here runs",
    ok: "All here is well",
    muted: "All here is quiet",
  };
</script>

<script lang="ts">
  import TfRunGlyph from "../builds/TfRunGlyph.svelte";
  import { glyphOf } from "../blocks/TfPlainValue.svelte";
  import type { RailLine, RailMemory } from "./rail.svelte";
  import { menuThing } from "../context/thing";
  import TfProgress from "../TfProgress.svelte";
  import { syncRuns, walkOfAll, type SyncRuns } from "../sync-runs.svelte";

  type Row = Extract<RailLine, { kind: "row" }>;

  let {
    id,
    name,
    lines,
    picked,
    memory,
    onpick,
    onkeep,
    onmark,
    syncs = syncRuns,
  }: {
    /** The rail's element id, which the fold bar controls below 900 px. */
    id: string;
    /** The page's name, which the rail is called by. */
    name: string;
    /** The lines drawn, in order. */
    lines: readonly RailLine[];
    /** The key of the row picked, drawn as the pill. */
    picked: string | null;
    /** The folds and shut sources: a source opened again is read again by the page. */
    memory: RailMemory;
    /** A row's address was pressed: below 900 px the rail folds behind its bar. */
    onpick: () => void;
    /** *Keep finished…* on a row that is a parent (#2753): the page opens its dialog. */
    onkeep: (row: Row) => void;
    /** *Mark … as read* on a row whose counts can be read (#3020). */
    onmark: (row: Row) => void;
    /** The syncs under way, read once for the window. */
    syncs?: Pick<SyncRuns, "of">;
  } = $props();

  function fold(line: Extract<RailLine, { kind: "row" }>) {
    if (line.open === null) return;
    if (line.top) {
      memory.setShut(line.source, line.open);
    } else {
      memory.setOpen(line.key, !line.open);
    }
  }

  /**
   * A press on a row (#2971): anywhere but its chevron and its counts it opens the row's address and toggles its fold.
   * The name is the row's link and goes its own way; a press on the row's free end goes through it, so the shell sees a
   * plain press of the link. `Enter` on the name is a click too. A press that opens elsewhere (Ctrl, ⌘, ⇧, ⌥) folds
   * nothing, and the middle button sends no click.
   */
  function press(line: Row, event: MouseEvent & { currentTarget: HTMLElement }) {
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    const at = event.target as Element;
    const name = event.currentTarget.querySelector<HTMLAnchorElement>(".tf-prl-nm");
    if (name === null || !name.contains(at)) {
      if (at.closest("button, a[href]") === null) name?.click();
      return;
    }
    fold(line);
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<nav
  {id}
  class="tf-pl tf-rail tf-prl"
  aria-label={name}
  onclick={(event) => {
    if ((event.target as Element).closest("a[href]")) onpick();
  }}
>
  <div class="tf-pl-list">
    <div class="tf-pl-rows">
      {#each lines as line (line.key)}
        {#if line.kind === "note"}
          <p class="tf-pl-note tf-prl-note">{line.text}</p>
        {:else}
          <!-- The row's keys are its name's, a link: `Enter` on it is a click, which folds as a press does. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div
            class="tf-tr tf-pi tf-prl-row tf-d{line.depth}"
            class:tf-prl-top={line.top}
            aria-current={line.key === picked ? "true" : undefined}
            data-key={line.key}
            onclick={(event) => press(line, event)}
            {@attach menuThing(() => ({ kind: "scope", label: line.label, keep: line.entity === null ? null : () => onkeep(line), marks: line.marks === null ? null : { count: line.marks.count, mark: () => onmark(line) } }), { claims: true })}
          >
            {#if line.open !== null}
              <button
                type="button"
                class="tf-prl-fold"
                aria-expanded={line.open}
                aria-label={line.top ? (line.open ? `Shut ${line.label}` : `Open ${line.label}`) : line.open ? `Fold ${line.label}` : `Unfold ${line.label}`}
                onclick={() => fold(line)}
              ></button>
            {:else}
              <span class="tf-prl-gap" aria-hidden="true"></span>
            {/if}
            {#if line.tone !== null}<TfRunGlyph tone={glyphOf(line.tone)} word={MARK_WORDS[line.tone]} />{/if}
            <a class="tf-pi-nm tf-prl-nm" class:tf-fold-nm={line.top} href={line.href} aria-expanded={line.open ?? undefined}>{line.label}</a>
            <!-- Its counts in fixed columns (#2736), Builds' bubbles: each opens the row's scope with that state's pill on. -->
            <span class="tf-pl-ub tf-prl-ub"
              >{#each line.counts as cell, c (c)}{#if cell === null || cell.count <= 0}<span class="tf-ub tf-ub-0"></span>{:else}<a
                    class="tf-ub tf-ub-{cell.bubble}"
                    href={cell.href}
                    title={cell.title}
                    aria-label={cell.title}>{cell.text}</a
                  >{/if}{/each}</span
            >
            {#if line.top}
              {@const run = syncs.of(line.source)}
              {#if run !== undefined}<TfProgress {...walkOfAll([run])} label="Syncing {line.label}" row long={run.first} since={run.since} />{/if}
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  </div>
</nav>
