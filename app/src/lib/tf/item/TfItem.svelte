<!--
  An item's page, `#/item/<entity id>` (#1201): the block view the item's own
  source answers (ADR-0020), for an item whose kind no surface draws. That is
  a custom role's item (ADR-0029): a custom role has no surface of its own, and
  its view opens when one of its items is opened.

  The page draws its sections' blocks with the one renderer of a source view
  (`../blocks/TfBlocks.svelte`, #2723), and the mirror's text as a text block
  through it. A deferred section is read when the reader opens it (ADR-0020
  rule 3). A source with no view for the kind draws the mirror's text with no
  line; a failed read draws it under a line naming the failure (rule 2). The
  payload is never read (ADR-0007).

  Its writes are source actions (#1194, #1407): every write a custom role has
  is one. The view's actions are the header's toolbar, an `actions` block is
  the same buttons where it stands, and each opens the shared action dialog,
  which queues the write. A table row's action targets the item it names, else
  the row's, and only then the detail's item; a table whose rows carry a
  bulk-able action draws pick boxes, and its bar's bulk asks in the adapter
  page's words and queues one write for each item in one command (ADR-0020,
  #2811). Each write echoes where it was pressed, *Pause queued* then *Pause sent*, as on an adapter page: a write to an
  item the action or its row names on that item's row, and one that falls back to the detail's item by the place it was
  pressed, its row, or the header, where the echo stands after the title (#2812). It goes once a read of the view asked
  after the write was sent lands as a read made since: the read on opening, *Refresh*'s, the read after `view:fresh`,
  and the read when the write's refresh or its source's run ends (`watchEchoes`).
-->
<script module lang="ts">
  import {
    entityView,
    getEntity,
    submitWrite,
    submitWrites,
    type EntityDetail,
    type ShownView,
    type SourceView,
    type ViewAction,
    type ViewSection,
  } from "../../ipc/entity";
  import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
  import { openLink } from "../../shell/external-links";
  import type { WriteFollower } from "../../shell/follow-write";
  import type { EchoListen } from "../queued.svelte";
  import { openKey } from "../page-open.svelte";
  import { DETAIL_REFRESH_BRIDGE, type DetailRefreshPorts } from "../refresh.svelte";

  /** The page's two reads, the write queue its actions queue through, and its *Refresh* (#2107). */
  export interface ItemPorts {
    getEntity: (entityId: string) => Promise<EntityDetail>;
    entityView: (entityId: string, section: string | null) => Promise<ShownView | SourceView | null>;
    submitWrite: (payload: WriteOpPayload) => Promise<QueuedWrite>;
    /** Several writes queued in one command, in the order given, all or none (#2797): a bulk's (#2811). */
    submitWrites: (payloads: WriteOpPayload[]) => Promise<QueuedWrite[]>;
    refresh?: DetailRefreshPorts;
    /** The bridge's `listen`, for the reads its echoes wait on (#2812); Tauri's when omitted. */
    listen?: EchoListen;
    /** What follows a queued write to *sent*, or takes its echo back; the shell's when omitted. */
    follower?: WriteFollower;
  }

  const BRIDGE: ItemPorts = {
    getEntity,
    entityView,
    submitWrite: (payload) => submitWrite(payload),
    submitWrites: (payloads) => submitWrites(payloads),
    refresh: DETAIL_REFRESH_BRIDGE,
  };
</script>

<script lang="ts">
  import { ipcErrorMessage, isIpcError } from "../../ipc";
  import TfNothingHere from "../TfNothingHere.svelte";
  import { actionName, actionPayload } from "../../detail/view/actions";
  import { bulkAsk, bulkQueued, namedItems, namedWrites } from "../blocks/bulk";
  import { toastQueued } from "../../shell/queued-toast";
  import type { EscTarget } from "../escape";
  import TfCrumbs from "../TfCrumbs.svelte";
  import TfEntityAction from "../TfEntityAction.svelte";
  import TfDetailBanners from "../TfDetailBanners.svelte";
  import TfDetailRefresh from "../TfDetailRefresh.svelte";
  import { createDetailRefresh } from "../refresh.svelte";
  import { untrack } from "svelte";
  import TfBlocks, { inHeaderOrder, type ActOn, type BlockHost, type BulkItem } from "../blocks/TfBlocks.svelte";
  import TfActionButtons from "../blocks/TfActionButtons.svelte";
  import TfHeldNote from "../TfHeldNote.svelte";
  import { onViewFresh } from "../repo/view-fresh.svelte";
  import { itemPageHash } from "../adapter-page/pages.svelte";
  import { replaceAddress } from "../opener";
  import TfStateChip from "../TfStateChip.svelte";
  import { echoWords, echoWrite, sentOn, settleSent, watchEchoes } from "../queued.svelte";
  import { ON_ITEM, readShows } from "../adapter-page/address";

  let {
    id,
    ready,
    back = null,
    ports = BRIDGE,
  }: {
    id: string;
    ready: boolean;
    /** Where `Esc` goes, which the breadcrumb's hint names; `null` where it does nothing (#2228). */
    back?: EscTarget | null;
    ports?: ItemPorts;
  } = $props();

  let detail = $state<EntityDetail | null>(null);
  let failed = $state<string | null>(null);
  /** The read failed because no such item is held. */
  let notHeld = $state(false);
  /** `undefined` until the view answers; `null` when the source draws nothing for the kind. */
  let view = $state<ShownView | SourceView | null | undefined>(undefined);
  /** Why the source did not answer the read behind a view drawn from what knobas held (ADR-0042). */
  let heldFailed = $state<string | null>(null);
  let viewFailed = $state<string | null>(null);
  /** A deferred section's read, once the reader opened it. */
  type Opened = { section: ViewSection } | { failed: string };
  /** Deferred sections read so far, by id. */
  let opened = $state<Record<string, Opened>>({});
  /** The header's *Refresh* or *Sync now* (#2107). */
  const refresh = createDetailRefresh(untrack(() => ports.refresh));

  $effect(() => {
    if (!ready) return;
    const entity = id;
    let live = true;
    detail = null;
    failed = null;
    view = undefined;
    viewFailed = null;
    opened = {};
    shown = null;
    bulkOpen = null;
    untrack(() => refresh.reset());
    ports.getEntity(entity).then(
      (found) => {
        if (!live) return;
        // An item has one place (#2740): a link to the detail of an item its adapter's page opens goes on to the
        // page, without drawing the detail first.
        if (!goOnToPage(found, entity)) detail = found;
      },
      (error: unknown) => {
        if (!live) return;
        failed = ipcErrorMessage(error);
        notHeld = isIpcError(error) && error.code === "not_found";
      },
    );
    heldFailed = null;
    readView(entity).then(
      ({ answer, settle }) => {
        if (live) view = answer;
        settle();
      },
      (error: unknown) => {
        if (!live) return;
        view = null;
        viewFailed = ipcErrorMessage(error);
      },
    );
    return () => {
      live = false;
    };
  });

  // The pages answered after the item did (a window that starts on such a link): the drawn detail goes on to the page.
  $effect(() => {
    if (detail !== null) goOnToPage(detail, untrack(() => id));
  });

  /**
   * Put the address of `found` on its adapter's page in this entry's stead, when its kind opens there and the reader
   * still stands on its link (#2740). The entry keeps its opener, so Back and `Esc` skip the link.
   */
  function goOnToPage(found: EntityDetail, entity: string): boolean {
    const onPage = itemPageHash(found.row.entity_id, found.row.kind);
    if (onPage === null || !standsHere(entity)) return false;
    replaceAddress(onPage);
    return true;
  }

  /** Whether the window's address is still this item's page, however its id is encoded. */
  function standsHere(entity: string): boolean {
    try {
      return decodeURIComponent(location.hash) === `#/item/${entity}`;
    } catch {
      return false;
    }
  }

  /**
   * The detail and its view read again after a refresh or its source's run
   * (#2107), over what the page drew: a failed read keeps it.
   */
  async function reread() {
    const entity = id;
    const [found, read] = await Promise.allSettled([ports.getEntity(entity), readView(entity)]);
    if (entity !== id) {
      if (read.status === "fulfilled") read.value.settle();
      return;
    }
    if (found.status === "fulfilled") detail = found.value;
    if (read.status === "fulfilled") {
      view = read.value.answer;
      viewFailed = null;
      read.value.settle();
    }
  }

  // The view knobas held, read again behind it (ADR-0042).
  onViewFresh(
    () => (ready ? id : null),
    null,
    () => {
      const entity = id;
      readView(entity).then(
        ({ answer, settle }) => {
          if (entity === id) {
            view = answer;
            heldFailed = null;
          }
          settle();
        },
        () => {},
      );
    },
    untrack(() => ports.listen),
    (why) => (heldFailed = why),
  );

  /**
   * The surface every detail tags its echoes with (#2812): one for them all, as an adapter page's section is one, so an
   * item's echo stands on its row on whichever detail draws it.
   */
  const SURFACE = "item";

  /**
   * A read of `entity`'s view asked now (#2812): once it lands as a read made since, the echoes sent before it that it
   * shows go. One knobas held from before the ask (`held_at`, ADR-0042) shows nothing of them, so they stay. The caller
   * calls `settle` in the same turn as it draws `answer`, so no frame draws a row's old buttons with its echo gone
   * (`reread` waits on the item's read too).
   */
  function readView(entity: string): Promise<{ answer: ShownView | SourceView | null; settle: () => void }> {
    const sent = sentOn(SURFACE, (on, one) => readShows(one.kind, on, entity));
    const asked = Date.now();
    return ports.entityView(entity, null).then((answer) => {
      const heldAt = answer !== null && "held_at" in answer ? answer.held_at : undefined;
      const since = heldAt === undefined || Date.parse(heldAt) >= asked;
      return { answer, settle: () => since && settleSent(sent) };
    });
  }

  // The write's refresh, or a run of its source, ended: what the echoes wait for may have come (CONTEXT.md, *Echo*).
  $effect(() => untrack(() => watchEchoes(SURFACE, () => ready && void reread(), { listen: ports.listen })));

  function readDeferred(section: ViewSection) {
    const entity = id;
    ports.entityView(entity, section.id).then(
      (answer) => {
        if (entity !== id) return;
        const found = answer?.sections.find((one) => one.id === section.id);
        opened[section.id] = found ? { section: found } : { failed: "the source drew nothing for it" };
      },
      (error: unknown) => {
        if (entity === id) opened[section.id] = { failed: ipcErrorMessage(error) };
      },
    );
  }

  const kindLabel = $derived(detail === null ? "" : (detail.kind_info?.label ?? detail.row.kind));
  const actions = $derived(view?.actions ?? []);
  /** The header runs the primary first, then the others in the source's order (Controls: header order, #2288). */
  const headerActions = $derived(inHeaderOrder(actions));

  /** The write whose dialog is open: the action, the item it targets, where its echo stands, and what the dialog calls it. */
  let shown = $state<{ action: ViewAction; target: string; place: EchoPlace; title: string } | null>(null);

  /** Where the header's toolbar and an `actions` block press: the detail's own item, called by its title. */
  const HEAD: ActOn = { entity: null, title: "", place: "head" };
  /**
   * The echo of a write pressed in the header, an `actions` block or a problem block (#2812): after the title, as an
   * adapter page's head draws one, so nothing moves.
   */
  const headEcho = $derived(echoWords(SURFACE, [{ entity: id, kind: HEAD.place }, ...headerActions.map((action) => placeOf(action, HEAD))]));

  /** The item a write pressed at `on` targets (ADR-0020, 2026-12-01): the one the action names, else its row's, else the detail's. */
  const targetOf = (action: ViewAction, on: ActOn): string => action.entity ?? on.entity ?? id;

  /** Where an echo stands: the item it is on, and its kind there. */
  type EchoPlace = { entity: string; kind: string };

  /**
   * Where the echo of a write pressed at `on` stands (#2812): on the item the action or its row names, as any write to an
   * item; otherwise on the detail's item by the place it was pressed, its row or the header, as an adapter page keys a
   * write to the address in front.
   */
  function placeOf(action: ViewAction, on: ActOn): EchoPlace {
    const named = action.entity ?? on.entity;
    return named === null ? { entity: id, kind: on.place } : { entity: named, kind: ON_ITEM };
  }

  /** The words of the echo standing at `on`, of a write of one of `actions` or, for none, to the item `on` names. */
  function echoAt(actions: readonly ViewAction[], on: ActOn): string | null {
    const places = actions.length > 0 ? actions.map((action) => placeOf(action, on)) : on.entity === null ? [] : [{ entity: on.entity, kind: ON_ITEM }];
    return echoWords(SURFACE, places);
  }

  /** A write queued: its echo where it was pressed, followed to *sent* (held or refused takes it back with a toast). */
  function echo(action: ViewAction, place: EchoPlace, write: QueuedWrite) {
    const name = actionName(action.label);
    const follower = ports.follower;
    echoWrite(place.entity, place.kind, name, { write, surface: SURFACE, source: detail?.source.id ?? null, following: { name }, ...(follower ? { follower } : {}) });
  }

  /**
   * A press of an action the source draws enabled, at `on` (the buttons ask nothing for a disabled one): its dialog,
   * which asks and queues the write to what it targets (#2811).
   */
  function act(action: ViewAction, on: ActOn) {
    if (namedItems(action).length > 0) return actNamed(action);
    shown = { action, target: targetOf(action, on), place: placeOf(action, on), title: on.title || (detail?.row.title ?? "") };
  }

  /**
   * A bulk whose ask is open (#2811): the action as the bar drew it, each item's own action and target, how many were
   * picked; `null` for an action that names its items (#2801), which was not picked.
   */
  interface OpenBulk {
    action: ViewAction;
    items: { action: ViewAction; target: string; place: EchoPlace }[];
    picked: number | null;
    /** Called once the writes are queued: the table clears its picks. */
    queued: () => void;
  }
  let bulkOpen = $state<OpenBulk | null>(null);

  /**
   * A bulk pressed on a table's bar (ADR-0020, 2026-12-07): it always asks, as on an adapter page, in the shell's
   * sentence with the count and then the actions' own (`bulk.ts`).
   */
  function bulk(action: ViewAction, items: readonly BulkItem[], picked: number, queued: () => void) {
    if (items.length > 0) bulkOpen = { action, items: items.map((item) => ({ action: item.action, target: targetOf(item.action, item.on), place: placeOf(item.action, item.on) })), picked, queued };
  }

  /**
   * An action that names its items pressed (#2801): a bulk of those items as the view named them now, one write to each,
   * as on an adapter page (`writes.svelte.ts`).
   */
  function actNamed(action: ViewAction) {
    bulkOpen = { action, items: namedWrites(action).map(({ id, action: write }) => ({ action: write, target: id, place: { entity: id, kind: ON_ITEM } })), picked: null, queued: () => {} };
  }

  /**
   * A bulk confirmed with the dialog's `values`: one write for each item, queued in one command in the table's order,
   * all or none (`submit_writes`, #2797), each echoed on its own (#2812). Rejects with nothing queued; the dialog then
   * says why and stays open.
   */
  async function sendAll(open: OpenBulk, values: Record<string, string>) {
    const name = actionName(open.action.label);
    const payloads = open.items.map((item) => actionPayload(item.action, item.target, values));
    if (payloads.some((payload) => payload === null)) throw new Error(`the answers do not make a write for ${name.toLowerCase()}`);
    const written = await ports.submitWrites(payloads as WriteOpPayload[]);
    toastQueued(bulkQueued(name, open.items.length, open.picked), detail?.source);
    open.items.forEach((item, at) => {
      const write = written[at];
      if (write !== undefined) echo(item.action, item.place, write);
    });
    open.queued();
  }

  /** What the view's blocks may ask of the page: an entity row opens the item's address (#2723). */
  const blockHost: BlockHost = {
    hrefOf: (entityId) => `#/entity/${encodeURIComponent(entityId)}`,
    // A detail stands on no adapter page: a page head's places draw unlinked, under the detail's own breadcrumb.
    hrefOfPath: () => null,
    place: null,
    viewState: null,
    act,
    bulk,
    get item() {
      return id;
    },
    echo: echoAt,
    openRow: null,
    leftRow: () => null,
  };
</script>

<div class="tf-full">
  <!-- The breadcrumb names the kind (#1408): the title is the header's. -->
  {#if failed !== null}
    <TfCrumbs parts={[{ name: "Item" }]} {back} />
    {#if notHeld}
      <TfNothingHere message="knobas does not hold this. It may not have synced yet." href="#/tickets" action="All tickets" />
    {:else}
      <TfNothingHere message="This could not be read: {failed}" href="#/tickets" action="All tickets" />
    {/if}
  {:else if detail !== null}
    <TfCrumbs parts={[{ name: kindLabel }]} {back} />
    <header class="tf-fhead">
      <div>
        <h1>{detail.row.title}{#if headEcho !== null}{" "}<TfStateChip text={headEcho} tone="info" class="tf-queued-mark" />{/if}</h1>
        <div class="tf-sub">{kindLabel} · {detail.source.display_name}</div>
      </div>
      {#if detail.web_url !== null || actions.length > 0 || refresh.offer(detail) !== null}
        <div class="tf-acts">
          <TfActionButtons actions={headerActions} small={false} onpress={(action) => act(action, HEAD)} />
          {#if detail.web_url !== null}
            <a class="tf-btn tf-ghost" href={detail.web_url} title="Open in {detail.source.display_name} (O)" onclick={openLink} {@attach openKey(() => ({ url: detail?.web_url ?? null, source: detail?.source.id ?? null }))}><span class="tf-cut">Open in {detail.source.display_name}</span></a>
          {/if}
          <TfDetailRefresh {detail} {refresh} {reread} page looking />
        </div>
      {/if}
    </header>
    <TfDetailBanners {detail} {refresh} {reread} />
    <div class="tf-item-body">
      {#if view}<TfHeldNote heldAt={"held_at" in view ? view.held_at : null} source={detail.source.display_name} failed={heldFailed} />{/if}
      {#if view === undefined}
        <!-- The view has not answered yet. -->
      {:else if view === null}
        {#if viewFailed !== null}<p class="tf-cfail">Showing the mirror: {viewFailed}</p>{/if}
        {#if detail.body_text !== ""}
          <TfBlocks blocks={[{ type: "text", text: detail.body_text, markdown: false }]} host={blockHost} />
        {:else}
          <div class="tf-empty">The mirror holds no text for this {kindLabel.toLowerCase()}.</div>
        {/if}
      {:else}
        {#each view.sections as section (section.id)}
          <section aria-label={section.title}>
            <!-- One section is the item itself: its title is the page's. -->
            {#if view.sections.length > 1}<h2 class="tf-cgroup-h">{section.title}</h2>{/if}
            {#if !section.deferred}
              <TfBlocks blocks={section.blocks} host={blockHost} />
            {:else if opened[section.id] !== undefined}
              {@const read = opened[section.id]!}
              {#if "section" in read}
                <TfBlocks blocks={read.section.blocks} host={blockHost} />
              {:else}
                <p class="tf-cfail">Could not read {section.title}: {read.failed}</p>
              {/if}
            {:else}
              <button type="button" class="tf-btn tf-sm" onclick={() => readDeferred(section)}
                >Show {section.title}{section.count !== null ? ` (${section.count})` : ""}</button
              >
            {/if}
          </section>
        {/each}
      {/if}
    </div>
  {/if}
</div>

{#if shown !== null && detail !== null}
  {@const open = shown}
  {@const name = actionName(open.action.label)}
  <TfEntityAction
    action={open.action}
    entityId={open.target}
    title="{name} on {open.title}"
    what="{name.toLowerCase()} on {open.title}"
    source={detail.source}
    submitWrite={ports.submitWrite}
    onqueued={(write) => echo(open.action, open.place, write)}
    onclose={() => (shown = null)}
  />
{/if}

{#if bulkOpen !== null && detail !== null}
  {@const open = bulkOpen}
  {@const ask = bulkAsk(actionName(open.action.label), open.items.map((item) => item.action), open.picked, detail.source.display_name || detail.source.id)}
  <!-- A bulk always asks (#2811), in the adapter page's words; confirmed, its writes queue in one command. -->
  <TfEntityAction
    action={open.action}
    entityId={open.items[0]!.target}
    title={ask.title}
    what=""
    primary={ask.primary}
    source={detail.source}
    submitWrite={ports.submitWrite}
    queue={(values) => sendAll(open, values)}
    sentences={ask.sentences}
    onclose={() => (bulkOpen = null)}
  />
{/if}
