<!--
  An adapter page (spec #2719, #2726, ADR-0066): the page a custom role's adapter brings, at one of its addresses
  (`address.ts`). knobas asks the address's source for its view, live, and draws what it answers with the one renderer
  of a source view (`../blocks/TfBlocks.svelte`): a page head first, then the rest. The adapter composes the page and
  never draws.

  The answer is one source's: the backend answers per source, and nothing here filters a row by source. The page's
  name and the source's lead the crumbs, so an adapter names neither. An address knobas could not read draws those
  crumbs and a line that says why; an address the adapter does not know is the adapter's own answer, drawn as any.
  The view state is empty until #2729 keeps it in the address. A write the page offers is drawn disabled until knobas
  sends a page's writes (`unsent.ts`). A table's row opens its address, and there `J` and `K` step through the rows of
  the list it was opened from and `Esc` goes back to it (`walk.svelte.ts`, #2733).
-->
<script module lang="ts">
  import { pageView } from "../../ipc/sources";
  import type { PageAddress, SourceView } from "../../ipc/entity";

  /** The page's one read, injectable so a test needs no bridge. */
  export interface AdapterPagePorts {
    pageView: (sourceId: string, address: PageAddress) => Promise<SourceView | null>;
  }

  const BRIDGE: AdapterPagePorts = { pageView };
</script>

<script lang="ts">
  import { ipcErrorMessage } from "../../ipc";
  import TfBlocks, { type BlockHost } from "../blocks/TfBlocks.svelte";
  import { pageCrumbs } from "../blocks/page-head";
  import { openerName, type EscTarget } from "../escape";
  import { parseTfHash } from "../route";
  import TfCrumbs, { type Crumb } from "../TfCrumbs.svelte";
  import { pageHash, readPagePlace } from "./address";
  import { onMount, untrack } from "svelte";

  import { inTextField } from "../../shell/keys";
  import { pageVisible } from "../kept-pages.svelte";
  import { parentPage } from "../page-name.svelte";
  import { installedPage } from "./pages.svelte";
  import { unsent } from "./unsent";
  import { currentWalk, settleWalk, startWalk, stepWalk, walkAt } from "./walk.svelte";

  let {
    section,
    rest,
    ready,
    back = null,
    ports = BRIDGE,
  }: {
    /** The page's section id. */
    section: string;
    /** What follows the page in the address: the source, then the adapter's path. */
    rest: readonly string[];
    ready: boolean;
    /** Where `Esc` goes, which the breadcrumb's hint names; `null` where it does nothing (#2228). */
    back?: EscTarget | null;
    ports?: AdapterPagePorts;
  } = $props();

  const page = $derived(installedPage(section));
  const place = $derived(readPagePlace(rest));
  /** The source the address names, else the page's first; `undefined` for one that fills no more. */
  const sourceId = $derived(place.source ?? page?.sources[0]?.id ?? null);
  const source = $derived(page?.sources.find((one) => one.id === sourceId));

  /** What the source answered: its view, no page, or why it could not be read; `undefined` until it answers. */
  type Answer = { view: SourceView } | { none: true } | { failed: string };
  let answer = $state.raw<Answer | undefined>(undefined);

  $effect(() => {
    if (!ready || page === undefined || source === undefined) return;
    const [id, address] = [source.id, { page: page.role, path: place.path, state: {} }];
    let live = true;
    answer = undefined;
    ports.pageView(id, address).then(
      (view) => live && (answer = view === null ? { none: true } : { view: unsent(view) }),
      (error: unknown) => live && (answer = { failed: ipcErrorMessage(error) }),
    );
    return () => {
      live = false;
    };
  });

  /** The page's name and its source's, which the page head's own crumbs follow. */
  const lead = $derived<Crumb[]>(
    page === undefined ? [] : [{ name: page.name }, { name: source?.display_name ?? sourceId ?? "", ...(source ? { href: pageHash(section, source.id, "") } : {}) }],
  );
  const view = $derived(answer !== undefined && "view" in answer ? answer.view : null);
  /** The answer opens on its own head, with the crumbs: otherwise the page draws the lead's alone. */
  const headed = $derived(view?.sections[0]?.blocks[0]?.type === "page_head");

  const host: BlockHost = {
    hrefOf: (entityId) => `#/entity/${encodeURIComponent(entityId)}`,
    hrefOfPath: (path) => (source === undefined ? null : pageHash(section, source.id, path)),
    get place() {
      return { lead, back };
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

<div class="tf-full">
  {#if !headed}<TfCrumbs parts={pageCrumbs(lead, [], () => null)} {back} />{/if}
  {#if page !== undefined && source === undefined}
    <p class="tf-cfail">No enabled source called {sourceId} fills {page.name}.</p>
  {:else if answer !== undefined && "failed" in answer}
    <p class="tf-cfail">{source?.display_name} could not be read: {answer.failed}</p>
  {:else if answer !== undefined && "none" in answer}
    <p class="tf-cfail">{source?.display_name} has no page {page?.name}.</p>
  {:else if view !== null}
    {#each view.sections.filter((one) => !one.deferred) as shown (shown.id)}
      <section aria-label={shown.title}>
        <TfBlocks blocks={shown.blocks} {host} />
      </section>
    {/each}
  {/if}
</div>
