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
  reads only while it is shown: opened ahead of its first press, or kept hidden, it sends the source nothing and draws
  its address from the mirror (#2738). An address never read opens from the mirror at once, as of the last sync, and
  offers no write until the source has answered; one read since the source's items last changed opens from that read.
  A table's rows past what the mirror keeps are read from the source as the reader nears its end (#2747).
  While
  shown it is watched (`watch.svelte.ts`, #2742, ADR-0067): read again one pace after the last answer, `R` and `⌘R` read
  now, `L` pauses, and the *Live* control in its head says the pace; shown again after the pace it reads once. A read
  replaces only what changed, and never a section that holds a field the reader is typing in. A table's row opens its
  address, and there `J` and `K` step through the rows of the list it was opened from and `Esc` goes back to it
  (`walk.svelte.ts`, #2733).

  A write the page offers (#2748) is a source action, pressed in the head's toolbar or on a table's row. It goes through
  the write queue as every write does: one that declares a dialog asks first, one that declares none goes at once. Its
  echo stands where it was pressed, *queued*, then *sent*, and goes when a read asked after it was sent lands; once it
  has landed the page is read every 2 s for 20 s, as a person's reads (`watch.svelte.ts`). It targets the item the
  action or its row names, and otherwise the address it is pressed on (#2749): a channel, a check, the page itself, which
  the adapter need not sync to hang a button on. Such a write carries the address, and its echo is found by the address
  and the place it was pressed, the head or its row. With the source's *Ask before every write* on (#2750,
  `asks.svelte.ts`), an action that declares no dialog asks first too, in a sentence built from its name and its
  target's title that names the source; one that declares a dialog asks in the adapter's sentence, once, either way.

  Beside it stands the page's rail (#2735, `rail.svelte.ts`): every source that fills the role a top row, each with the
  rows its own adapter answered, the row whose address the page stands on picked. Each source's rail is drawn from the
  mirror first (#2739), so after a restart the tree stands before any source answers; a shut source is read nothing of
  and keeps the counts of its last sync. Builds' rail: it drags in width, and under 900 px folds behind its bar.
-->
<script module lang="ts">
  import { submitWrite } from "../../ipc/entity";
  import { pageCatchUp, pageHeld, pageOlder, pageRail, pageRailDrawn, pageRows, pageView, type QueuedWrite, type WriteOpPayload } from "../../ipc/sources";
  import type { CatchUpPorts } from "./catch-up";
  import type { LeftOutPorts } from "./left-out.svelte";
  import type { OlderPorts } from "./older.svelte";
  import type { RailPorts } from "./rail.svelte";
  import type { PageReadPorts } from "./reads.svelte";

  /** The page's reads, and the write queue its actions go through (#2748), injectable so a test needs no bridge. */
  export type AdapterPagePorts = PageReadPorts & RailPorts & OlderPorts & CatchUpPorts & LeftOutPorts & { submitWrite: (payload: WriteOpPayload) => Promise<QueuedWrite> };

  const BRIDGE: AdapterPagePorts = { pageView, pageHeld, pageRail, pageRailDrawn, pageOlder, pageCatchUp, pageRows, submitWrite: (payload) => submitWrite(payload) };
</script>

<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { PageAddress, ViewAction } from "../../ipc/entity";
  import { ipcErrorMessage } from "../../ipc";
  import TfBlocks, { type ActOn, type BlockHost } from "../blocks/TfBlocks.svelte";
  import TfEntityAction from "../TfEntityAction.svelte";
  import { askSentence, asksFirst } from "./asks.svelte";
  import { actionName, actionPayload, opensDialog } from "../../detail/view/actions";
  import { echoedEntities, echoesOn, echoWrite, settleEchoes, type Echo } from "../queued.svelte";
  import { toastQueued } from "../../shell/queued-toast";
  import { push } from "../../shell/toasts.svelte";
  import { pageCrumbs } from "../blocks/page-head";
  import { openerName, type EscTarget } from "../escape";
  import { parseTfHash } from "../route";
  import TfCrumbs, { type Crumb } from "../TfCrumbs.svelte";
  import { addressTarget, ON_ITEM, pageHash, readPagePlace, readShows, withAddress, withState, type ViewState } from "./address";
  import { replaceAddress } from "../opener";
  import TfHeldNote from "../TfHeldNote.svelte";
  import { inTextField } from "../../shell/keys";
  import { pageVisible } from "../kept-pages.svelte";
  import { parentPage } from "../page-name.svelte";
  import { installedPage } from "./pages.svelte";
  import { heldBlock, PageReads } from "./reads.svelte";
  import { OlderRows } from "./older.svelte";
  import { LeftOut } from "./left-out.svelte";
  import { CatchUp, keysOnScreen, seenRows } from "./catch-up";
  import { PageRails, pickedLine, railBehind, RailMemory, railTree } from "./rail.svelte";
  import TfPageRail from "./TfPageRail.svelte";
  import TfKeepDialog from "./TfKeepDialog.svelte";
  import TfRailBar from "../TfRailBar.svelte";
  import TfScroller from "../TfScroller.svelte";
  import TfSideEdge from "../TfSideEdge.svelte";
  import { sideWidth } from "../side-width.svelte";
  import { currentWalk, settleWalk, startWalk, stepWalk, walkAt } from "./walk.svelte";
  import { LONGEST_WAIT_MS, PageWatch, silentSources } from "./watch.svelte";
  import { pageHead } from "./head";
  import { chosenPace, paceInForce, viewPace } from "./paces.svelte";
  import TfLive from "./TfLive.svelte";
  import { pageRefresh } from "../page-refresh.svelte";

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

  /**
   * The fields the reader typed into and has not left: a read keeps the block that holds one as drawn, and the rest of
   * its section lands (`landOver`). A field in no block keeps its whole section. A field no longer drawn holds nothing.
   */
  const typing = new Set<HTMLElement>();
  function unsaved(): ReadonlySet<string> {
    const ids = new Set<string>();
    for (const field of typing) {
      if (!field.isConnected) {
        typing.delete(field);
        continue;
      }
      const section = field.closest<HTMLElement>("section[data-section]");
      const id = section?.dataset["section"];
      if (section === null || id === undefined) continue;
      // Its block's place, through every arrangement that holds it (#2731), outermost first.
      const at: number[] = [];
      for (let box = field.closest<HTMLElement>("[data-block]"); box !== null && section.contains(box); box = box.parentElement?.closest<HTMLElement>("[data-block]") ?? null) {
        at.unshift(Number(box.dataset["block"]));
      }
      ids.add(at.length === 0 ? id : heldBlock(id, ...at));
    }
    return ids;
  }
  function typed(event: Event) {
    if (event.target instanceof HTMLElement && inTextField(event.target)) typing.add(event.target);
  }
  function left(event: FocusEvent) {
    if (event.target instanceof HTMLElement) typing.delete(event.target);
  }

  /** What the page draws, from the held answer and the source (`reads.svelte.ts`). */
  const reads = new PageReads(untrack(() => ports), unsaved);

  /**
   * The address to read, as its source and its address in one string: a new route that names the same address (the
   * sections list moved, a kept page shown again) is the same string, and tells the read nothing.
   */
  const asking = $derived(page === undefined || source === undefined ? null : JSON.stringify([source.id, { page: page.role, path: place.path, state: place.state }]));
  /** The address the watch reads, the one last started. */
  let reading: [string, PageAddress] | null = null;
  /** The watch (`watch.svelte.ts`): the address in front read again by itself while it is shown. */
  const watch = new PageWatch({
    read: (how) => {
      if (reading === null) return Promise.resolve("gone");
      // The page's echoes whose write was sent before this read was asked: its answer shows what they wrote (#2748).
      const sent = sentEchoes(addressTarget(reading[0], reading[1]));
      const [id, address] = reading;
      return reads.read(id, address, how).then((landed) => {
        if (landed === "answered") {
          settle(sent);
          // Once the answer is drawn, the rows it put on screen bring the mirror up to date (#2746), and the rows it left
          // out that a table still holds are read by their keys (#2766). The catch-up reads the rows' boxes in a task of
          // its own: inside the landing it laid out what the landing drew, a long task longer (#2771).
          void tick().then(() => {
            setTimeout(() => catchUpAfter(id, address), 0);
            askLeftOut(id, address);
          });
        }
        return landed;
      });
    },
  });
  /** The rows the page draws, whose boxes say which stand on screen. */
  let full = $state<HTMLElement | null>(null);
  /** The mirror brought up to date from what a read drew (`catch-up.ts`, #2746). */
  const catchUp = new CatchUp(untrack(() => ports));
  /**
   * After the source's answer for `address` of source `id` is drawn: its rows on screen that name an item go to the
   * backend, which refreshes those the mirror lacks or holds in another state. Nothing for an answer since replaced, or
   * one drawn from the mirror.
   */
  function catchUpAfter(id: string, address: PageAddress, answer = true) {
    const view = reads.view;
    const at = JSON.stringify([id, address]);
    if (full === null || view === null || reads.synced || reads.drawn !== at) return;
    // With the rows it left out that the source answered by their keys: their state is what changed (#2773).
    void catchUp.after(id, address.page, seenRows(view, keysOnScreen(full), (table) => leftOuts.get(table)?.answered(at) ?? [], answer));
  }
  /**
   * The rows a read left out that a table holds, read from the source by their keys (`left-out.svelte.ts`, #2766): one
   * for each table of the view, by its `id` (#2773), so each asks for its own rows and lands them in itself alone.
   */
  const leftOuts = new Map<string, LeftOut>();
  /**
   * Moves each time a table's {@link LeftOut} or {@link OlderRows} is made. Each is made where it first reads or writes,
   * never where a table only looks (`BlockHost`'s `of`, `rows`, `state`): state made inside a `$derived` is not a
   * dependency of that derived, so a table that made its {@link OlderRows} while drawing never drew the rows it read
   * later (#2775, on an address with no held answer). A look before the helper exists reads this instead, and again when
   * it is made.
   */
  let made = $state(0);
  function leftOutOf(table: string): LeftOut {
    let one = leftOuts.get(table);
    if (one === undefined) {
      leftOuts.set(table, (one = new LeftOut(untrack(() => ports), table)));
      made += 1;
    }
    return one;
  }
  /** Each watched table's rows the answer drawn left out (`BlockHost.leftOut`), by table, wherever an arrangement put it. */
  const leftTables = new Map<string, Set<() => readonly string[]>>();
  /**
   * After the source's answer for `address` of source `id` is drawn: the rows each table holds that it left out are asked
   * of the source by their keys, naming the table. Nothing for an answer since replaced, or one drawn from the mirror.
   */
  function askLeftOut(id: string, address: PageAddress) {
    const at = JSON.stringify([id, address]);
    if (reads.synced || reads.drawn !== at) return;
    for (const [table, joined] of leftTables) {
      // Once drawn, the rows answered by key go to the catch-up too (#2773), in a task of their own as the answer's do.
      void leftOutOf(table)
        .ask(at, [...new Set([...joined].flatMap((keys) => keys()))])
        .then(async (brought) => {
          if (!brought) return;
          await tick();
          setTimeout(() => catchUpAfter(id, address, false), 0);
        });
    }
  }
  /** The source's default pace, which the descriptor names (#2742). */
  const fallback = $derived(page?.pace ?? "15s");
  /** The reader's choice for the source (#2743): `null` for none, `undefined` until read. */
  const choice = $derived(source === undefined ? undefined : chosenPace(source.id));
  /** The pace in force: the view's own while it names one, else the reader's choice, else the source's default. */
  const pace = $derived(paceInForce(viewPace(reads.view), choice, fallback));
  $effect(() => {
    const now = pace.pace;
    untrack(() => watch.setPace(now));
  });
  /** Whether the window is shown: hidden, nothing is read. */
  let windowShown = $state(typeof document === "undefined" || document.visibilityState !== "hidden");
  onMount(() => {
    const seen = () => (windowShown = document.visibilityState !== "hidden");
    document.addEventListener("visibilitychange", seen);
    return () => document.removeEventListener("visibilitychange", seen);
  });
  // A new address starts blank, draws its held answer at once and is read at once, a person's read. Shown again, the
  // watch reads it once if its last read is older than the pace.
  let started: string | null = null;
  $effect(() => {
    const on = ready && visible && asking !== null;
    const shownNow = on && windowShown;
    untrack(() => {
      // Not while the window is hidden either: a new address is read once the reader can see it.
      if (shownNow && asking !== started) {
        started = asking;
        reading = JSON.parse(asking!) as [string, PageAddress];
        // `Enter` waits for its own address's answer: another address read lets it go, so it never acts on a later visit.
        if (entered !== null && entered !== asking) entered = null;
        watch.start();
      }
      watch.show(shownNow);
    });
  });
  // Opened ahead of its first press, or kept hidden, the page reads only the mirror (spec #2719, #2738): it draws its
  // address from what knobas holds, the held answer or the mirror's draw, and asks the source nothing until shown.
  $effect(() => {
    const ahead = ready && !visible && asking !== null ? asking : null;
    if (ahead === null) return;
    untrack(() => {
      if (reads.drawn === ahead || ahead === started) return;
      const [id, address] = JSON.parse(ahead) as [string, PageAddress];
      reads.draw(id, address);
    });
  });
  /** The rows of the drawn address's tables past what the mirror keeps, read from the source (#2747), by table (#2773). */
  const olders = new Map<string, OlderRows>();
  function olderOf(table: string): OlderRows {
    let one = olders.get(table);
    if (one === undefined) {
      olders.set(table, (one = new OlderRows(untrack(() => ports), table)));
      made += 1;
    }
    return one;
  }
  /** A table's {@link OlderRows} or {@link LeftOut} where it has one, without making it: what a table's look reads. */
  function lookIn<T>(helpers: Map<string, T>, table: string): T | undefined {
    void made;
    return helpers.get(table);
  }
  onMount(() => () => {
    watch.stop();
    reads.stop();
    for (const one of olders.values()) one.stop();
    for (const one of leftOuts.values()) one.stop();
  });
  // ⌘R reads now while the page is shown (#2156's registry): the page's *Refresh* is its *Live* control.
  $effect(() => {
    if (ready && visible && asking !== null) return untrack(() => pageRefresh.add({ kind: "detail", press: () => watch.press() }));
  });

  // ---- the rail (#2735): every source a top row, each source's rows its own adapter's answer ----
  const rails = new PageRails(untrack(() => ports));
  const memory = new RailMemory(untrack(() => section));
  const railSources = $derived((page?.sources ?? []).map((one) => ({ id: one.id, name: one.display_name })));
  /** The role and every source of the page, in one string: the page reads each open source's rail as it is shown. */
  const railAsking = $derived(page === undefined ? null : JSON.stringify([page.role, railSources.map((one) => one.id)]));
  // Every source's rail is drawn from the mirror first, shown or not (#2739): after a restart the tree stands before any
  // source answers, and a shut source keeps the counts of its last sync. It asks the sources nothing.
  $effect(() => {
    if (!ready || railAsking === null) return;
    const [role, ids] = JSON.parse(railAsking) as [string, string[]];
    untrack(() => {
      for (const id of ids) rails.draw(id, role);
    });
  });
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
      const closed = shut.filter((id) => !shutBefore.includes(id));
      shutBefore = shut;
      if (!ready || page === undefined) return;
      // Shut, a source shows the counts of its last sync again, and is read nothing of (#2739), so nothing says it does
      // not answer (#2770).
      for (const id of closed) {
        rails.shut(id);
        rails.draw(id, page.role, true);
      }
      if (!visible) return;
      for (const id of opened) rails.read(id, page.role);
    });
  });
  // The rail's open sources join the watch's reads (#2742): a press reads them now, a tick behind (#2744), a follow the
  // written source's in front and the rest behind (`railBehind`), and a tick
  // asks no source whose last rail read is still out. A first read leaves them to the rail's own reads above, which
  // read on a show and on an opened source; a filter changes no rail.
  onMount(() =>
    watch.join((how) => {
      if (how === "first" || page === undefined) return;
      for (const one of railSources) {
        // A follow after a write is the watch's own as much as a tick: it asks no source whose rail read is still out,
        // and a silent one only once its wait is over, which doubles with each read that failed (#2770).
        const own = how === "tick" || how === "follow";
        if (memory.isShut(one.id) || (own && (rails.reading(one.id) || !rails.due(one.id, watch.every() ?? LONGEST_WAIT_MS)))) continue;
        rails.read(one.id, page.role, railBehind(how, one.id, source?.id ?? null));
      }
    }),
  );
  const tree = $derived(railTree(section, railSources, rails.answers, memory));
  /**
   * The sources silent while this page is shown, by id with the reader's name: the page's own while its watch's reads
   * fail and it shows its last answer (#2744), and each source whose rail read failed (#2737). The status bar names them.
   */
  const silent = $derived.by(() => {
    const out = new Map<string, string>();
    if (!visible) return out;
    if (source !== undefined && watch.fails > 0) out.set(source.id, source.display_name || source.id);
    for (const id of rails.silent()) {
      const one = railSources.find((each) => each.id === id);
      if (one !== undefined) out.set(id, one.name || id);
    }
    return out;
  });
  $effect(() => {
    const now = silent;
    untrack(() => {
      for (const [id, name] of now) silentSources.set(id, name);
    });
    return () =>
      untrack(() => {
        for (const id of now.keys()) silentSources.delete(id);
      });
  });
  const railLines = $derived(tree.filter((entry) => entry.shown).map((entry) => entry.line));
  /** The parent whose *Keep finished…* dialog is open (#2753), from its rail row's menu. */
  let keeping = $state<{ source: string; parent: string; label: string } | null>(null);
  const picked = $derived(pickedLine(tree, source === undefined ? null : { source: source.id, path: place.path, state: place.state }));
  /** What the fold bar names below 900 px: the row picked, else the source. */
  const pickedName = $derived.by(() => {
    const line = railLines.find((one) => one.key === picked);
    return line?.kind === "row" ? line.label : (source?.display_name || "");
  });
  /** Below 900 px, whether the rail is unfolded under its bar. */
  let railOpen = $state(false);
  const railId = $derived(`tf-page-rail-${section}`);

  /** The page's name and its source's, which the page head's own crumbs follow. */
  const lead = $derived<Crumb[]>(
    page === undefined ? [] : [{ name: page.name }, { name: source?.display_name || sourceId || "", ...(source ? { href: pageHash(section, source.id, "") } : {}) }],
  );
  const view = $derived(reads.view);
  /** The answer opens on its own head, with the crumbs: otherwise the page draws the lead's alone. */
  const headed = $derived(pageHead(view) !== null);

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

  // ---- writes (#2748): a source action through the write queue, and its echo where it was pressed ----
  /** The surface the page's echoes are tagged with: one per page, whichever of its sources a write goes to. */
  const surface = $derived(`page:${section}`);
  /** What a write pressed on the page targets: an item, or the address it was pressed on (#2749), which it carries. */
  interface Target {
    id: string;
    address: PageAddress | null;
  }
  /** The write whose dialog is open: the action, what it targets, and where it was pressed. */
  let dialog = $state<{ action: ViewAction; target: Target; on: ActOn } | null>(null);

  /** The address in front, as the page reads it; `null` while it names no source that fills the page. */
  const here = $derived<PageAddress | null>(page === undefined || source === undefined ? null : { page: page.role, path: place.path, state: place.state });

  /**
   * What a write pressed at `on` targets: the item the action names, else the item it was pressed on, else the address
   * in front (#2749); `null` while the page stands on no source.
   */
  function targetOf(action: ViewAction, on: ActOn): Target | null {
    const item = action.entity ?? on.entity;
    if (item !== null) return { id: item, address: null };
    return here === null || source === undefined ? null : { id: addressTarget(source.id, here), address: here };
  }

  /** The kind of the echo of a write to `target` pressed at `on`: one per item, and per place for an address. */
  const echoKind = (target: Target, on: ActOn) => (target.address === null ? ON_ITEM : on.place);

  /** The source's *Ask before every write* (#2750): `undefined` until read, which asks, the safe side. */
  const asks = $derived(source === undefined ? undefined : asksFirst(source.id));
  // Read as the page draws, not at the first press, which would ask while the answer is out.
  $effect(() => void asks);

  /**
   * A press of an action the source draws enabled: its dialog where it declares one; else, with the source's *Ask
   * before every write* on, the shell's sentence as its dialog; else the write at once.
   */
  function act(action: ViewAction, on: ActOn) {
    const target = targetOf(action, on);
    if (target === null || source === undefined) return;
    if (opensDialog(action)) dialog = { action, target, on };
    else if (asks !== false) dialog = { action: { ...action, confirm: askSentence(actionName(action.label), titleOf(on), source.display_name || source.id) }, target, on };
    else void send(action, target, on);
  }

  /** What a write pressed at `on` is called by: the row's key, else the page head's title, else the page's name. */
  function titleOf(on: ActOn): string {
    return on.title || pageHead(view)?.title || page?.name || "";
  }

  /** What the toast says was queued: *pause on reefer-89806319*. */
  function words(action: ViewAction, on: ActOn): string {
    const name = actionName(action.label).toLowerCase();
    const title = titleOf(on);
    return title === "" ? name : `${name} on ${title}`;
  }

  /** Queue the write of an action that asks nothing, as its dialog would on its primary. */
  async function send(action: ViewAction, target: Target, on: ActOn) {
    const payload = withAddress(actionPayload(action, target.id, {}), target.address);
    if (payload === null) {
      push({ text: `Could not queue ${actionName(action.label).toLowerCase()}: the answers do not make a write.`, tone: "err" });
      return;
    }
    const to = source;
    try {
      const write = await ports.submitWrite(payload);
      toastQueued(words(action, on), to, { write });
      echo(action, target, on, write);
    } catch (cause) {
      push({ text: `Could not queue the write: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /**
   * A write queued on `target`: its echo, followed through the queue (held or refused takes it back with a toast), and
   * once it has landed the page is read every 2 s for 20 s, so the state it set shows without waiting for the pace.
   */
  function echo(action: ViewAction, target: Target, on: ActOn, write: QueuedWrite) {
    const name = actionName(action.label);
    echoWrite(target.id, echoKind(target, on), name, { write, surface, source: source?.id ?? null, following: { name }, onsent: () => watch.follow() });
    if (write.state === "sent") watch.follow();
  }

  /**
   * The words of the echo standing at `on`: the newest of this page's on the item the place is, or its actions name, or,
   * for an action that names none, on the address in front where it was pressed.
   */
  function echoAt(actions: readonly ViewAction[], on: ActOn): string | null {
    const targets = new Map<string, Target>();
    for (const action of actions.length === 0 ? [null] : actions) {
      const target = action === null ? (on.entity === null ? null : { id: on.entity, address: null }) : targetOf(action, on);
      if (target !== null) targets.set(`${target.id}\u0000${echoKind(target, on)}`, target);
    }
    for (const target of targets.values()) {
      const mine = echoesOn(target.id, echoKind(target, on))
        .filter((one: Echo) => one.surface === surface)
        .at(-1);
      if (mine !== undefined) return `${mine.text} ${mine.state}`;
    }
    return null;
  }

  /**
   * The writes of this page's echoes already sent that a read of the address targeted `here` shows: every one on an
   * item, and one on an address only where it is this address, since a read of another place shows nothing of it.
   */
  function sentEchoes(here: string): Set<number> {
    const sent = new Set<number>();
    for (const entity of untrack(echoedEntities)) {
      for (const one of untrack(() => echoesOn(entity))) {
        if (readShows(one.kind, entity, here) && one.surface === surface && one.state === "sent" && one.write !== null) sent.add(one.write);
      }
    }
    return sent;
  }

  /** A read asked after `sent` went landed: their echoes go, the read shows the state itself. */
  function settle(sent: ReadonlySet<number>) {
    if (sent.size === 0) return;
    for (const entity of echoedEntities()) settleEchoes(entity, (one) => one.write !== null && sent.has(one.write));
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
    // The filters narrow the view's list, its table that names no `id` (#2773): a table named apart takes no `Enter`.
    entered: (table) => {
      if (table !== "" || entered === null || entered !== reads.drawn) return false;
      entered = null;
      return true;
    },
    act,
    echo: echoAt,
    openRow: (rows, at, table) => {
      const row = rows[at];
      if (page === undefined || source === undefined || row === undefined) return;
      // The list is called what the shell calls its address, as it is when it is the opener `Esc` steps back to.
      startWalk(
        { section, source: source.id, list: location.hash, name: openerName(parseTfHash(location.hash), null), rows, at, table },
        pageHash(section, source.id, row.path),
      );
    },
    leftRow: (table) => {
      const walk = currentWalk();
      return walk !== null && walk.list === location.hash && (walk.table ?? "") === table ? (walk.rows[walk.at]?.key ?? null) : null;
    },
    live,
    drawn: () => reads.drawn,
    synced: () => reads.synced,
    leftOut: {
      join: (table, keys) => {
        let joined = leftTables.get(table);
        if (joined === undefined) leftTables.set(table, (joined = new Set()));
        joined.add(keys);
        return () => joined.delete(keys);
      },
      of: (table, key) => lookIn(leftOuts, table)?.of(reads.drawn, key),
    },
    // Nothing is read past a table drawn from the mirror (#2738): its few rows end where the source's own table does not.
    older: {
      rows: (table) => lookIn(olders, table)?.rows(reads.drawn) ?? [],
      state: (table) => (reads.synced ? "waiting" : (lookIn(olders, table)?.state(reads.drawn) ?? "more")),
      more: (table, before) => {
        if (reads.drawn !== null && !reads.synced) olderOf(table).more(reads.drawn, before);
      },
    },
  };
  /**
   * The host of every block but the page head (#2770): the Live control stands once, in the head or in the page's own
   * bar, so a page head the adapter put anywhere else, which `Source::page_view` does not allow, draws none of its own.
   */
  const below: BlockHost = {
    ...host,
    get place() {
      return { lead, back };
    },
    live: undefined,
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
      const key = event.key.toLowerCase();
      if (!["j", "k", "r", "l"].includes(key) || !shown()) return;
      // A held `R` or `L` is one press; a held `J` or `K` walks on, as before.
      if (event.repeat && (key === "r" || key === "l")) return;
      const at = document.activeElement;
      if (at instanceof HTMLElement && (inTextField(at) || at.closest(".tf-dialog, select, [role='menu']") !== null)) return;
      // `R` reads now and `L` pauses or goes on (ADR-0067): the address in front, and nothing else.
      if (key === "r" || key === "l") {
        if (asking === null) return;
        event.preventDefault();
        if (key === "r") watch.press();
        else watch.toggle();
        return;
      }
      const on = walk;
      if (on === null) return;
      event.preventDefault();
      stepWalk(key === "j" ? 1 : -1, (row) => pageHash(on.section, on.source, row.path));
    };
    window.addEventListener("keydown", onkey);
    return () => window.removeEventListener("keydown", onkey);
  });
</script>

{#snippet live()}<TfLive
    {watch}
    source={source?.display_name || sourceId || ""}
    sourceId={source?.id ?? sourceId ?? ""}
    {fallback}
    choice={choice ?? null}
    own={pace.whose === "view" ? pace.pace : null}
  />{/snippet}

<div class="tf-pv" class:tf-rail-shut={!railOpen} {@attach sideWidth("page-rail")}>
  <TfSideEdge side="page-rail" />
  <TfRailBar label="Scope" value={pickedName} open={railOpen} controls={railId} onpress={() => (railOpen = !railOpen)} onclose={() => (railOpen = false)} />
  <TfPageRail id={railId} name={page?.name ?? ""} lines={railLines} {picked} {memory} onpick={() => (railOpen = false)} onkeep={(row) => (keeping = row.entity === null ? null : { source: row.source, parent: row.entity, label: row.label })} />
  <TfScroller class="tf-bmain">
    <div class="tf-full" oninput={typed} onfocusout={left} bind:this={full}>
      {#if !headed}<TfCrumbs parts={pageCrumbs(lead, [], () => null)} {back} />{/if}
      {#if page !== undefined && source === undefined}
        <p class="tf-cfail">No enabled source called {sourceId} fills {page.name}.</p>
      {:else if view === null && reads.failed !== null}
        <!-- Nothing drawn and the source silent: the watch still asks again, so its control says when (#2744). -->
        <div class="tf-acts tf-live-bar">{@render live()}</div>
        <p class="tf-cfail">{source?.display_name || sourceId} could not be read: {reads.failed}</p>
      {:else if reads.none}
        <p class="tf-cfail">{source?.display_name || sourceId} has no page {page?.name}.</p>
      {:else if view !== null}
        <!-- The held line under the head (ADR-0042): from when what is drawn is, and that the source is read behind it, or why it did not answer. -->
        {@const note = { heldAt: reads.heldAt, source: source?.display_name || sourceId || "", failed: reads.failed, synced: reads.synced }}
        {#if !headed}<div class="tf-acts tf-live-bar">{@render live()}</div><TfHeldNote {...note} />{/if}
        {#each view.sections.filter((one) => !one.deferred) as shown, n (shown.id)}
          <section aria-label={shown.title} data-section={shown.id}>
            <!-- Each block in a box that draws nothing (`display: contents`), so a read can keep the one that holds a field the reader is typing in. -->
            {#each shown.blocks as block, b (b)}
              <div class="tf-blk" data-block={b}><TfBlocks blocks={[block]} host={b === 0 && n === 0 && headed ? host : below} /></div>
              {#if b === 0 && n === 0 && headed}<TfHeldNote {...note} />{/if}
            {/each}
          </section>
        {/each}
      {/if}
    </div>
  </TfScroller>
</div>
{#if keeping !== null}
  <TfKeepDialog source={keeping.source} parent={keeping.parent} label={keeping.label} onclose={() => (keeping = null)} />
{/if}

{#if dialog !== null}
  {@const open = dialog}
  {@const name = actionName(open.action.label)}
  <!-- The dialog the source declares (ADR-0020 rule 4), the detail's: it queues the write, and the echo stands where it was pressed. -->
  <TfEntityAction
    action={open.action}
    entityId={open.target.id}
    address={open.target.address}
    title="{name} on {titleOf(open.on)}"
    what={words(open.action, open.on)}
    source={source ?? null}
    submitWrite={ports.submitWrite}
    onqueued={(write) => echo(open.action, open.target, open.on, write)}
    onclose={() => (dialog = null)}
  />
{/if}
