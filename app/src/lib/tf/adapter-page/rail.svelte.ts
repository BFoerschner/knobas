/**
 * **An adapter page's rail** (spec #2719, #2735, ADR-0066): one tree of the page's scopes, every source that fills the
 * role a top row named as the reader named it in Settings, in the sources' order, and under each the rows its adapter
 * answered for it (`page_rail`, one source at a time: the adapter is never told of its siblings). There is no switch
 * between sources. The row picked is the scope whose items the table lists: the row whose address the page stands on.
 *
 * A source opens and shuts, and a row with rows under it folds, as the reader leaves it: both are kept per page in the
 * webview's `localStorage` (`knobas.page-rail.<page>`), as a sidebar's width is. A shut source is not read.
 *
 * Every source's rail is first drawn from the mirror (`page_rail_drawn`, #2739), asking the source nothing: after a
 * restart the whole tree stands before any source answers, and a shut source shows the counts of its last sync on its
 * top row. A source that never synced, or whose adapter draws nothing, has its top row alone until it answers.
 *
 * A count that names what the reader can read draws the unread ones (#3020, `unread.ts`), from the numbers knobas puts
 * beside either answer, read again alone after a mark ({@link PageRails.again}).
 */
import { ipcErrorMessage } from "../../ipc";
import type { PageRail, RailCount, RailRow, Tone, UnreadCount } from "../../ipc/entity";
import { keptValue, windowStorage, type KeptStorage, type KeptValue } from "../kept-value";
import { canonicalState, pageHash, type ViewState } from "./address";
import { countNew, parentsOf, rowMarks, type RowMarks } from "./unread";
import { backedOff, heldInFlight, PutOff, silentLine, unanswered, type ReadHow } from "./watch.svelte";

/**
 * Whether the watch's read `how` reads source `sourceId`'s rail behind (#2744), with `written` the source the page's
 * writes go to: a tick always does; a follow after a write (#2748) reads the written source's rail as a person's, since
 * it shows the write took (ADR-0042, condition 2), and every other source's behind, which the write did not touch.
 */
export function railBehind(how: ReadHow, sourceId: string, written: string | null): boolean {
  return how === "tick" || (how === "follow" && sourceId !== written);
}

/** The deepest a row of an adapter's rail is drawn, below its source's row: the rail's indents run out past it. */
export const RAIL_DEPTH = 7;

/** The most rows of one source's rail the tree holds; an adapter's scopes are a few dozen, and past it rows are left out. */
export const RAIL_ROWS = 500;

/** A source of the page: its id and the name the reader gave it. */
export interface RailSource {
  id: string;
  name: string;
}

/**
 * What one source's rail read came to: its rows (`null`: it brings no rail), and why its latest read failed. A failed
 * read keeps the rows last drawn (#2737), so one silent source blanks nothing.
 */
export interface RailAnswer {
  rail: PageRail | null;
  failed: string | null;
  /** Drawn from the mirror, as of the source's last sync, not read (#2739). */
  drawn?: boolean;
}

/** One line of the drawn tree: a row, or a line under a source that says why it has none. */
export type RailLine =
  | {
      kind: "row";
      /** The row's place in the tree: its source, then each key down to it. */
      key: string;
      /** The line it folds under; `null` for a source's own row. */
      parent: string | null;
      depth: number;
      label: string;
      tone: Tone | null;
      source: string;
      /** The source's own row, which knobas draws and names. */
      top: boolean;
      path: string;
      state: ViewState;
      href: string;
      /** Whether its fold is open; `null` for a row with nothing under it. */
      open: boolean | null;
      /** Its counts' columns (#2736), {@link RAIL_COUNTS} of them: each its count and the address it opens, or none. */
      counts: (RailCell | null)[];
      /** The item the row is a scope of (#2753), a parent whose menu offers *Keep finished…*; `null` for none. */
      entity: string | null;
      /** What its *Mark … as read* marks (#3020); `null` where its counts are the adapter's own. */
      marks: RowMarks | null;
    }
  | { kind: "note"; key: string; depth: number; text: string };

