<!--
  An adapter page (spec #2719, #2726, ADR-0066): the page a custom role's adapter brings, at one of its addresses
  (`address.ts`). knobas asks the address's source for its view, live, and draws what it answers with the one renderer
  of a source view (`../blocks/TfBlocks.svelte`): a page head first, then the rest. The adapter composes the page and
  never draws.

  The answer is one source's: the backend answers per source, and nothing here filters a row by source. The page's
  name and the source's lead the crumbs, so an adapter names neither. An address knobas could not read draws those
  crumbs and a line that says why; an address the adapter does not know is the adapter's own answer, drawn as any.
  The address carries its view state (#2729), which every read is handed: a tab, and later a pill or a search, is a
  link to the same address with one key changed, so Back, a reload and a pasted address restore the screen. The page
  reads only while it is shown: opened ahead of its first press, or kept hidden, it sends the source nothing, and it
  reads the address again when it is shown again. A write the page offers is drawn disabled until knobas sends a
  page's writes (`unsent.ts`). A table's row opens its address, and there `J` and `K` step through the rows of the
  list it was opened from and `Esc` goes back to it (`walk.svelte.ts`, #2733).

  Beside it stands the page's rail (#2735, `rail.svelte.ts`): every source that fills the role a top row, each with the
  rows its own adapter answered, the row whose address the page stands on picked. Builds' rail: it drags in width, and
  under 900 px folds behind its bar.
-->
<script module lang="ts">
  import { pageHeld, pageRail, pageView } from "../../ipc/sources";
  import type { RailPorts } from "./rail.svelte";
  import type { PageReadPorts } from "./reads.svelte";

  /** The page's reads, injectable so a test needs no bridge. */
  export type AdapterPagePorts = PageReadPorts & RailPorts;

  const BRIDGE: AdapterPagePorts = { pageView, pageHeld, pageRail };
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { PageAddress } from "../../ipc/entity";
  import TfBlocks, { type BlockHost } from "../blocks/TfBlocks.svelte";
  import { pageCrumbs } from "../blocks/page-head";
  import { openerName, type EscTarget } from "../escape";
  import { parseTfHash } from "../route";
  import TfCrumbs, { type Crumb } from "../TfCrumbs.svelte";
  import { pageHash, readPagePlace, withState, type ViewState } from "./address";
  import { replaceAddress } from "../opener";
  import TfHeldNote from "../TfHeldNote.svelte";
  import { inTextField } from "../../shell/keys";
  import { pageVisible } from "../kept-pages.svelte";
  import { parentPage } from "../page-name.svelte";
  import { installedPage } from "./pages.svelte";
  import { PageReads } from "./reads.svelte";
  import { PageRails, pickedLine, RailMemory, railTree } from "./rail.svelte";
  import TfPageRail from "./TfPageRail.svelte";
  import TfKeepDialog from "./TfKeepDialog.svelte";
  import TfRailBar from "../TfRailBar.svelte";
  import TfScroller from "../TfScroller.svelte";
  import TfSideEdge from "../TfSideEdge.svelte";
  import { sideWidth } from "../side-width.svelte";
  import { currentWalk, settleWalk, startWalk, stepWalk, walkAt } from "./walk.svelte";

  let {
    section,
    rest,
    query = "",
    ready,
    visible = true,
    back = null,
    ports = BRIDGE,
  }: {
    /** The page's section id. */
    section: string;
    /** What follows the page in the address: the source, then the adapter's path. */
    rest: readonly string[];
    /** The address's view state, what follows its `?` (`address.ts`). */
    query?: string;
    ready: boolean;
    /** Whether the page is the one shown: hidden (opened ahead, or kept), it reads nothing. */
    visible?: boolean;
    /** Where `Esc` goes, which the breadcrumb's hint names; `null` where it does nothing (#2228). */
    back?: EscTarget | null;
    ports?: AdapterPagePorts;
  } = $props();

  const page = $derived(installedPage(section));
  const place = $derived(readPagePlace(rest, query));
  /** The source the address names, else the page's first; `undefined` for one that fills no more. */
  const sourceId = $derived(place.source ?? page?.sources[0]?.id ?? null);
  const source = $derived(page?.sources.find((one) => one.id === sourceId));

  /** What the page draws, from the held answer and the source (`reads.svelte.ts`). */
  const reads = new PageReads(untrack(() => ports));

  /**
   * The address to read, as its source and its address in one string: a new route that names the same address (the
   * sections list moved, a kept page shown again) is the same string, and tells the read nothing.
   */
  const asking = $derived(page === undefined || source === undefined ? null : JSON.stringify([source.id, { page: page.role, path: place.path, state: place.state }]));
  // A new address starts blank and draws its held answer at once; the same one shown again is read behind what it drew.
  $effect(() => {
    if (!ready || !visible || asking === null) return;
    const [id, address] = JSON.parse(asking) as [string, PageAddress];
    // `Enter` waits for its own address's answer: another address read lets it go, so it never acts on a later visit.
    untrack(() => {
      if (entered !== null && entered !== asking) entered = null;
    });
    reads.read(id, address);
    return () => reads.stop();
  });

  // ---- the rail (#2735): every source a top row, each source's rows its own adapter's answer ----
  const rails = new PageRails(untrack(() => ports));
  const memory = new RailMemory(untrack(() => section));
  const railSources = $derived((page?.sources ?? []).map((one) => ({ id: one.id, name: one.display_name })));
  /** The role and every source of the page, in one string: the page reads each open source's rail as it is shown. */
  const railAsking = $derived(page === undefined ? null : JSON.stringify([page.role, railSources.map((one) => one.id)]));
  $effect(() => {
    if (!ready || !visible || railAsking === null) return;
    const [role, ids] = JSON.parse(railAsking) as [string, string[]];
    // A shut source reads nothing (user story 17).
    untrack(() => {
      for (const id of ids) if (!memory.isShut(id)) rails.read(id, role);
    });
    return () => rails.stop();
  });
  /** The sources shut when the rail last looked: one opened since is read, alone, and the others stand as read. */
  let shutBefore = untrack(() => memory.shut);
  $effect(() => {
    const shut = memory.shut;
    untrack(() => {
      const opened = shutBefore.filter((id) => !shut.includes(id));
      shutBefore = shut;
      if (!ready || !visible || page === undefined) return;
      for (const id of opened) rails.read(id, page.role);
    });
  });
  const tree = $derived(railTree(section, railSources, rails.answers, memory));
  const railLines = $derived(tree.filter((entry) => entry.shown).map((entry) => entry.line));
  /** The parent whose *Keep finished…* dialog is open (#2753), from its rail row's menu. */
  let keeping = $state<{ source: string; parent: string; label: string } | null>(null);
  const picked = $derived(pickedLine(tree, source === undefined ? null : { source: source.id, path: place.path, state: place.state }));
  /** What the fold bar names below 900 px: the row picked, else the source. */
  const pickedName = $derived.by(() => {
    const line = railLines.find((one) => one.key === picked);
    return line?.kind === "row" ? line.label : (source?.display_name ?? "");
  });
  /** Below 900 px, whether the rail is unfolded under its bar. */
  let railOpen = $state(false);
  const railId = $derived(`tf-page-rail-${section}`);

  /** The page's name and its source's, which the page head's own crumbs follow. */
  const lead = $derived<Crumb[]>(
    page === undefined ? [] : [{ name: page.name }, { name: source?.display_name ?? sourceId ?? "", ...(source ? { href: pageHash(section, source.id, "") } : {}) }],
  );
  const view = $derived(reads.view);
  /** The answer opens on its own head, with the crumbs: otherwise the page draws the lead's alone. */
  const headed = $derived(view?.sections[0]?.blocks[0]?.type === "page_head");

  /** The address `Enter` was pressed in a filter's search for (#2734), as `asking` spells it, until its answer is drawn. */
  let entered = $state<string | null>(null);
  // Its read failed with nothing of it drawn: the `Enter` goes with it, and a later read of the address opens nothing.
  $effect(() => {
    if (reads.failed === null) return;
    untrack(() => {
      if (entered !== null && reads.drawn !== entered) entered = null;
    });
  });

  /** Go to this address with view state `state`: a new entry, or in place of this one. */
  function go(state: ViewState, replace: boolean) {
    const to = pageHash(section, source?.id ?? sourceId ?? "", place.path, state);
    if (to === location.hash) return;
    if (replace) replaceAddress(to);
    else location.hash = to;
  }

  const host: BlockHost = {
    hrefOf: (entityId) => `#/entity/${encodeURIComponent(entityId)}`,
    hrefOfPath: (path) => (source === undefined ? null : pageHash(section, source.id, path)),
    get place() {
      return { lead, back };
    },
    viewState: {
      values: (key) => place.state[key] ?? [],
      href: (key, values) => pageHash(section, source?.id ?? sourceId ?? "", place.path, withState(place.state, key, values)),
      go: (key, values, replace = false) => go(withState(place.state, key, values), replace),
      enter: (key, values, replace = false) => {
        const state = withState(place.state, key, values);
        if (page !== undefined && source !== undefined) entered = JSON.stringify([source.id, { page: page.role, path: place.path, state }]);
        go(state, replace);
      },
    },
    entered: () => {
      if (entered === null || entered !== reads.drawn) return false;
      entered = null;
      return true;
    },
    // Never called: every write is drawn disabled until a page's writes are sent (`unsent.ts`).
    act: () => {},
    openRow: (rows, at) => {
      const row = rows[at];
      if (page === undefined || source === undefined || row === undefined) return;
      // The list is called what the shell calls its address, as it is when it is the opener `Esc` steps back to.
      startWalk(
        { section, source: source.id, list: location.hash, name: openerName(parseTfHash(location.hash), null), rows, at },
        pageHash(section, source.id, row.path),
      );
    },
    leftRow: () => {
      const walk = currentWalk();
      return walk !== null && walk.list === location.hash ? (walk.rows[walk.at]?.key ?? null) : null;
    },
  };

  /**
   * The list this address was opened from (#2733), when it was: `J` and `K` step through its rows, and `Esc` goes back
   * to it. An address reached another way (the launcher, a link) has none, and the keys do nothing.
   */
  const walk = $derived(source === undefined ? null : walkAt(section, source.id, place.path));
  const shown = pageVisible();
  // Each arrival at an address of this page settles the walk: it follows its own steps and history's, and ends on any
  // other (`settleWalk`). A page a keep-alive shows again has arrived too, at the address it kept. Untracked, as it
  // writes the walk it reads.
  const shownSource = $derived(source?.id);
  const shownPath = $derived(place.path);
  $effect(() => {
    const [id, path] = [shownSource, shownPath];
    if (id !== undefined && shown()) untrack(() => settleWalk(section, id, path, location.hash));
  });
  parentPage(() => (walk === null ? null : { hash: walk.list, name: walk.name }));

  // `J` and `K`: the next and the previous row of the list, stopping at its ends. The shell's keys, never an adapter's;
  // not in a field, a dialog or a menu, nor on a page a keep-alive holds hidden.
  onMount(() => {
    const onkey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey || event.defaultPrevented) return;
      const by = event.key === "j" ? 1 : event.key === "k" ? -1 : 0;
      const on = walk;
      if (by === 0 || !shown() || on === null) return;
      const at = document.activeElement;
      if (at instanceof HTMLElement && (inTextField(at) || at.closest(".tf-dialog, select, [role='menu']") !== null)) return;
      event.preventDefault();
      stepWalk(by, (row) => pageHash(on.section, on.source, row.path));
    };
    window.addEventListener("keydown", onkey);
    return () => window.removeEventListener("keydown", onkey);
  });
</script>

<div class="tf-pv" class:tf-rail-shut={!railOpen} {@attach sideWidth("page-rail")}>
  <TfSideEdge side="page-rail" />
  <TfRailBar label="Scope" value={pickedName} open={railOpen} controls={railId} onpress={() => (railOpen = !railOpen)} onclose={() => (railOpen = false)} />
  <TfPageRail id={railId} name={page?.name ?? ""} lines={railLines} {picked} {memory} onpick={() => (railOpen = false)} onkeep={(row) => (keeping = row.entity === null ? null : { source: row.source, parent: row.entity, label: row.label })} />
  <TfScroller class="tf-bmain">
    <div class="tf-full">
      {#if !headed}<TfCrumbs parts={pageCrumbs(lead, [], () => null)} {back} />{/if}
      {#if page !== undefined && source === undefined}
        <p class="tf-cfail">No enabled source called {sourceId} fills {page.name}.</p>
      {:else if view === null && reads.failed !== null}
        <p class="tf-cfail">{source?.display_name} could not be read: {reads.failed}</p>
      {:else if reads.none}
        <p class="tf-cfail">{source?.display_name} has no page {page?.name}.</p>
      {:else if view !== null}
        <!-- The held line under the head (ADR-0042): from when what is drawn is, and that the source is read behind it, or why it did not answer. -->
        {@const note = { heldAt: reads.heldAt, source: source?.display_name ?? sourceId ?? "", failed: reads.failed }}
        {#if !headed}<TfHeldNote {...note} />{/if}
        {#each view.sections.filter((one) => !one.deferred) as shown, n (shown.id)}
          <section aria-label={shown.title}>
            {#if n === 0 && headed}
              <TfBlocks blocks={shown.blocks.slice(0, 1)} {host} />
              <TfHeldNote {...note} />
              <TfBlocks blocks={shown.blocks.slice(1)} {host} />
            {:else}
              <TfBlocks blocks={shown.blocks} {host} />
            {/if}
          </section>
        {/each}
      {/if}
    </div>
  </TfScroller>
</div>
{#if keeping !== null}
  <TfKeepDialog source={keeping.source} parent={keeping.parent} label={keeping.label} onclose={() => (keeping = null)} />
{/if}
