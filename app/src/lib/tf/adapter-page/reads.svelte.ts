/**
 * **An adapter page's reads of its address** (#2726, #2730, ADR-0042): what the page draws and how it came to be.
 *
 * An address read before draws at once from the last answer knobas read for it (`page_held`), under the held line
 * that says from when, while the source is read behind it (`page_view`); a task later, so a source that has answered
 * by then draws alone (#2775). The source's answer then lands over what is
 * drawn, replacing only what differs ({@link landOver}), so an unchanged block keeps its element. A read that fails
 * behind a drawn answer keeps the answer and says the failure in the held line. An address never read, or read before
 * its source's items last changed, draws from the mirror where the adapter draws one (#2738): the same `page_held`
 * answers it, said to be as of the last sync ({@link PageReads}'s `synced`), with every write it offers held until the
 * source answers ({@link fromSync}). An adapter that draws nothing waits for the source, as before. A page opened ahead
 * of its first press, or kept hidden, asks for that first answer alone and nothing of the source ({@link PageReads.draw}).
 *
 * One instance per page: {@link PageReads.read} with a new address starts blank, unless only its view state changed (a
 * pill, the search, a tab: what is drawn stays until the new answer lands, #2734) or the page says the new address keeps
 * what is drawn (a row of a call tree, #2982); with the same one it reads the source
 * again behind what is drawn: the watch's tick, `R`, the page shown again (`watch.svelte.ts`, #2742). Its answer says
 * how the read ended, which the watch paces itself by. A block that holds a field the reader is typing in stays as
 * drawn ({@link PageReads}'s `unsaved`): no read replaces unsaved input.
 *
 * The last 32 answers are kept in memory by address for the session (`remembered.ts`, #3058): an address among them
 * paints from memory in the frame it is opened, with no held answer asked, and is read from the source only once its pace
 * has passed since that answer ({@link PageReads.read} answers `remembered` within it). The addresses `J` and `K` lead
 * to are drawn ahead into that memory from the mirror alone ({@link PageReads.ahead}).
 *
 * A read the page leaves is cancelled (#3057): a later read, a draw or {@link PageReads.stop} calls the one under way
 * off at the backend, which drops its guest call and the requests it has not sent, and its slot of the source's four is
 * freed at once (`heldInFlight`); one still waiting for its slot is never sent. A tick of a page no longer shown is
 * called off the same way ({@link PageReads.hide}); a person's read runs on, and is drawn when the page comes back.
 */
import { untrack } from "svelte";

import { ipcErrorMessage } from "../../ipc";
import type { PageAddress, ShownView, SourceView, ViewBlock } from "../../ipc/entity";
import { arrangedIn, mapBlocks, rearranged } from "../blocks/arrange";
import { fromSync } from "./from-sync";
import { forget, recall, remember, remembers, unfresh, type Remembered } from "./remembered";
import { heldInFlight, type Landed, PutOff, type ReadHow } from "./watch.svelte";

/** The page's reads, injectable so a test needs no bridge. */
export interface PageReadPorts {
  /**
   * `behind`: the watch's tick, in the background lane (#2744); a first read and a press are a person's. `signal`
   * aborts when the page leaves the read, which the port calls off at the backend (#3057).
   */
  pageView: (sourceId: string, address: PageAddress, behind: boolean, signal?: AbortSignal) => Promise<SourceView | null>;
  pageHeld: (sourceId: string, address: PageAddress) => Promise<ShownView | null>;
}

/** A jump in a call tree (#2982, #3035): whether `to` keeps the tree drawn from `from`, and what runs at once on a jump. */
export interface PageJump {
  keeps: (from: [string, PageAddress], to: [string, PageAddress]) => boolean;
  onJump?: (to: [string, PageAddress]) => void;
}

