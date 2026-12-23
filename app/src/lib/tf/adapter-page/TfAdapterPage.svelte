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
  (`walk.svelte.ts`, #2733). A step keeps the tab, and carries the path of the loose file a file list shows, which the
  next address's list shows again (#2846); `[` and `]` move a file list's pick.

  A write the page offers (#2748) is a source action, pressed in the head's toolbar or on a table's row. How a press
  finds its target, asks, queues and echoes is the page's one write path, `writes.svelte.ts` (#2798): this component
  hands it where the page stands and draws the dialog it opens.

  Beside it stands the page's rail (#2735, `rail.svelte.ts`): every source that fills the role a top row, each with the
  rows its own adapter answered, the row whose address the page stands on picked. Where its items can be read (#3020,
  ADR-0073) its counts are the unread ones; a press on one narrows the list to them (`unread.ts`), and arriving at an
  item's address reads it (`item-marks.svelte.ts`). Each source's rail is drawn from the
  mirror first (#2739), so after a restart the tree stands before any source answers; a shut source is read nothing of
  and keeps the counts of its last sync. Builds' rail: it drags in width, and under 900 px folds behind its bar.
-->
<script module lang="ts">
  import { pageUnread, submitWrite, submitWrites, type UnreadList } from "../../ipc/entity";
  import { kindRegistry } from "../../shell/kind-registry.svelte";
  import { kindSingular } from "../../shell/kinds";
  import { directAction, looseBytes, loosePiped, loosePipedSave, pageBranch, pageCatchUp, pageHeld, pageOlder, pageRail, pageRailDrawn, pageRows, pageView } from "../../ipc/sources";
  import type { CatchUpPorts } from "./catch-up";
  import type { LeftOutPorts } from "./left-out.svelte";
  import type { OlderPorts } from "./older.svelte";
  import type { RailPorts } from "./rail.svelte";
  import type { PageReadPorts } from "./reads.svelte";
  import type { WritePorts } from "./writes.svelte";

  /** The page's reads, and the write queue its actions go through (#2748), injectable so a test needs no bridge. */
  export type AdapterPagePorts = NarrowedReads & RailPorts & OlderPorts & CatchUpPorts & LeftOutPorts & WritePorts & LoosePorts & DirectPorts & BranchPorts;

  /** The page's reads, which take the list an address narrows to its unread items (#3020) as their last part. */
  interface NarrowedReads extends PageReadPorts {
    pageView: (...args: [...Parameters<PageReadPorts["pageView"]>, unread?: UnreadList]) => ReturnType<PageReadPorts["pageView"]>;
    pageHeld: (...args: [...Parameters<PageReadPorts["pageHeld"]>, unread?: UnreadList]) => ReturnType<PageReadPorts["pageHeld"]>;
  }

  /** A call tree's read of a row's children (#2982), on a press. */
  interface BranchPorts {
    pageBranch: typeof pageBranch;
  }

  /** A form's *Test*, sent directly (#2874). */
  interface DirectPorts {
    directAction: typeof directAction;
  }

  /** A file list's reads of a loose file (#2842): its bytes and a pipeline over them, on a press. */
  interface LoosePorts {
    looseBytes: typeof looseBytes;
    loosePiped: typeof loosePiped;
    loosePipedSave: typeof loosePipedSave;
  }

  const BRIDGE: AdapterPagePorts = { pageView, pageHeld, pageRail, pageRailDrawn, pageUnread, pageOlder, pageCatchUp, pageRows, pageBranch, looseBytes, loosePiped, loosePipedSave, directAction, submitWrite: (payload) => submitWrite(payload), submitWrites: (payloads) => submitWrites(payloads) };
</script>

<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { LooseAt, PageAddress } from "../../ipc/entity";
  import { everyBlock } from "../blocks/arrange";
  import { NotSent } from "../blocks/form";
  import TfBlocks, { type BlockHost, type DirectCall, type FileListKeys, type ReadsHost, type StepKeys } from "../blocks/TfBlocks.svelte";
  import TfModelDialog, { type ModelKeys } from "../blocks/TfModelDialog.svelte";
  import type { DirectAction } from "../../ipc/entity";
  import type { DirectReply } from "../../ipc/sources";
  import TfEntityAction from "../TfEntityAction.svelte";
  import { actionName } from "../../detail/view/actions";
  import { PageWrites } from "./writes.svelte";
  import { headHoldsSteps, pageCrumbs } from "../blocks/page-head";
  import { openerName, type EscTarget } from "../escape";
  import { parseTfHash } from "../route";
  import TfCrumbs, { type Crumb } from "../TfCrumbs.svelte";
  import { addressTarget, canonicalState, itemWord, narrowingSearch, onlyPicked, onlySearched, pageHash, readPagePlace, withState, type ViewState } from "./address";
  import { ListWords } from "../blocks/list-words.svelte";
  import { replaceAddress } from "../opener";
  import TfHeldNote from "../TfHeldNote.svelte";
  import { ipcErrorMessage } from "../../ipc";
  import { inTextField } from "../../shell/keys";
  import { push } from "../../shell/toasts.svelte";
  import { pageVisible } from "../kept-pages.svelte";
  import { parentPage } from "../page-name.svelte";
  import { installedPage } from "./pages.svelte";
  import { heldBlock, PageReads } from "./reads.svelte";
  import { addressKey } from "./remembered";
  import { OlderRows } from "./older.svelte";
  import { LeftOut } from "./left-out.svelte";
  import { CatchUp, keysOnScreen, seenRows } from "./catch-up";
  import { TreeKeep } from "../blocks/call-tree.svelte";
  import { mayBeHeld, panelKeys } from "../blocks/panel";
  import { PageRails, pickedLine, railBehind, RailMemory, railTree } from "./rail.svelte";
  import { countsAsked } from "./counts.svelte";
  import { itemMarks } from "./item-marks.svelte";
  import { NEW_KEY, newOf, railNames, unreadList, unreadUnder, withoutNew, type RowMarks } from "./unread";
  import TfPageRail from "./TfPageRail.svelte";
  import TfKeepDialog from "./TfKeepDialog.svelte";
  import TfDialog from "../settings/TfDialog.svelte";
  import TfRailBar from "../TfRailBar.svelte";
  import TfScroller from "../TfScroller.svelte";
  import TfProgress from "../TfProgress.svelte";
  import { runWords, syncRuns, walkOfAll, type SyncRuns } from "../sync-runs.svelte";
  import TfSideEdge from "../TfSideEdge.svelte";
  import { sideWidth } from "../side-width.svelte";
  import { carriedAt, carriedOn, currentWalk, settleTakenBack, settleWalk, startWalk, stayWalk, stepWalk, walkAt, walkOn } from "./walk.svelte";
  import { whenStayed } from "../leave-guard.svelte";
  import { heldInFlight, LONGEST_WAIT_MS, PageWatch, silentSources, unanswered } from "./watch.svelte";
  import { pageHead } from "./head";
  import { chosenPace, paceInForce, paceReady, viewPace } from "./paces.svelte";
  import { keepPlace, pickedView, pickView, placeAt } from "./values-views.svelte";
  import { ownSwitches, pageSwitches } from "./page-switches.svelte";
  import { viewZone } from "../../time/zone";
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
    syncs = syncRuns,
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
    /** The syncs under way, read once for the window. */
    syncs?: Pick<SyncRuns, "of">;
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
    // Not a field whose block holds its words itself (`data-own-words`): a filter that narrows what its block draws
    // (#2863), whose words are no input of the page, or a form's field (#2873), whose edit the form keeps over every read.
    // A read lands under either and takes none of their words away. The mark may stand on the block's box, for every
    // control it draws (#2913). Nor a choice: a pick is whole once made, and holds no half-typed words for a read to take.
    const field = event.target;
    if (field instanceof HTMLElement && inTextField(field) && !(field instanceof HTMLSelectElement) && field.closest("[data-own-words]") === null) typing.add(field);
  }
  function left(event: FocusEvent) {
    if (event.target instanceof HTMLElement) typing.delete(event.target);
  }

  /**
   * What the page keeps of a call tree (#2982), one per source: the folds, the branches read and the scroll, which a
   * press on a row, opening another address of the source, finds again, as does *Back*.
   */
  const trees = new Map<string, TreeKeep>();
  function treeOf(id: string): TreeKeep {
    let one = trees.get(id);
    if (one === undefined) trees.set(id, (one = new TreeKeep()));
    return one;
  }
  /**
   * `ports` with the page's reads told what the address narrows its list to (#3020): knobas' own key goes to no
   * adapter, and the backend is handed the kind, the tone and the parents of the rail row the address stands on.
   */
  let askedUnder = "null";
  function narrowedPorts(ports: AdapterPagePorts): AdapterPagePorts {
    const asked = (id: string, address: PageAddress) => {
      const under = parentsAt(id, address);
      if (addressKey(id, address) === asking) askedUnder = JSON.stringify(under);
      return [{ ...address, state: withoutNew(address.state) }, unreadList(address.state, under)] as const;
    };
    return {
      ...ports,
      pageView: (id, address, behind, signal) => {
        const [plain, unread] = asked(id, address);
        return unread === undefined ? ports.pageView(id, plain, behind, signal) : ports.pageView(id, plain, behind, signal, unread);
      },
      pageHeld: (id, address) => {
        const [plain, unread] = asked(id, address);
        return unread === undefined ? ports.pageHeld(id, plain) : ports.pageHeld(id, plain, unread);
      },
    };
  }
  /** The rail line an address of source `id` stands on, folded away or not: the scope its list is of. */
  function lineAt(id: string, path: string, state: ViewState) {
    const all = tree.map(({ line }) => ({ line, shown: true }));
    const at = pickedLine(all, { source: id, path, state: withoutNew(state) }) ?? id;
    const line = all.find((one) => one.line.key === at)?.line;
    return line?.kind === "row" ? line : null;
  }
  /** The parents that scope's items stand under; `null` for a whole source, and where no rail says them. */
  const parentsAt = (id: string, address: PageAddress): string[] | null => lineAt(id, address.path, address.state)?.marks?.parents ?? null;
  /**
   * What the page draws, from the held answer and the source (`reads.svelte.ts`). An address a row of the drawn call tree
   * leads to moves the mark at once and keeps the drawn tree across the mirror draw until the source answers (#2982, #3035).
   * An answer kept in memory is read again once the pace its view would be watched at has passed (#3058).
   */
  const reads = new PageReads(
    untrack(() => narrowedPorts(ports)),
    unsaved,
    {
      keeps: (from, to) => from[0] === to[0] && trees.get(to[0])?.leadsTo(to[1].path) === true,
      onJump: (to) => trees.get(to[0])?.mark(to[1].path),
    },
    (kept) => paceInForce(viewPace(kept), choice, fallback).pace,
  );

  /**
   * The address to read, as its source and its address in one string: a new route that names the same address (the
   * sections list moved, a kept page shown again) is the same string, and tells the read nothing.
   */
  const asking = $derived(page === undefined || source === undefined ? null : addressKey(source.id, { page: page.role, path: place.path, state: place.state }));
  /** How a press on the page finds its target, asks, queues and echoes (`writes.svelte.ts`, #2798). */
  const writes = new PageWrites(untrack(() => ports), {
    surface: () => `page:${section}`,
    source: () => source,
    here: () => here,
    title: () => pageHead(view)?.title || page?.name || "",
    follow: () => {
      // What memory keeps of the source may show what the write changed as it was: read behind when opened (#3058).
      if (source !== undefined) reads.wrote(source.id);
      watch.follow();
    },
  });
  /** The address the watch reads, the one last started. */
  let reading: [string, PageAddress] | null = null;
  /** The watch (`watch.svelte.ts`): the address in front read again by itself while it is shown. */
  const watch = new PageWatch({
    read: (how) => {
      if (reading === null) return Promise.resolve("gone");
      const [id, address] = reading;
      // The page's echoes whose write was sent before this read was asked: its answer shows what they wrote (#2748).
      const sent = writes.sentBefore(id, address);
      return reads.read(id, address, how).then((landed) => {
        if (landed === "answered") {
          writes.settle(sent);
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
    answeredAt: () => reads.answeredAt,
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
    const at = addressKey(id, address);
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
    const at = addressKey(id, address);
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
  /**
   * The view of a *values by step* block picked on this page (#2863), asked for as the page opens, ahead of its first
   * answer. Read anew on each address, so one that could not be read is asked for again.
   */
  const valuesView = $derived.by(() => {
    void asking;
    return page === undefined ? null : pickedView(page.role);
  });
  $effect(() => {
    if (ready) void valuesView;
  });
  // A new address starts blank, draws its held answer at once and is read at once, a person's read. Shown again, the
  // watch reads it once if its last read is older than the pace.
  let started: string | null = null;
  /** Whether the reader's pace choice for the active source has settled. */
  const sourcePaceReady = $derived(source === undefined ? true : paceReady(source.id));
  $effect(() => {
    const on = ready && visible && asking !== null && sourcePaceReady;
    const shownNow = on && windowShown;
    untrack(() => {
      // Not while the window is hidden either: a new address is read once the reader can see it.
      // A step opened in *Step by step* (#2942) is the page's to write: the source is asked nothing, and the watch reads on
      // what it read. Its answer draws the step the address names.
      // Nor is a change of only the words of a search that narrows the drawn list as the reader types (#2974): the list
      // narrows the rows it holds, and the source never sees the key. Both ask that the view drawn is the answer of the
      // address last read: it is the only proof the key is unread, so while a read is out the page reads when in doubt.
      const unread = started !== null && reads.drawn === started && (onlyPicked(started, asking!, reads.view) || onlySearched(started, asking!, reads.view));
      if (shownNow && asking !== started && !unread) {
        started = asking;
        reading = JSON.parse(asking!) as [string, PageAddress];
        // `Enter` waits for its own address's answer: another address read lets it go, so it never acts on a later visit.
        if (entered !== null && entered !== asking) entered = null;
        watch.start();
      }
      watch.show(shownNow);
      // A tick of a page nobody sees is called off (#3057); the watch reads once it is shown again.
      if (!shownNow) reads.hide();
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
  // `J` or `K` asked *Discard your changes?* and the reader stayed: the walk stands at the row it stood at (#2873).
  onMount(() => whenStayed(stayWalk));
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
    if (!ids.every((id) => paceReady(id))) return;
    // A shut source reads nothing (user story 17). A source set to "Only when I press R" draws its rail from the
    // mirror and only hits the source live on an explicit press (`R`).
    untrack(() => {
      for (const id of ids) {
        if (memory.isShut(id)) continue;
        if (paceInForce(null, chosenPace(id), fallback).pace === "press") continue;
        rails.read(id, role);
      }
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
      for (const id of opened) {
        if (paceInForce(null, chosenPace(id), fallback).pace === "press") rails.draw(id, page.role, true);
        else rails.read(id, page.role);
      }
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
        // A source set to "Only when I press R" is never polled by ticks (explicit `press` still refreshes it).
        const own = how === "tick" || how === "follow";
        if (how === "tick" && paceInForce(null, chosenPace(one.id), fallback).pace === "press") continue;
        if (memory.isShut(one.id) || (own && (rails.reading(one.id) || !rails.due(one.id, watch.every() ?? LONGEST_WAIT_MS)))) continue;
        rails.read(one.id, page.role, railBehind(how, one.id, source?.id ?? null));
      }
    }),
  );
  const tree = $derived(railTree(section, railSources, rails.answers, memory));

  // ---- what the reader has read (#3020, ADR-0073) ----
  /** The scope the page stands on, which *Mark all as read* marks. */
  const scopeLine = $derived(source === undefined ? null : lineAt(source.id, place.path, place.state));
  /** *Mark … as read* on what `marks` covers of source `id`. */
  function markScope(id: string, marks: RowMarks) {
    void itemMarks.mark(marks.parents === null ? { type: "source", source_id: id } : { type: "under", source_id: id, entities: marks.parents, of: marks.of });
  }
  /** What the address narrows its list to: `null` for the whole list, and for what its source's rail says can't be read. */
  const narrowedTo = $derived.by(() => {
    const of = page?.readable === true ? newOf(place.state) : null;
    const rail = source === undefined ? null : (rails.answers.get(source.id)?.rail ?? null);
    return of === null || (rail !== null && !railNames(rail, of)) ? null : of;
  });
  /** The most records a draw is handed (`PAGE_DRAW_RECORDS`). */
  const DRAWN_MOST = 1000;
  // A narrowed address opened before its rail was drawn asked for its whole source's newest. Where those are more than a
  // draw is handed, its scope's may not be among them: asked again once the rail says the scope.
  $effect(() => {
    if (narrowedTo === null || source === undefined || asking === null || reads.drawn !== asking || !visible) return;
    const under = JSON.stringify(scopeLine?.marks?.parents ?? null);
    const unread = rails.answers.get(source.id)?.rail?.unread ?? [];
    if (under === askedUnder || unreadUnder(unread, narrowedTo, null) <= DRAWN_MOST) return;
    untrack(() => watch.press());
  });
  // A mark, a sync and a refresh change the numbers beside every rail: read again alone, which asks the sources nothing.
  let numbersAsked = untrack(() => countsAsked());
  $effect(() => {
    const now = countsAsked();
    if (page?.readable !== true || !ready || now === numbersAsked) return;
    numbersAsked = now;
    const role = page.role;
    untrack(() => {
      for (const one of railSources) rails.again(one.id, role);
    });
  });
  /**
   * Arriving at an item's address reads it, once an arrival (the Fable ruling on #3020): not a tab or a pick on it, a
   * read behind it, nor a page opened ahead or kept hidden, and the window hidden and shown again is no arrival. One that
   * fails anew while it is open stays unread until the reader arrives again or marks it.
   */
  let arrivedOn: string | null = null;
  $effect(() => {
    const at = page?.readable === true && ready && visible && source !== undefined && place.path !== "" ? JSON.stringify([source.id, page.role, place.path]) : null;
    if (at !== null && !windowShown) return;
    if (at === arrivedOn) return;
    arrivedOn = at;
    if (at === null) return;
    const [id, role, path] = JSON.parse(at) as [string, string, string];
    untrack(() => void itemMarks.opened(id, { page: role, path, state: {} }));
  });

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
  const picked = $derived(pickedLine(tree, source === undefined ? null : { source: source.id, path: place.path, state: withoutNew(place.state) }));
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
  /** Every block of the view, those an arrangement holds too. */
  const drawnBlocks = () => view?.sections.flatMap((s) => s.blocks).flatMap(everyBlock) ?? [];
  /** The address drawn, where its view has one *values by step* block: of two, one place would be the other's too. */
  const valuesAt = $derived(drawnBlocks().filter((block) => block.type === "values_by_step").length === 1 ? reads.drawn : null);
  /** The picture the view drawn holds as a dialog (spec #2939, #2949), which its button in the head and `M` open. */
  const model = $derived(drawnBlocks().find((block): block is Extract<typeof block, { type: "picture" }> => block.type === "picture" && block.dialog !== undefined) ?? null);
  /**
   * Whether the model's dialog is open on the entry of history the reader stands on (#2981). Each entry keeps it beside
   * the shell's stamps (`knobasModel` in `history.state`, as Docs keeps its rail), so a step back or on opens the model
   * where the reader left it open, and a pasted address opens none. A chip pressed in the dialog carries it to the entry
   * it opens. Read and written only while the page is shown: hidden, `history.state` is another section's.
   */
  let modelOpen = $state(false);
  const MODEL_KEY = "knobasModel";
  /** The address a chip pressed in the dialog opens, until it is arrived at: its entry opens its own model. */
  let carrying: string | null = null;
  /** What the entry of history the reader stands on keeps under `key`. */
  const entryNote = (key: string): unknown => {
    const state: unknown = history.state;
    return typeof state === "object" && state !== null ? (state as Record<string, unknown>)[key] : undefined;
  };
  /** Keeps `value` under `key` in that entry, beside what else it keeps; `undefined` takes it out. */
  function noteEntry(key: string, value: unknown): void {
    if (!visible || entryNote(key) === value) return;
    const { [key]: _, ...others } = (typeof history.state === "object" && history.state !== null ? history.state : {}) as Record<string, unknown>;
    history.replaceState(value === undefined ? others : { ...others, [key]: value }, "");
  }
  const modelStamped = (): boolean => entryNote(MODEL_KEY) === true;
  function openModel(): void {
    modelOpen = true;
    noteEntry(MODEL_KEY, true);
  }
  /** `Esc`, ×, the scrim, or a press that goes to a step: the entry keeps it closed. A step through history is none of these. */
  function closeModel(): void {
    modelOpen = false;
    noteEntry(MODEL_KEY, undefined);
  }
  /**
   * The panel drawn over the whole window (#3017), by its key in the view and its place among the view's panels, and how
   * high its box stood: kept in the entry of history as the model is. A press in it opens another entry, which keeps none, so the page is drawn there as from the
   * panel itself, and a step back comes to the panel large again.
   */
  let large = $state.raw<{ panel: string; nth: number; height: number } | null>(null);
  const LARGE_KEY = "knobasLarge";
  const largeNoted = (): typeof large => {
    const note = entryNote(LARGE_KEY) as Partial<NonNullable<typeof large>> | null | undefined;
    return typeof note?.panel === "string" && typeof note.nth === "number" && typeof note.height === "number" ? { panel: note.panel, nth: note.nth, height: note.height } : null;
  };
  function setLarge(next: typeof large): void {
    large = next;
    noteEntry(LARGE_KEY, next ?? undefined);
  }
  /** The address the page stands on, as one string: a route drawn anew at the same address is no arrival. */
  const arrivedAt = $derived(`${rest.join("/")}?${query ?? ""}`);
  // An entry arrived at, or the page shown again: open as its entry says, or as the chip that opened it carries.
  $effect(() => {
    void arrivedAt;
    if (!visible) return;
    untrack(() => {
      const carried = carrying !== null && carrying === location.hash;
      carrying = null;
      if (carried) noteEntry(MODEL_KEY, true);
      modelOpen = carried || modelStamped();
      large = largeNoted();
    });
  });
  /** The item whose answer is drawn, and the one the address names: the model is the item's, on every tab of it. */
  const drawnItem = $derived.by(() => {
    if (reads.drawn === null) return null;
    const [id, address] = JSON.parse(reads.drawn) as [string, PageAddress];
    return `${id} ${address.path}`;
  });
  const hereItem = $derived(source === undefined ? null : `${source.id} ${place.path}`);
  /** The answer drawn is the item's the address names: until then the dialog waits, and never draws one item's model over another. */
  const modelHere = $derived(drawnItem !== null && drawnItem === hereItem);
  // Its answer holds no model: the page opens alone, and its entry keeps the model closed.
  $effect(() => {
    if (modelOpen && modelHere && model === null) untrack(closeModel);
  });
  /** The view's panels by their keys, which the entry names the large one by. */
  const panels = $derived(panelKeys(drawnBlocks().filter((block) => block.type === "panel")));
  /**
   * The large panel in the view drawn. A read may word its heading anew, its key (a count in it): then it is the one at its
   * place, if that may be cut as it was.
   */
  const largePanel = $derived.by(() => {
    if (large === null || !modelHere) return null;
    const [panel, nth] = [large.panel, large.nth];
    const all = [...panels];
    const there = all[nth]?.[0];
    return all.find(([, key]) => key === panel)?.[0] ?? (there?.type === "panel" && mayBeHeld(there.block) ? there : null);
  });
  // The source's answer for this very address, not the one a step left, holds no such panel: its entry keeps none large, so
  // no later read opens one by itself.
  $effect(() => {
    if (large !== null && largePanel === null && reads.drawn === asking && !reads.synced) untrack(() => setLarge(null));
  });
  /** The item on which the reader folded every step of *Step by step* (#2978): it opens none by itself there until they leave it. */
  let foldedOn = $state<string | null>(null);
  $effect(() => {
    if (hereItem !== foldedOn) untrack(() => (foldedOn = null));
  });
  /** The step *Step by step* opened by itself, where the address names none (#2978), under its block's `pick`. */
  let ownStep = $state.raw<{ key: string; value: string } | null>(null);
  /** Where the model's ring and a *Steps* bar's mark (#3006) stand (#2981): the address's step, else the one *Step by step* opened by itself (#2978). */
  const ringAt = $derived(ownStep === null || (place.state[ownStep.key]?.length ?? 0) > 0 ? place.state : { ...place.state, [ownStep.key]: [ownStep.value] });
  /** The model dialog while it is open: its keys win over every other key of the page (#2949). */
  let modelKeys: ModelKeys | null = null;
  /** The zone the drawn view says its times in (#3002), where it is another than the reader's. */
  const zone = $derived(viewZone(view?.zone));
  /** The answer opens on its own head, with the crumbs: otherwise the page draws the lead's alone. */
  const headed = $derived(pageHead(view) !== null);

  /** The search that narrows the drawn list as the reader types (#2974), and the words typed in it, which its table ranks by. */
  const narrowing = $derived(narrowingSearch(view));
  const words = new ListWords(() => narrowing);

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

  // ---- writes (#2748): a press through the page's one write path (`writes.svelte.ts`, #2798) ----
  /** The address in front, as its adapter is handed it; `null` while it names no source that fills the page. */
  const here = $derived<PageAddress | null>(page === undefined || source === undefined ? null : { page: page.role, path: place.path, state: withoutNew(place.state) });

  /**
   * A read of a loose file on the address in front (#2842, #2843): `read` asked of the page's source at that address, a
   * person's read, one of the source's four in flight.
   */
  function looseInFlight<T>(read: (id: string, at: LooseAt) => Promise<T>): Promise<T> {
    const [id, at] = [source?.id, here];
    if (id === undefined || at === null) return Promise.reject(new Error("the page names no source"));
    return heldInFlight(id, () => read(id, { page: at }));
  }

  /**
   * A form's *Test* (#2874), or its *Save* where a secret changed (#2875), sent directly to the page's source: on its
   * item, or on the address in front where it names none. A person's call, one of the source's four in flight. While the
   * source is silent (its last read of the address, or of its rail, failed) it is refused with the reason, and nothing is
   * sent: at once, or when its turn comes where it waited behind the four. One that waits is dropped, never sent, when
   * the form aborts `call.signal` (*Discard*, or the form gone). A direct write that is done has had its item read back
   * by the backend; the page reads its view again now, as a press does. It does so after any answer to a direct write:
   * one refused because the source moved since the form was read must show what it holds now, so the reader can save
   * again at once rather than after the next minute's read, and one with no answer may have been stored.
   */
  async function sendDirect(call: DirectCall): Promise<DirectReply> {
    const [one, at] = [source, here];
    if (one === undefined || at === null) throw new Error("the page names no source");
    const action: DirectAction = call.item === null ? { id: call.id, entity: addressTarget(one.id, at), address: at, fields: call.fields } : { id: call.id, entity: call.item, fields: call.fields };
    const send = async (): Promise<DirectReply> => {
      const why = reads.failed ?? unanswered.get(one.id) ?? null;
      if (why !== null) throw new NotSent(`${one.display_name || one.id} did not answer, so ${call.unsent ?? `nothing was ${call.writes === true ? "saved" : "tested"}`}: ${why}`);
      return ports.directAction(action);
    };
    const reply = await heldInFlight(one.id, send, call.signal);
    if (call.writes === true) watch.press();
    return reply;
  }

  /** A form's ask while it is open (#2882): what it says and how the form hears the answer. */
  let formAsk = $state<{ title: string; body: string; primary: string; answer: (yes: boolean) => void } | null>(null);

  /** Close the ask with the reader's answer. */
  function answerAsk(yes: boolean): void {
    formAsk?.answer(yes);
    formAsk = null;
  }

  /** The reader's marks on the lists drawn (#3020). */
  const marks: ReadsHost = {
    look: (entities) => {
      void countsAsked();
      const id = source?.id;
      if (visible && id !== undefined) untrack(() => void itemMarks.look(id, entities));
    },
    of: (entity) => itemMarks.of(entity),
    toggle: (entity) => {
      if (source === undefined) return;
      void (itemMarks.of(entity) === "read" ? itemMarks.unmark([entity]) : itemMarks.mark({ type: "items", source_id: source.id, items: [entity] }, true));
    },
    narrowed: () => {
      if (narrowedTo === null || source === undefined) return null;
      return { tone: narrowedTo.tone, count: unreadUnder(rails.answers.get(source.id)?.rail?.unread ?? [], narrowedTo, scopeLine?.marks?.parents ?? null) };
    },
    widen: () => go(withState(place.state, NEW_KEY, []), false),
    readAll: () => {
      const [id, line] = [source?.id, scopeLine];
      const answer = id === undefined ? undefined : rails.answers.get(id);
      if (id === undefined || line === null || answer === undefined) return { mark: null, said: "Mark all as read: the rail is still being read" };
      // With no rail, only the source's own first address is known to be the whole source.
      const told = answer.rail !== null || (place.path === "" && Object.keys(withoutNew(place.state)).length === 0);
      const scope = told ? line.marks : null;
      if (scope === null) return { mark: null, said: "Mark all as read: knobas can't tell which items this row holds" };
      return { mark: () => markScope(id, scope), said: `Mark all as read: every new item in ${line.label}` };
    },
  };

  const host: BlockHost = {
    get marks() {
      return page?.readable === true ? marks : undefined;
    },
    hrefOf: (entityId) => `#/entity/${encodeURIComponent(entityId)}`,
    hrefOfPath: (path, state = {}) => (source === undefined ? null : pageHash(section, source.id, path, state)),
    zone: () => zone,
    get place() {
      return { lead, back };
    },
    viewState: {
      values: (key) => place.state[key] ?? [],
      href: (key, values) => pageHash(section, source?.id ?? sourceId ?? "", place.path, withState(place.state, key, values)),
      go: (key, values, replace = false) => go(withState(place.state, key, values), replace),
      hrefAt: (state) => pageHash(section, source?.id ?? sourceId ?? "", place.path, state),
      openAt: (state, replace = false) => go(state, replace),
      enter: (key, values, replace = false) => {
        const state = withState(place.state, key, values);
        if (page !== undefined && source !== undefined) entered = addressKey(source.id, { page: page.role, path: place.path, state });
        go(state, replace);
      },
    },
    words,
    // The filters narrow the view's list, its table that names no `id` (#2773): a table named apart takes no `Enter`.
    entered: (table) => {
      if (table !== "" || entered === null || entered !== reads.drawn) return false;
      entered = null;
      return true;
    },
    act: (action, on) => writes.act(action, on),
    echo: (actions, on) => writes.echoAt(actions, on),
    direct: sendDirect,
    directOnly: (id) => page?.direct_only.includes(id) ?? false,
    confirm: (ask) => new Promise((answer) => (formAsk = { ...ask, answer })),
    bulk: (action, items, picked, queued) => writes.actAll(action, items, picked, queued),
    openRow: (rows, at, table, state = {}) => {
      const row = rows[at];
      if (page === undefined || source === undefined || row === undefined) return;
      // The list is called what the shell calls its address, as it is when it is the opener `Esc` steps back to.
      startWalk(
        { section, source: source.id, list: location.hash, name: openerName(parseTfHash(location.hash), null), rows, at, table },
        pageHash(section, source.id, row.path, state),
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
    // A file list's viewer (#2842): the picked loose file's bytes, read from the source the address names for the address
    // the view answered for, on the press that opened it. A person's read, one of the source's four in flight.
    loose: {
      get id() {
        return `loose:${source?.id ?? sourceId ?? ""}`;
      },
      get page() {
        return page?.role ?? "";
      },
      bytes: (file) => looseInFlight((id, at) => ports.looseBytes(id, at, file)),
      piped: (file, steps) => looseInFlight((id, at) => ports.loosePiped(id, at, file, steps)),
      save: (file, steps, name, version) => looseInFlight((id, at) => ports.loosePipedSave(id, at, file, steps, name ?? null, version ?? null)),
      // *Run…* on a loose file (#2851): the backend reads it again for the run, from this source for the address in front.
      get runs() {
        const one = source;
        if (one === undefined) return undefined;
        return { source: one.id, name: one.display_name || one.id, at: () => (here === null ? null : { page: here }) };
      },
    },
    // The page's keys on a file list's viewer (#2846): `[` and `]`, and the path `J` and `K` carry.
    files: {
      carried: () => (source === undefined ? null : carriedAt(section, source.id, place.path)),
      walks: () => source !== undefined && walkOn(section, source.id, place.path) !== null,
      join: (list) => {
        fileLists.push(list);
        return () => fileLists.splice(fileLists.indexOf(list), 1);
      },
      named: () => drawnBlocks().flatMap((block) => (block.type === "file_list" ? block.files : [])),
    },
    // *Step by step* takes `J`, `K`, `↑` and `↓` from the items while it is drawn (#2943), which `⇧J` and `⇧K` walk then.
    steps: {
      walks: () => source !== undefined && walkOn(section, source.id, place.path) !== null,
      model: () => model?.dialog ?? null,
      join: (steps) => {
        stepLists.push(steps);
        return () => stepLists.splice(stepLists.indexOf(steps), 1);
      },
      failed: () => {
        const tone = pageHead(view)?.tone;
        return tone === "err" || tone === "warn";
      },
      folded: () => foldedOn !== null && foldedOn === hereItem,
      fold: () => (foldedOn = hereItem),
      opened: (key, value) => {
        const one = { key, value };
        ownStep = one;
        return () => {
          if (ownStep === one) ownStep = null;
        };
      },
      at: (key) => ringAt[key] ?? [],
    },
    // The picture as a dialog (#2949): the head's button opens it.
    model: {
      words: () => model?.dialog ?? null,
      key: () => model?.file.key ?? null,
      open: openModel,
    },
    // A panel over the whole window (#3017): only over the answer of the item the address names, as the model.
    large: {
      of: (panel) => (visible && panel === largePanel ? large : null),
      open: (panel, height) => {
        const key = panels.get(panel);
        if (key !== undefined) setLarge({ panel: key, nth: [...panels.keys()].indexOf(panel), height });
      },
      close: () => setLarge(null),
    },
    // The view of a *values by step* block (#2863) is the page's, whatever the item and its source; where the reader stood is the address's.
    valuesView: {
      picked: () => valuesView,
      pick: (view) => {
        if (page === undefined) return;
        pickView(page.role, view).catch((cause: unknown) => push({ text: `Could not keep the view for ${page.name}: ${ipcErrorMessage(cause)}`, tone: "err" }));
      },
      address: () => reads.drawn,
      item: () => itemWord(page?.item_paths ?? {}, place.path, (kind) => kindSingular(kind, kindRegistry.info(kind))),
      place: () => (valuesAt === null ? undefined : placeAt(valuesAt)),
      keep: (place) => {
        if (valuesAt !== null) keepPlace(valuesAt, place);
      },
      switches: () => (page === undefined ? ownSwitches() : pageSwitches(page.role)),
    },
    // A call tree (#2982): kept per source, its branches read on the address drawn, a person's read, one of the four in flight.
    callTree: {
      keep: () => treeOf(source?.id ?? sourceId ?? ""),
      branch: (key) => {
        const drawn = reads.drawn;
        if (drawn === null) return Promise.reject(new Error("nothing is drawn"));
        const [id, address] = JSON.parse(drawn) as [string, PageAddress];
        return heldInFlight(id, () => ports.pageBranch(id, address, key));
      },
    },
    // Nothing is read past a table while a live read is still pending behind its mirror draw (#2738).
    older: {
      rows: (table) => lookIn(olders, table)?.rows(reads.drawn) ?? [],
      state: (table) => (reads.synced && reads.checking ? "waiting" : (lookIn(olders, table)?.state(reads.drawn) ?? "more")),
      more: (table, before) => {
        if (reads.drawn !== null && !(reads.synced && reads.checking)) olderOf(table).more(reads.drawn, before);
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
   * to it. An address reached another way (the launcher, a link to another row) has none, and the keys do nothing.
   */
  const walk = $derived(source === undefined ? null : walkAt(section, source.id, place.path));
  /** The file lists that draw a viewer (#2846), in the order they joined: the keys move the last. */
  const fileLists: FileListKeys[] = [];
  /** The *Step by step* views drawn (#2943), in the order they joined: `J`, `K`, `↑` and `↓` walk the last. */
  const stepLists: StepKeys[] = [];
  /** The keys the tabs of the last row stepped from set, for a step from one whose page has not landed. */
  let tabKeys: string[] | null = null;
  /**
   * The view state a step of the walk keeps (#2846): the open tab, each key the page head's tabs set. Pressed again
   * before the page landed (#2891) there is no head to read, so the last row's keys stand, and with none seen the whole
   * view state, which the row or the last step wrote.
   */
  function keptTab(): ViewState {
    const keys = view === null ? tabKeys : (tabKeys = (pageHead(view)?.tabs ?? []).map((tab) => tab.key));
    if (keys === null) return place.state;
    const kept: ViewState = {};
    for (const key of keys) {
      const values = place.state[key];
      if (values !== undefined && values.length > 0) kept[key] = values;
    }
    return kept;
  }
  const shown = pageVisible();
  // Each arrival at an address of this page settles the walk: it follows its own steps and history's, and ends on any
  // other (`settleWalk`). A press that changes only the view state arrives too (#2953), and so does a page a keep-alive
  // shows again, at the address it kept. Untracked, as it writes the walk it reads.
  const shownSource = $derived(source?.id);
  const shownPath = $derived(place.path);
  /** The window's address when the page last arrived at one. */
  let settledAt = "";
  $effect(() => {
    void arrivedAt;
    const [id, path] = [shownSource, shownPath];
    if (id === undefined || !shown()) return;
    settledAt = location.hash;
    untrack(() => settleWalk(section, id, path, location.hash, place.state));
  });
  // A step taken back before the page heard of it leaves the address as it was, so no arrival follows (#2953).
  onMount(() => {
    const onhash = () => {
      if (shownSource !== undefined && shown() && location.hash === settledAt) settleTakenBack(section, shownSource, shownPath, location.hash, place.state);
    };
    window.addEventListener("hashchange", onhash);
    return () => window.removeEventListener("hashchange", onhash);
  });
  parentPage(() => (walk === null ? null : { hash: walk.list, name: walk.name }));
  // From a list, the addresses `J` and `K` lead to are drawn ahead into memory once this one is drawn (#3058): asked of
  // the mirror alone, so a step paints at once. Each as the step would go to it: on the row's view state, else the tab
  // kept. The tab is read tracked: the source's answer may name other tabs than the mirror's draw it lands over, and
  // `J` keeps the tabs of what is drawn when it is pressed; an address already asked is not asked again.
  $effect(() => {
    const on = walk;
    const role = page?.role;
    if (on === null || role === undefined || asking === null || reads.drawn !== asking || !shown()) return;
    const tab = keptTab();
    untrack(() => {
      for (const row of [on.rows[on.at + 1], on.rows[on.at - 1]]) {
        if (row !== undefined) reads.ahead(on.source, { page: role, path: row.path, state: canonicalState(row.state ?? tab) });
      }
    });
  });

  // `J` and `K`: the next and the previous row of the list, stopping at its ends, on the same tab. `[` and `]`: the file
  // before and after in a file list (#2846). Beside *Step by step* (#2943, Björn's ruling of 2026-12-13), `J`, `K`, `↓`
  // and `↑` walk its steps, and `⇧J` and `⇧K` the rows of the list. The shell's keys, never an adapter's; not in a field,
  // a dialog or a menu, nor on a page a keep-alive holds hidden.
  onMount(() => {
    const onkey = (event: KeyboardEvent) => {
      // ⌥ types a bracket on a Mac's German layout: allowed with `[` and `]` alone.
      const bracket = event.key === "[" || event.key === "]";
      const steps = stepLists.at(-1);
      const arrow = steps !== undefined && (event.key === "ArrowDown" || event.key === "ArrowUp");
      const key = event.key.toLowerCase();
      // The model dialog's keys win while it is open (#2949): `J` and `K` walk its marks and `Enter` goes to the picked
      // one, from a mark or the picture focus arrives on, unless it is pressed on a button or link of the dialog's own
      // (×, a chip, *Go to this step*), which does its own; `Esc` is the dialog's, and closes it.
      if (modelKeys !== null) {
        if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented) return;
        // `+` (or `=`, its key unshifted), `-` and `0` zoom its drawing (#2981): `+` takes Shift on most layouts.
        const zooms = event.key === "+" || event.key === "=" ? 1 : event.key === "-" ? -1 : event.key === "0" ? 0 : null;
        if (zooms !== null) {
          event.preventDefault();
          modelKeys.zoom(zooms);
          return;
        }
        if (event.shiftKey) return;
        const on = document.activeElement;
        const own = on instanceof HTMLElement && on.closest("button, a") !== null && on.closest(".tf-picture-mark") === null;
        if (key === "j" || key === "k") {
          event.preventDefault();
          modelKeys.step(key === "j" ? 1 : -1);
        } else if (event.key === "Enter" && !own) {
          event.preventDefault();
          modelKeys.go();
        }
        return;
      }
      // Shift is `⇧J` and `⇧K` beside *Step by step*, and no key anywhere else.
      const shifted = event.shiftKey && (steps === undefined || (key !== "j" && key !== "k"));
      if (event.metaKey || event.ctrlKey || (event.altKey && !bracket) || shifted || event.defaultPrevented) return;
      if ((!["j", "k", "r", "l", "m", "[", "]"].includes(key) && !arrow) || !shown()) return;
      // A held `R`, `L` or `M` is one press; a held `J` or `K` walks on, as before.
      if (event.repeat && (key === "r" || key === "l" || key === "m")) return;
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
      // `M` opens the picture the view holds as a dialog (#2949), on whichever tab.
      if (key === "m") {
        if (model === null) return;
        event.preventDefault();
        openModel();
        return;
      }
      if (bracket) {
        const list = fileLists.at(-1);
        if (list === undefined) return;
        event.preventDefault();
        list.step(key === "]" ? 1 : -1);
        return;
      }
      if (steps !== undefined && !event.shiftKey) {
        event.preventDefault();
        steps.step(key === "j" || event.key === "ArrowDown" ? 1 : -1);
        return;
      }
      const on = source === undefined ? null : walkOn(section, source.id, place.path);
      if (on === null) return;
      event.preventDefault();
      const tab = keptTab();
      // The path shown, or where the page has not landed, the one the last step carried (#2891): `J` pressed faster than
      // a page lands loses nothing.
      // A row that names its view state opens with it, as a press on it does (#2972); any other keeps the tab.
      stepWalk(key === "j" ? 1 : -1, (row) => pageHash(on.section, on.source, row.path, row.state ?? tab), fileLists.at(-1)?.path() ?? (view === null ? carriedOn(on) : null));
    };
    window.addEventListener("keydown", onkey);
    return () => window.removeEventListener("keydown", onkey);
  });
  /**
   * Warm the mirror draw of a same-page link on hover or focus so clicking it
   * paints from memory in the next frame without contacting the source.
   */
  let lastPrefetched: Element | null = null;
  function prefetchOn(node: HTMLElement) {
    const on = (event: Event) => {
      if (page === undefined || !shown()) return;
      const target = event.target;
      if (!(target instanceof Element)) return;
      const anchor = target.closest<HTMLAnchorElement>("a[href]");
      if (anchor === lastPrefetched) return;
      lastPrefetched = anchor;
      if (anchor === null) return;
      const href = anchor.getAttribute("href");
      if (href === null || !href.startsWith("#/")) return;
      const route = parseTfHash(href);
      if (route.view !== "full" || route.section !== section) return;
      const dest = readPagePlace(route.rest, route.query ?? "");
      if (dest.source === null) return;
      const address: PageAddress = { page: page.role, path: dest.path, state: canonicalState(dest.state) };
      const key = addressKey(dest.source, address);
      if (key === asking || (asking !== null && (onlyPicked(asking, key, view) || onlySearched(asking, key, view)))) return;
      reads.ahead(dest.source, address);
    };
    const clear = () => {
      lastPrefetched = null;
    };
    node.addEventListener("pointerover", on);
    node.addEventListener("focusin", on);
    node.addEventListener("pointerleave", clear);
    return () => {
      node.removeEventListener("pointerover", on);
      node.removeEventListener("focusin", on);
      node.removeEventListener("pointerleave", clear);
    };
  }
</script>

<!-- The zone stands beside the control on every tab, drawn with the view (#3002): the titles of its times have the reader's clock. -->
{#snippet live()}{#if zone !== null}<span class="tf-live-zone">Times in {zone}</span>{/if}<TfLive
    {watch}
    source={source?.display_name || sourceId || ""}
    sourceId={source?.id ?? sourceId ?? ""}
    {fallback}
    choice={choice ?? null}
    own={pace.whose === "view" ? pace.pace : null}
  />{/snippet}

<!-- The source's first sync (#3004), while the page has nothing of it to draw: last on the page, so it moves nothing. It
     keeps the 400 ms wait, since the blank is mostly a short live read; the rail and the status bar show the sync throughout. -->
{#snippet firstSync()}
  {@const run = source === undefined ? undefined : syncs.of(source.id)}
  {#if source !== undefined && run?.first}
    {@const said = runWords(run)}
    <TfProgress {...walkOfAll([run])} label="First sync of {source.display_name}" reading="First sync of {source.display_name}{said === null ? '' : ` · ${said}`}" />
  {/if}
{/snippet}

<div class="tf-pv" class:tf-rail-shut={!railOpen} {@attach sideWidth("page-rail")} {@attach prefetchOn}>
  <TfSideEdge side="page-rail" />
  <TfRailBar label="Scope" value={pickedName} open={railOpen} controls={railId} onpress={() => (railOpen = !railOpen)} onclose={() => (railOpen = false)} />
  <TfPageRail id={railId} name={page?.name ?? ""} lines={railLines} {picked} {memory} onpick={() => (railOpen = false)} onkeep={(row) => (keeping = row.entity === null ? null : { source: row.source, parent: row.entity, label: row.label })} onmark={(row) => { if (row.marks !== null) markScope(row.source, row.marks); }} />
  <TfScroller class="tf-bmain">
    <div class="tf-full" oninput={typed} onfocusout={left} bind:this={full}>
      {#if !headed}<TfCrumbs parts={pageCrumbs(lead, [], () => null)} {back} />{/if}
      {#if page !== undefined && source === undefined}
        <p class="tf-cfail">No enabled source called {sourceId} fills {page.name}.</p>
      {:else if view === null && reads.failed !== null}
        <!-- Nothing drawn and the source silent: the watch still asks again, so its control says when (#2744). -->
        <div class="tf-acts tf-live-bar">{@render live()}</div>
        <p class="tf-cfail">{source?.display_name || sourceId} could not be read: {reads.failed}</p>
        {@render firstSync()}
      {:else if reads.none}
        <p class="tf-cfail">{source?.display_name || sourceId} has no page {page?.name}.</p>
      {:else if view !== null}
        <!-- The held line under the head (ADR-0042): from when what is drawn is, and that the source is read behind it, or why it did not answer. -->
        {@const note = { heldAt: reads.heldAt, source: source?.display_name || sourceId || "", failed: reads.failed, synced: reads.synced, reading: reads.reading, checking: reads.checking }}
        {#if !headed}<div class="tf-acts tf-live-bar">{@render live()}</div><TfHeldNote {...note} />{/if}
        {#each view.sections.filter((one) => !one.deferred) as shown, n (shown.id)}
          <section aria-label={shown.title} data-section={shown.id}>
            <!-- Each block in a box that draws nothing (`display: contents`), so a read can keep the one that holds a field the reader is typing in. -->
            <!-- A *Steps* block right after the head is the head's (#2792): drawn with it, above its tabs and the held line. -->
            {#each shown.blocks as block, b (b)}
              {@const headSteps = n === 0 && headed && headHoldsSteps(shown.blocks, 0)}
              {#if !(headSteps && b === 1)}
                <div class="tf-blk" data-block={b}><TfBlocks blocks={headSteps && b === 0 ? shown.blocks.slice(0, 2) : [block]} host={b === 0 && n === 0 && headed ? host : below} /></div>
              {/if}
              {#if b === 0 && n === 0 && headed}<TfHeldNote {...note} />{/if}
            {/each}
          </section>
        {/each}
      {:else}
        {@render firstSync()}
      {/if}
    </div>
  </TfScroller>
</div>
{#if visible && modelOpen && modelHere && model !== null && host.loose !== undefined}
  <!-- The picture as a dialog (#2949): a press on a mark keeps the tab and every other key; each item's is its own (#2981). -->
  {#key hereItem}
  <TfModelDialog
    block={model}
    at={ringAt}
    reads={host.loose}
    hrefAt={(path, state) => host.hrefOfPath(path === "" ? place.path : path, state)}
    item={host.valuesView?.item() ?? "item"}
    join={(keys) => {
      modelKeys = keys;
      return () => {
        if (modelKeys === keys) modelKeys = null;
      };
    }}
    onclose={closeModel}
    ongo={(state) => {
      closeModel();
      go(state, false);
    }}
    oncarry={(to) => (carrying = to)}
  />
  {/key}
{/if}
{#if keeping !== null}
  <TfKeepDialog source={keeping.source} parent={keeping.parent} label={keeping.label} onclose={() => (keeping = null)} />
{/if}

{#if writes.dialog !== null}
  {@const open = writes.dialog}
  {@const name = actionName(open.action.label)}
  <!-- The dialog the source declares (ADR-0020 rule 4), the detail's: it queues the write, and the echo stands where it was pressed. -->
  <TfEntityAction
    action={open.action}
    entityId={open.target.id}
    address={open.target.address}
    title="{name} on {writes.titleOf(open.on)}"
    what={writes.words(open.action, open.on)}
    source={source ?? null}
    submitWrite={ports.submitWrite}
    onqueued={(write) => writes.queued(open, write)}
    onclose={() => (writes.dialog = null)}
  />
{/if}

{#if formAsk !== null}
  {@const ask = formAsk}
  <!-- A form's ask (#2882), drawn by the page as a write's dialog is: confirmed, the form sends; *Cancel* keeps the edit. -->
  <TfDialog title={ask.title} onclose={() => answerAsk(false)}>
    {#snippet body()}<p>{ask.body}</p>{/snippet}
    {#snippet footer()}
      <button type="button" class="tf-btn tf-ghost" onclick={() => answerAsk(false)}>Cancel</button>
      <button type="button" class="tf-btn tf-primary" onclick={() => answerAsk(true)}>{ask.primary}</button>
    {/snippet}
  </TfDialog>
{/if}

{#if writes.bulk !== null}
  {@const open = writes.bulk}
  {@const ask = writes.bulkAsk(open)}
  <!-- A bulk always asks (#2800), in the shell's sentence with the count; confirmed, its writes queue in one command. -->
  <TfEntityAction
    action={open.action}
    title={ask.title}
    primary={ask.primary}
    source={source ?? null}
    queue={(values) => writes.sendAll(open, values)}
    targets={open.items.map((item) => item.target.id)}
    sentences={ask.sentences}
    onclose={() => (writes.bulk = null)}
  />
{/if}