/** The count columns down the rail (#2736): an adapter's counts past them are not drawn. */
export const RAIL_COUNTS = 3;

/** One count's bubble: its words, its colour as Builds' rail names them, what it counts, and where it opens. */
export interface RailCell {
  text: string;
  bubble: "red" | "yellow" | "green" | "grey" | "blue";
  count: number;
  title: string;
  href: string;
}

/** A count as its bubble says it: nothing for a zero, which keeps its column, and *999+* past 999. */
export function countText(count: number): string {
  return count <= 0 ? "" : count > 999 ? "999+" : String(Math.trunc(count));
}

/** A tone as Builds' bubbles colour it. */
export const BUBBLE_OF: Record<Tone, RailCell["bubble"]> = { err: "red", warn: "yellow", ok: "green", muted: "grey", info: "blue" };

/**
 * The columns of `counts` on source `source`'s page `section`: the first {@link RAIL_COUNTS}, each in its own column, one
 * that can be read holding what is unread of `unread` under `parents` (`null`: the whole source).
 */
export function railCells(section: string, source: string, counts: readonly RailCount[], unread: readonly UnreadCount[] = [], parents: readonly string[] | null = null): (RailCell | null)[] {
  return Array.from({ length: RAIL_COUNTS }, (_, at) => {
    const count = counts[at];
    if (count === undefined) return null;
    const drawn = countNew(unread, count, parents);
    return {
      text: countText(drawn.count),
      bubble: BUBBLE_OF[count.tone],
      count: drawn.count,
      title: drawn.title,
      href: pageHash(section, source, count.path, canonicalState(drawn.state)),
    };
  });
}

/** What the rail keeps of the reader's: which sources are shut, and which folds stand otherwise than they start. */
export class RailMemory {
  /** The shut sources, by id. */
  shut = $state.raw<readonly string[]>([]);
  /** The folds the reader opened (`true`) or shut (`false`), by their line's key. */
  folds = $state.raw<Readonly<Record<string, boolean>>>({});
  readonly #kept: KeptValue;

  constructor(page: string, storage: () => KeptStorage | null = windowStorage) {
    this.#kept = keptValue(storage, `knobas.page-rail.${page}`);
    try {
      const kept = JSON.parse(this.#kept.read() ?? "{}") as { shut?: unknown; folds?: unknown };
      if (Array.isArray(kept.shut)) this.shut = kept.shut.filter((id): id is string => typeof id === "string");
      if (kept.folds !== null && typeof kept.folds === "object") {
        this.folds = Object.fromEntries(Object.entries(kept.folds).filter((entry): entry is [string, boolean] => typeof entry[1] === "boolean"));
      }
    } catch {
      // Nothing kept that reads: every source open, every fold as the adapter starts it.
    }
  }

  isShut(source: string): boolean {
    return this.shut.includes(source);
  }

  /** Whether the fold of line `key` is open: the reader's choice, else open unless the adapter starts it `folded`. */
  isOpen(key: string, folded: boolean): boolean {
    return this.folds[key] ?? !folded;
  }

  setShut(source: string, shut: boolean): void {
    this.shut = shut ? [...new Set([...this.shut, source])] : this.shut.filter((id) => id !== source);
    this.#keep();
  }

  setOpen(key: string, open: boolean): void {
    this.folds = { ...this.folds, [key]: open };
    this.#keep();
  }

  #keep() {
    this.#kept.write(JSON.stringify({ shut: this.shut, folds: this.folds }));
  }
}

/**
 * Every line of page `section`'s tree, folded or not: each source's row, then its rail's rows. `shown` marks the lines
 * drawn: under a shut source or a shut fold a line is in the tree, and not drawn.
 */