export class PageReads {
  /** What is drawn: the source's answer, the held one until it lands, or `null` before either. */
  view = $state.raw<SourceView | null>(null);
  /** The source brings no such page. */
  none = $state(false);
  /** Why the source's last read of the address failed; `null` once one lands. */
  failed = $state<string | null>(null);
  /**
   * When what is drawn was read, while the source has not answered for it since: the held answer's instant, or, after
   * a read behind a drawn answer failed, when that answer was read. `null` for an answer the source just gave.
   */
  heldAt = $state<string | null>(null);
  /** The address whose answer is drawn, as {@link PageReads.read} was handed it in one string (`[source, address]`). */
  drawn = $state<string | null>(null);
  /** What is drawn is the mirror's draw, as of the last sync at `heldAt`, until the source's answer lands (#2738). */
  synced = $state(false);
  /** A jump in a call tree has no mirror draw and is reading the new address from the source (#3035). */
  reading = $state(false);
  /**
   * When the source gave what is drawn (`Date.now()`), `null` for a draw from the mirror or a held answer: a read that
   * answers `remembered` drew an answer this old, which the watch counts its next read from (#3058).
   */
  answeredAt: number | null = null;

  readonly #ports: PageReadPorts;
  /** The ids of the drawn sections that hold a field with unsaved input: a landing keeps them as drawn. */
  readonly #unsaved: () => ReadonlySet<string>;
  /** How a jump in a call tree keeps the drawn tree and moves the mark before any answer lands (#2982, #3035). */
  readonly #jump: PageJump | null;
  /** The address read last, as one string, and when the answer drawn for it was read. */
  #at: string | null = null;
  #drawnAt: string | null = null;
  /** Each read's turn: an answer of an earlier one lands nowhere. */
  #turn = 0;
  /** The address read last was reached by a jump in a call tree, which kept what was drawn (#2982). */
  #jumped = false;
  /** The milliseconds a view is read again after, by its pace in force; `null` for one read only on a press. */
  readonly #pace: (view: SourceView) => number | null;
  /** The addresses drawn ahead whose draw has not answered yet: asked once each. */
  readonly #ahead = new Set<string>();
  /** The source read under way, called off when the page leaves it (#3057), and whether it is the watch's tick. */
  #under: { left: AbortController; tick: boolean } | null = null;

  constructor(
    ports: PageReadPorts,
    unsaved: () => ReadonlySet<string> = () => new Set(),
    jump: PageJump | null = null,
    pace: (view: SourceView) => number | null = () => null,
  ) {
    this.#ports = ports;
    this.#unsaved = unsaved;
    this.#jump = jump;
    this.#pace = pace;
  }

