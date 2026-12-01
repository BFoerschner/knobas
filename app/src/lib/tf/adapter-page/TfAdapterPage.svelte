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
  page's writes (`unsent.ts`).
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
  import type { EscTarget } from "../escape";
  import TfCrumbs, { type Crumb } from "../TfCrumbs.svelte";
  import { pageHash, readPagePlace, withState } from "./address";
  import { installedPage } from "./pages.svelte";
  import { unsent } from "./unsent";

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

  /** What the source answered: its view, no page, or why it could not be read; `undefined` until it answers. */
  type Answer = { view: SourceView } | { none: true } | { failed: string };
  let answer = $state.raw<Answer | undefined>(undefined);

  /**
   * The address to read, as its source and its address in one string: a new route that names the same address (the
   * sections list moved, a kept page shown again) is the same string, and tells the read nothing.
   */
  const asking = $derived(page === undefined || source === undefined ? null : JSON.stringify([source.id, { page: page.role, path: place.path, state: place.state }]));
  /** The address last read: a new one starts blank, the same one read again lands over what is drawn. */
  let readAt: string | null = null;

  $effect(() => {
    if (!ready || !visible || asking === null) return;
    const [id, address] = JSON.parse(asking) as [string, PageAddress];
    let live = true;
    if (asking !== readAt) answer = undefined;
    readAt = asking;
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
    viewState: {
      values: (key) => place.state[key] ?? [],
      href: (key, values) => pageHash(section, source?.id ?? sourceId ?? "", place.path, withState(place.state, key, values)),
    },
    // Never called: every write is drawn disabled until a page's writes are sent (`unsent.ts`).
    act: () => {},
  };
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