export function railTree(
  section: string,
  sources: readonly RailSource[],
  answers: ReadonlyMap<string, RailAnswer>,
  memory: Pick<RailMemory, "isShut" | "isOpen">,
): { line: RailLine; shown: boolean }[] {
  const out: { line: RailLine; shown: boolean }[] = [];
  for (const source of sources) {
    const answer = answers.get(source.id);
    const rows = answer?.rail?.rows ?? [];
    const unread = answer?.rail?.unread ?? [];
    const top = source.id;
    const open = !memory.isShut(source.id);
    out.push({
      line: {
        kind: "row",
        key: top,
        parent: null,
        depth: 0,
        label: source.name,
        tone: null,
        source: source.id,
        top: true,
        path: "",
        state: {},
        href: pageHash(section, source.id, ""),
        open,
        counts: railCells(section, source.id, answer?.rail?.counts ?? [], unread),
        entity: null,
        marks: rowMarks(unread, answer?.rail?.counts ?? [], null),
      },
      shown: true,
    });
    // A silent source (#2737): its rows stay as last drawn, and a line under its top row says it did not answer and why.
    if (answer !== undefined && answer.failed !== null) out.push({ line: { kind: "note", key: `${top}\u0000failed`, depth: 1, text: silentLine(answer.failed) }, shown: open });
    let left = RAIL_ROWS;
    const walk = (list: readonly RailRow[], parent: string, depth: number, shown: boolean) => {
      const seen = new Set<string>();
      for (const row of list) {
        if (left <= 0) return;
        if (seen.has(row.key)) continue;
        left -= 1;
        seen.add(row.key);
        const key = `${parent}\u0000${row.key}`;
        const under = depth < RAIL_DEPTH && row.rows.length > 0;
        const rowOpen = under ? memory.isOpen(key, row.folded) : null;
        const state = canonicalState(row.state);
        const parents = parentsOf(row);
        out.push({
          line: {
            kind: "row",
            key,
            parent,
            depth,
            label: row.label,
            tone: row.tone,
            source: source.id,
            top: false,
            path: row.path,
            state,
            href: pageHash(section, source.id, row.path, state),
            open: rowOpen,
            counts: railCells(section, source.id, row.counts, unread, parents),
            entity: row.entity ?? null,
            marks: rowMarks(unread, row.counts, parents),
          },
          shown,
        });
        if (under) walk(row.rows, key, depth + 1, shown && rowOpen === true);
      }
    };
    walk(rows, top, 1, open);
  }
  return out;
}

/** Where the page stands: the source whose address is shown, its path and its view state. */
export interface RailHere {
  source: string;
  path: string;
  state: ViewState;
}

/**
 * The key of the row picked, which the rail marks: of the rows on the source and path the page stands on whose view
 * state the address holds (every key the row sets, with the same values), the one that sets the most, the deeper on a
 * tie. Inside a shut fold or a shut source it is the nearest line drawn above it. `null` where no row is the address.
 */
export function pickedLine(tree: readonly { line: RailLine; shown: boolean }[], here: RailHere | null): string | null {
  if (here === null) return null;
  let best: { line: Extract<RailLine, { kind: "row" }>; score: number } | null = null;
  for (const { line } of tree) {
    if (line.kind !== "row" || line.source !== here.source || line.path !== here.path) continue;
    const keys = Object.keys(line.state);
    if (!keys.every((key) => sameValues(line.state[key] ?? [], here.state[key] ?? []))) continue;
    const score = keys.length * 1000 + line.depth;
    if (best === null || score > best.score) best = { line, score };
  }
  const byKey = new Map(tree.map((entry) => [entry.line.key, entry]));
  let at: string | null = best?.line.key ?? null;
  while (at !== null && byKey.get(at)?.shown !== true) {
    const entry = byKey.get(at);
    at = entry?.line.kind === "row" ? entry.line.parent : null;
  }
  return at;
}

function sameValues(one: readonly string[], other: readonly string[]): boolean {
  return one.length === other.length && one.every((value) => other.includes(value));
}