  /**
   * Read `address` on `sourceId`: a new address starts blank and asks for its held answer beside the source. The same
   * address with nothing drawn yet asks for it again: a page hidden before its held answer landed let that one go.
   * Settles once the source's read has ended: `gone` when a later read or {@link stop} came first.
   *
   * An address whose answer is kept in memory paints it at once and asks for no held answer (#3058). A first read of one
   * the source answered within its pace reads nothing more and settles `remembered`; a press, a tick or a follow reads.
   */
  read(sourceId: string, address: PageAddress, how: ReadHow = "first"): Promise<Landed> {
    const turn = this.#next();
    const at = JSON.stringify([sourceId, address]);
    const source = { landed: false };
    const kept = this.#first(sourceId, address, at, turn, source);
    if (how === "first" && kept !== undefined && this.#fresh(kept)) return Promise.resolve("remembered");
    // Four of a source's page reads out at once at most; a tick rides the background lane (#2744) and the source's one
    // tick slot, and the read ends where the page leaves it (#3057).
    const tick = how === "tick";
    const under = { left: new AbortController(), tick };
    this.#under = under;
    const { signal } = under.left;
    // A tick is sent under the signal `heldInFlight` hands it, which a person's read may also abort for its slot.
    const send = (sent?: AbortSignal) => this.#ports.pageView(sourceId, address, tick, sent);
    return heldInFlight(sourceId, send, signal, { tick, endsOnAbort: true }).then(
      (view): Landed => {
        if (this.#under === under) this.#under = null;
        if (turn !== this.#turn) return "gone";
        source.landed = true;
        this.failed = null;
        this.heldAt = null;
        this.synced = false;
        this.reading = false;
        this.#drawnAt = new Date().toISOString();
        this.answeredAt = Date.now();
        this.none = view === null;
        this.view = view === null ? null : landOver(this.view, view, this.#unsaved());
        this.drawn = view === null ? null : at;
        if (this.view === null) forget(at);
        else remember(at, { view: this.view, readAt: this.answeredAt, heldAt: this.#drawnAt, synced: false });
        return "answered";
      },
      (error: unknown): Landed => {
        if (this.#under === under) this.#under = null;
        if (turn !== this.#turn || signal.aborted) return "gone";
        // A tick that gave its slot to a person's read: nothing to draw, and no failure.
        if (error instanceof PutOff) return "put off";
        // Not `source.landed`: a held answer that comes after the failure still draws, under it (ADR-0042). Drawn a task
        // later (#2775), it would otherwise be lost to a source that fails at once, as an unreachable one does.
        this.failed = ipcErrorMessage(error);
        this.reading = false;
        // Another address's answer, kept while this one was read, is not drawn under its failure.
        if (this.drawn !== at) {
          this.view = null;
          this.drawn = null;
          this.synced = false;
        }
        this.heldAt = this.view === null ? null : this.#drawnAt;
        return "failed";
      },
    );
  }

  /**
   * Draw `address` on `sourceId` from what knobas holds, asking the source nothing (#2738): the held answer, or the
   * mirror's draw. What a page opened ahead of its first press, or kept hidden, draws, so it opens at once when shown;
   * {@link PageReads.read} of the same address then reads the source behind it.
   */
  draw(sourceId: string, address: PageAddress): void {
    const turn = this.#next();
    this.#first(sourceId, address, JSON.stringify([sourceId, address]), turn, null);
  }

  /**
   * Draw `address` on `sourceId` ahead into memory (#3058): an address `J` or `K` leads to, so the step paints at once.
   * Only the mirror's draw or the held answer is asked (`page_held`), never the source, once; nothing for an address
   * memory already holds, whose answer may be the source's own. What is drawn now stays.
   */
  ahead(sourceId: string, address: PageAddress): void {
    const at = JSON.stringify([sourceId, address]);
    if (remembers(at) || this.#ahead.has(at)) return;
    this.#ahead.add(at);
    this.#ports.pageHeld(sourceId, address).then(
      (held) => {
        this.#ahead.delete(at);
        if (held === null || remembers(at)) return;
        remember(at, { ...heldDraw(held), readAt: null });
      },
      () => this.#ahead.delete(at),
    );
  }

  /** A write was sent on `sourceId`: what memory holds of it is still drawn when opened, but read behind (#3058). */
  wrote(sourceId: string): void {
    unfresh(sourceId);
  }

  /** Whether `kept` is the source's answer and its pace has not passed since it was read. */
  #fresh(kept: Remembered): boolean {
    const pace = kept.readAt === null ? null : this.#pace(kept.view);
    return kept.readAt !== null && pace !== null && Date.now() - kept.readAt < pace;
  }

  /** Paint `kept`, memory's answer for `at`, over what is drawn (#3058): as current while fresh, else under its held line. */
  #paint(at: string, kept: Remembered): void {
    const drawnView = untrack(() => this.view);
    // On a jump in a call tree a mirror draw keeps the drawn tree, as the held answer's does (#3035).
    this.view = kept.synced && this.#jumped && drawnView !== null ? keepCallTree(drawnView, kept.view) : landOver(drawnView, kept.view, this.#unsaved());
    this.#drawnAt = kept.heldAt;
    this.answeredAt = kept.readAt;
    this.heldAt = this.#fresh(kept) ? null : kept.heldAt;
    this.synced = kept.synced;
    this.reading = false;
    this.none = false;
    this.failed = null;
    this.drawn = at;
  }

  /**
   * Start the address `at` when it is new (blank, unless only its view state moved), and ask for its first answer when
   * it is new or nothing is drawn: it lands while the source has not answered (`source.landed`) and nothing of `at` is
   * drawn. `source` is `null` where nothing of the source is read ({@link PageReads.draw}). An answer memory keeps for
   * `at` is painted instead, unless `at`'s is drawn already, and no held answer is asked (#3058): it is that answer.
   */
  #first(sourceId: string, address: PageAddress, at: string, turn: number, source: { landed: boolean } | null): Remembered | undefined {
    const fresh = at !== this.#at;
    if (fresh) {
      // Only the view state changed (a pill, the search, a tab): what is drawn stays until the new address's answer
      // lands over it, so the filter bar keeps its field and its focus, and nothing goes blank under the press (#2734).
      // A kept answer keeps its held line too: it is still as old as it was, and the source is being read. So does a press
      // on a row of a call tree, or *Back* to one (#2982): the tree stands as it was until the next address's answer lands.
      const drawnView = untrack(() => this.view);
      const drawnOne = this.#at !== null && drawnView !== null;
      const jump =
        drawnOne &&
        !samePlace(this.#at!, at) &&
        findCallTree(drawnView) !== null &&
        this.#jump?.keeps(JSON.parse(this.#at!) as [string, PageAddress], [sourceId, address]) === true;
      const kept = jump || (drawnOne && samePlace(this.#at!, at));
      this.#jumped = jump;
      this.#at = at;
      this.#drawnAt = null;
      if (!kept) {
        this.view = null;
        this.drawn = null;
        this.heldAt = null;
        this.synced = false;
      }
      this.reading = false;
      if (jump) this.#jump?.onJump?.([sourceId, address]);
      this.none = false;
      this.failed = null;
    }
    const kept = recall(at);
    if (kept !== undefined) {
      if (untrack(() => this.drawn !== at)) this.#paint(at, kept);
      return kept;
    }
    // Untracked: the page's read effect calls this, and must not read again each time an answer lands.
    if (fresh || untrack(() => this.view === null)) {
      const asked = this.#ports.pageHeld(sourceId, address);
      // Drawn a task later where the source is read beside it (#2775): the source's answer is often in hand by then and
      // lands first, so the held answer is never drawn only to be redrawn. Under the source's answer a held answer twenty
      // minutes old redrew every row a new one sorted between: a 2560 x 1440 first open at 6x drew at 311 to 350 ms,
      // against 238 to 248 with the source's answer drawn alone. A page drawn ahead of its press reads no source: at once.
      const later =
        source === null ? asked : asked.then((held) => new Promise<ShownView | null>((resolve) => setTimeout(() => resolve(held), 0)));
      const showReading = () => {
        if (turn === this.#turn && source !== null && !source.landed && this.#jumped && this.view !== null && this.drawn !== at) {
          this.reading = true;
        }
      };
      later.then(
        (held) => {
          if (turn !== this.#turn || source?.landed === true || (this.view !== null && this.drawn === at)) return;
          if (held === null) {
            showReading();
            return;
          }
          const { view: next, heldAt, synced } = heldDraw(held);
          this.#drawnAt = heldAt;
          this.answeredAt = null;
          // On a jump in a call tree the mirror's draw lands at once, keeping the drawn tree so no row is lost (#3035).
          this.view = synced && this.#jumped && this.view !== null ? keepCallTree(this.view, next) : next;
          this.heldAt = heldAt;
          this.synced = synced;
          this.reading = false;
          this.drawn = at;
        },
        showReading,
      );
    }
    return undefined;
  }

  /** Let no read under way land, and call it off: the page is gone, or reads another address. */
  stop(): void {
    this.#next();
  }

  /**
   * The page went out of view (#3057): a tick under way is called off, so the source is not read for a page nobody
   * shows, and settles `gone`; the watch reads again when the page is shown. A person's read runs on.
   */
  hide(): void {
    if (this.#under?.tick === true) this.#leave();
  }

  /** A new turn: the read under way is left. */
  #next(): number {
    this.#leave();
    return ++this.#turn;
  }

  /** Call the read under way off (#3057): at the backend, and its slot freed at once. */
  #leave(): void {
    const under = this.#under;
    this.#under = null;
    under?.left.abort(new DOMException("The page left this read", "AbortError"));
  }
}

/** What a held answer draws: the view (a mirror draw's writes held until the source answers), its instant, and whether it is the mirror's. */
function heldDraw(held: ShownView): { view: SourceView; heldAt: string | null; synced: boolean } {
  const { held_at: heldAt, unsynced: _unsynced, tree_unkept: _unkept, drawn, ...view } = held;
  return { view: drawn === true ? fromSync(view) : view, heldAt: heldAt ?? null, synced: drawn === true };
}

/** Whether two reads' addresses (`[source, address]` in one string) are the same source's same path. */
function samePlace(one: string, other: string): boolean {
  const [a, b] = [JSON.parse(one) as [string, PageAddress], JSON.parse(other) as [string, PageAddress]];
  return a[0] === b[0] && a[1].page === b[1].page && a[1].path === b[1].path;
}

type CallTreeBlock = Extract<ViewBlock, { type: "call_tree" }>;

/** The drawn call tree in `view`, the panel that frames it where it stands directly in one, and its section's id. */
function findCallTree(view: SourceView): { sectionId: string; tree: CallTreeBlock; carried: ViewBlock } | null {
  const walk = (block: ViewBlock): { tree: CallTreeBlock; carried: ViewBlock } | null => {
    if (block.type === "panel" && block.block.type === "call_tree") return { tree: block.block, carried: block };
    if (block.type === "call_tree") return { tree: block, carried: block };
    for (const inner of arrangedIn(block)) {
      const found = walk(inner);
      if (found !== null) return found;
    }
    return null;
  };
  for (const section of view.sections) {
    if (section.deferred) continue;
    for (const block of section.blocks) {
      const found = walk(block);
      if (found !== null) return { sectionId: section.id, ...found };
    }
  }
  return null;
}

/**
 * `next` (a mirror draw on a call-tree jump) with `prev`'s call tree kept in place (#3035): where `next` holds a call
 * tree of its own, `prev`'s stands in its place so no row is lost; where `next` holds none, `prev`'s (with its panel)
 * is appended to the matching section.
 */
function keepCallTree(prev: SourceView, next: SourceView): SourceView {
  const kept = findCallTree(prev);
  if (kept === null) return next;
  let replaced = false;
  const sections = next.sections.map((section) => {
    if (section.deferred) return section;
    let changed = false;
    const blocks = section.blocks.map((block) =>
      mapBlocks(block, (one) => {
        if (one.type !== "call_tree") return one;
        replaced = true;
        changed = true;
        return kept.tree;
      }),
    );
    return changed ? { ...section, blocks } : section;
  });
  if (replaced) return { ...next, sections };
  let target = next.sections.findIndex((section) => !section.deferred && section.id === kept.sectionId);
  if (target < 0) {
    for (let n = next.sections.length - 1; n >= 0; n -= 1) {
      if (!next.sections[n]!.deferred) {
        target = n;
        break;
      }
    }
  }
  if (target < 0) return { ...next, sections: [...next.sections, { id: kept.sectionId, title: "", count: null, deferred: false, blocks: [kept.carried] }] };
  return {
    ...next,
    sections: next.sections.map((section, n) => (n === target ? { ...section, blocks: [...section.blocks, kept.carried] } : section)),
  };
}

/**
 * The name, in a landing's `kept` set, of block `block` of section `section`: it holds a field the reader is typing in.
 * A block an arrangement holds is named by its place in each arrangement too (#2731): `heldBlock("page", 2, 1, 0)` is
 * the first block of the second block the third arranges (`arrangedIn`'s order). A section's own id names the whole
 * section, for a field the page cannot place in one block.
 */
export function heldBlock(section: string, ...at: number[]): string {
  return `${section}\u001f${at.join(".")}`;
}

/**
 * Each block's JSON, once, and each table row's (#2771): a block drawn was said when it landed, so a read compares only
 * its own (#2755: a table of thousands of rows said three times a read, whole, held the scroll for a frame or more at 4x).
 */
let saidOf = new WeakMap<object, string>();

/** Every block said afresh: a test's reset. A block is said by what it holds, so nothing else needs it. */
export function forgetSaid(): void {
  saidOf = new WeakMap();
}

function said(value: object): string {
  let text = saidOf.get(value);
  if (text === undefined) {
    text = JSON.stringify(value);
    saidOf.set(value, text);
  }
  return text;
}

type TableBlock = Extract<ViewBlock, { type: "table" }>;

/**
 * Table `next` landed over the drawn table `drawn`, row by row (#2771): a row that says what the drawn row of its key
 * says stays the drawn row's own object, so the table compares and draws again only the rows a read changed; with every
 * row and the rest unchanged, the drawn table itself. Each row is said once, as each block is: a drawn row was said when
 * it landed. Said whole, then each row said again by the table to find what to tint, a watched table of thousands of rows
 * landed in a task at the frame budget's 60 ms line at 6x.
 */
function landTable(drawn: TableBlock, next: TableBlock): TableBlock {
  const before = new Map<string, TableBlock["rows"][number]>();
  for (const row of drawn.rows) if (!before.has(row.key)) before.set(row.key, row);
  const rows = next.rows.map((row) => {
    const was = before.get(row.key);
    return was !== undefined && (was === row || said(was) === said(row)) ? was : row;
  });
  const same = sameObjects(rows, drawn.rows) && sameBesides(drawn, next, "rows");
  return same ? drawn : { ...next, rows };
}

/** What an arrangement says of its own, the blocks it holds left out: its tracks, its widths, how many it holds. */
const HOLE: ViewBlock = { type: "stack", blocks: [] };
const frame = (block: ViewBlock) => JSON.stringify(rearranged(block, arrangedIn(block).map(() => HOLE)));

/** Whether `landed` holds `drawn`'s own objects, each in its place: what landed over them kept them all. */
const sameObjects = <T>(landed: readonly T[], drawn: readonly T[]) => landed.length === drawn.length && landed.every((one, n) => one === drawn[n]);

/** Whether two sections, or two views, say the same apart from what they hold (`blocks`, `sections`). */
const sameBesides = (left: object, right: object, key: string) => JSON.stringify({ ...left, [key]: null }) === JSON.stringify({ ...right, [key]: null });

/**
 * `next` with every section and block that is unchanged from `drawn` kept as `drawn`'s own object, so what is drawn
 * from it is not drawn again: a new answer replaces only where it differs. What `kept` names stays as drawn whatever
 * the answer says of it, a block ({@link heldBlock}) or a whole section: it holds a field the reader is typing in. The
 * rest of its section lands, so a search field held does not hold the table beside it. Blocks are compared one by one,
 * each said once; a section, and the view, are unchanged when all they hold is and nothing else of them changed.
 */
export function landOver(drawn: SourceView | null, next: SourceView, kept: ReadonlySet<string> = new Set()): SourceView {
  if (drawn === null) return next;
  const sections = next.sections.map((section) => {
    const was = drawn.sections.find((one) => one.id === section.id);
    if (was === undefined) return section;
    if (kept.has(section.id)) return was;
    // An arrangement of the same kind lands block by block inside it, so only the block that holds the field stays.
    const keep = (old: ViewBlock | undefined, block: ViewBlock, at: number[]): ViewBlock => {
      if (old === undefined) return block;
      const name = heldBlock(section.id, ...at);
      if (kept.has(name)) return old;
      if (old.type === "table" && block.type === "table") return landTable(old, block);
      // An arrangement lands what it holds first, so a table inside is said row by row and never whole (#2773): unchanged
      // when all it holds is the drawn blocks and nothing of its own changed.
      const inner = arrangedIn(block);
      if (old.type === block.type && inner.length > 0) {
        const before = arrangedIn(old);
        const landed = inner.map((one, n) => keep(before[n], one, [...at, n]));
        const same = sameObjects(landed, before) && frame(old) === frame(block);
        return same ? old : rearranged(block, landed);
      }
      if (said(old) === said(block)) return old;
      // Another shape, or no arrangement: one that held the field at any depth stays whole, so the field is not replaced.
      return [...kept].some((one) => one.startsWith(`${name}.`)) ? old : block;
    };
    const blocks = section.blocks.map((block, n) => keep(was.blocks[n], block, [n]));
    const same = sameObjects(blocks, was.blocks) && sameBesides(was, section, "blocks");
    return same ? was : { ...section, blocks };
  });
  const same = sameObjects(sections, drawn.sections) && sameBesides(drawn, next, "sections");
  return same ? drawn : { ...next, sections };
}