/** The page's reads of its sources' rails, injectable so a test needs no bridge. */
export interface RailPorts {
  /** `behind`: the watch's tick, in the background lane (#2744); a press and the rail's own reads are a person's. */
  pageRail: (sourceId: string, page: string, behind: boolean, signal?: AbortSignal) => Promise<PageRail | null>;
  /** The rail drawn from the mirror, asking the source nothing (#2739). */
  pageRailDrawn: (sourceId: string, page: string) => Promise<PageRail | null>;
  /** The unread numbers beside a source's rail, read again alone (#3020). */
  pageUnread: (sourceId: string, page: string) => Promise<UnreadCount[]>;
}

/** Each source's rail, read once per {@link PageRails.read}; an answer of an earlier read lands nowhere. */
export class PageRails {
  answers = $state.raw<ReadonlyMap<string, RailAnswer>>(new Map());
  readonly #ports: RailPorts;
  #turn = new Map<string, number>();
  /** The sources whose latest read is still out, by that read's turn. */
  #out = new Map<string, number>();
  /** Each silent source: how many of its rail reads failed in a row, and when the latest of them was asked (#2770). */
  #silence = new Map<string, { fails: number; asked: number }>();
  /** Each source's unread numbers read alone ({@link again}): the turn of the last ask, and what it answered. */
  #unread = new Map<string, { turn: number; held: UnreadCount[] | null }>();

  constructor(ports: RailPorts) {
    this.#ports = ports;
  }

  /**
   * Read source `sourceId`'s rail of page `page` (its role), and draw it when it lands. It counts toward the four of the
   * source's page reads in flight (`heldInFlight`, #2744), and `behind` sends it in the background lane, as a tick, in
   * the source's one tick slot (#3057).
   */
  read(sourceId: string, page: string, behind = false): void {
    const turn = (this.#turn.get(sourceId) ?? 0) + 1;
    const asked = Date.now();
    this.#turn.set(sourceId, turn);
    this.#out.set(sourceId, turn);
    const beside = this.#beside(sourceId);
    /** Land the answer of this turn's read; `false` for one a later read overtook. */
    const land = (answer: (was: RailAnswer | undefined) => RailAnswer): boolean => {
      if (this.#out.get(sourceId) === turn) this.#out.delete(sourceId);
      if (this.#turn.get(sourceId) !== turn) return false;
      this.answers = new Map(this.answers).set(sourceId, answer(this.answers.get(sourceId)));
      return true;
    };
    // A tick goes under the signal `heldInFlight` hands it, so a person's read can call it off for its slot.
    const send = (sent?: AbortSignal) => this.#ports.pageRail(sourceId, page, behind, sent);
    heldInFlight(sourceId, send, undefined, { tick: behind }).then(
      (rail) => {
        if (!land(() => ({ rail: beside(rail), failed: null }))) return;
        unanswered.delete(sourceId);
        this.#silence.delete(sourceId);
      },
      // The rows last drawn stay, read or drawn from the mirror, and no later draw lands over the failure (#2737). The
      // source's health line says why too.
      (error: unknown) => {
        // A tick that gave its slot to a person's read is no failure: the rows stand, and the next tick reads again.
        if (error instanceof PutOff) {
          if (this.#out.get(sourceId) === turn) this.#out.delete(sourceId);
          return;
        }
        const why = ipcErrorMessage(error);
        if (!land((was) => ({ rail: was?.rail ?? null, failed: why }))) return;
        unanswered.set(sourceId, why);
        this.#silence.set(sourceId, { fails: (this.#silence.get(sourceId)?.fails ?? 0) + 1, asked });
      },
    );
  }

  /**
   * Whether the watch's own read (a tick, a follow) asks source `sourceId`'s rail now, with `every` the watch's
   * milliseconds between reads (user story 48, ADR-0067): a source that answers, each time; a silent one half as often
   * for each read that failed in a row, counted from when the last was asked, up to a minute. A press asks it whatever
   * this says.
   */
  due(sourceId: string, every: number, now: number = Date.now()): boolean {
    const silence = this.#silence.get(sourceId);
    return silence === undefined || now - silence.asked >= backedOff(every, silence.fails);
  }

  /**
   * Draw source `sourceId`'s rail of page `page` from the mirror (#2739): it lands where the source has not answered
   * since, so a read's rows are never put back by an older sync's; `over` lands it over a read's answer too, for a source
   * the reader shut, which keeps the counts of its last sync. Nothing drawn leaves what stands. Asks the source nothing,
   * so it counts toward no cap.
   */
  draw(sourceId: string, page: string, over = false): void {
    const turn = this.#turn.get(sourceId) ?? 0;
    const beside = this.#beside(sourceId);
    this.#ports.pageRailDrawn(sourceId, page).then(
      (rail) => {
        if (rail === null) return;
        const now = this.answers.get(sourceId);
        const read = now !== undefined && now.drawn !== true;
        if (read && !(over && this.#turn.get(sourceId) === turn)) return;
        this.answers = new Map(this.answers).set(sourceId, { rail: beside(rail), failed: null, drawn: true });
      },
      () => {},
    );
  }

  /**
   * A rail asked for now, with the unread numbers that are newest when it lands: its own, or those {@link again} asked
   * for since, so a read that was out while the reader marked something never draws the old numbers back.
   */
  #beside(sourceId: string): (rail: PageRail | null) => PageRail | null {
    const asked = this.#unread.get(sourceId)?.turn ?? 0;
    return (rail) => {
      const now = this.#unread.get(sourceId);
      if (rail === null || now === undefined || now.turn === asked) return rail;
      // Asked for and not back yet: what stands stays until it is.
      return { ...rail, unread: now.held ?? this.answers.get(sourceId)?.rail?.unread ?? rail.unread ?? [] };
    };
  }

  /** Read the unread numbers beside source `sourceId`'s rail of page `page` again (#3020): after a mark, or a sync. */
  again(sourceId: string, page: string): void {
    const turn = (this.#unread.get(sourceId)?.turn ?? 0) + 1;
    this.#unread.set(sourceId, { turn, held: null });
    this.#ports.pageUnread(sourceId, page).then(
      (unread) => {
        if (this.#unread.get(sourceId)?.turn !== turn) return;
        this.#unread.set(sourceId, { turn, held: unread });
        const was = this.answers.get(sourceId);
        if (was === undefined || was.rail === null) return;
        this.answers = new Map(this.answers).set(sourceId, { ...was, rail: { ...was.rail, unread } });
      },
      () => {},
    );
  }

  /**
   * The reader shut source `sourceId` (user story 17): it is asked nothing from now, so nothing says it does not answer
   * (#2770). Its rows stay as last drawn, a read of it still out lands nowhere, and opened, it is asked afresh.
   */
  shut(sourceId: string): void {
    this.#turn.set(sourceId, (this.#turn.get(sourceId) ?? 0) + 1);
    this.#out.delete(sourceId);
    this.#silence.delete(sourceId);
    unanswered.delete(sourceId);
    const was = this.answers.get(sourceId);
    if (was !== undefined && was.failed !== null) this.answers = new Map(this.answers).set(sourceId, { ...was, failed: null });
  }

  /** The sources whose latest rail read failed (#2737): silent, until one answers again. */
  silent(): string[] {
    return [...this.answers].filter(([, answer]) => answer.failed !== null).map(([id]) => id);
  }

  /** Whether the latest read of `sourceId`'s rail is still out: the watch's tick asks none beside it. */
  reading(sourceId: string): boolean {
    return this.#out.has(sourceId);
  }

  /** Let no read under way land: the page is gone, or hidden. */
  stop(): void {
    for (const [id, turn] of this.#turn) this.#turn.set(id, turn + 1);
  }
}
