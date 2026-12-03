/**
 * **The rows a read left out, read by their keys** (spec #2719, #2766, ADR-0067): a watched table keeps a row where
 * the reader had it when a later answer of its address leaves it out, because it stopped matching the reader's filter
 * (a running transfer under *running* that finished), until the reader filters again (#2745). The adapter filters, so
 * its answer cannot say the row's new state: after each read of the address that answered, the page asks the source
 * for those keys (`page_rows`), in the background lane and within its four page reads in flight, and the table draws
 * each row as answered, in its new state where it stood. A key the source no longer knows is muted, as last answered;
 * so is every row of a source that reads no rows by key. A read that fails says nothing of a key: its rows stay as
 * drawn, and the next read asks again.
 *
 * Kept for the address drawn alone: another address, the reader's filter, starts again, as the table's places do. One
 * for each table of the view, named by its `id` (#2773): each table's keys are asked of the source naming that table,
 * and its answers land in it alone.
 */
import type { PageAddress, TableRow } from "../../ipc/entity";
import { heldInFlight } from "./watch.svelte";

/** The most keys one read asks for: a table that holds more is read in turns, the least lately asked first. */
export const LEFT_OUT_MOST = 200;

/**
 * What the page knows of a row left out: asked and not yet answered (drawn as it was), or the row as the source last
 * answered it by its key (`null`: never), muted once the source no longer knows the key.
 */
export type LeftOutRow = "waiting" | { row: TableRow | null; muted: boolean };

/** A key the source does not know: muted, as the source last answered it. */
const unknown = (was: LeftOutRow | undefined): LeftOutRow => ({ row: typeof was === "object" ? was.row : null, muted: true });

/** The read, injectable so a test needs no bridge. */
export interface LeftOutPorts {
  pageRows: (sourceId: string, address: PageAddress, table: string, keys: readonly string[]) => Promise<TableRow[] | null>;
}

export class LeftOut {
  /** The address the rows below are of, as `[source, address]` in one string. */
  #at: string | null = null;
  /** Its source, page and path, as `[source, page, path]` in one string: what no rows by key is remembered for. */
  #place: string | null = null;
  #rows = $state.raw<ReadonlyMap<string, LeftOutRow>>(new Map());
  /** The places whose source answered no rows by key: their rows left out are muted, and they are not asked again. */
  #none = new Set<string>();
  /** Moves on a new address and on {@link LeftOut.stop}: an answer of an earlier one lands nowhere. */
  #turn = 0;
  /** The turn whose read by key is still out, if one is: one at a time, as a catch-up (`catch-up.ts`). */
  #out: number | null = null;
  /** The keys of the last read that landed while one was out: asked the moment it lands, as no read may follow. */
  #again: readonly string[] | null = null;
  /** Each ask's number, and the number of the last ask each key of the address was in: the least lately asked go first. */
  #asked = 0;
  #askedAt = new Map<string, number>();
  readonly #ports: LeftOutPorts;
  /** The table's `id`, empty for the view's table that names none: what each read by key names. */
  readonly #table: string;

  constructor(ports: LeftOutPorts, table = "") {
    this.#ports = ports;
    this.#table = table;
  }

  /** What the page knows of the row keyed `key` that address `at`'s answer left out; `undefined` for one never asked. */
  of(at: string | null, key: string): LeftOutRow | undefined {
    if (at === null || at !== this.#at) return undefined;
    return this.#none.has(this.#place!) ? unknown(undefined) : this.#rows.get(key);
  }

  /** The rows of address `at` the source last answered by their keys and still knows, as drawn: their new state. */
  answered(at: string | null): TableRow[] {
    if (at === null || at !== this.#at) return [];
    return [...this.#rows.values()].flatMap((known) => (typeof known === "object" && known.row !== null && !known.muted ? [known.row] : []));
  }

  /**
   * Ask the source of address `at` (`[source, address]` in one string) for the rows keyed `keys` that its answer just
   * drawn left out: each not answered before waits, drawn as it was, until the source answers; one answered before
   * keeps that answer until then. A new address forgets the last one's. While the address's last ask is out, the keys
   * wait and are asked the moment it lands. At most {@link LEFT_OUT_MOST} keys, those asked least lately first, so past that the rest are
   * read on the reads after. Settles once this ask's answer has landed, `true` where it brought rows; `false` at once
   * where nothing was asked.
   */
  ask(at: string, keys: readonly string[]): Promise<boolean> {
    const [sourceId, address] = JSON.parse(at) as [string, PageAddress];
    if (at !== this.#at) {
      this.#at = at;
      this.#place = JSON.stringify([sourceId, address.page, address.path]);
      this.#rows = new Map();
      this.#askedAt = new Map();
      this.#again = null;
      this.#turn += 1;
    }
    const [turn, place, nth] = [this.#turn, this.#place!, ++this.#asked];
    if (keys.length === 0 || this.#none.has(place)) return Promise.resolve(false);
    if (this.#out === turn) {
      this.#again = keys;
      return Promise.resolve(false);
    }
    // A stable sort: a key never asked (0) before every other, in the table's order.
    const asked = [...keys].sort((a, b) => (this.#askedAt.get(a) ?? 0) - (this.#askedAt.get(b) ?? 0)).slice(0, LEFT_OUT_MOST);
    for (const key of asked) this.#askedAt.set(key, nth);
    const waiting = new Map(this.#rows);
    for (const key of asked) if (!waiting.has(key)) waiting.set(key, "waiting");
    this.#rows = waiting;
    this.#out = turn;
    const lands = () => {
      if (this.#out === turn) this.#out = null;
      return turn === this.#turn;
    };
    /** The keys that waited while this read was out, asked now. */
    const again = () => {
      const keys = this.#again;
      this.#again = null;
      if (keys !== null && turn === this.#turn && this.#at !== null) void this.ask(this.#at, keys);
    };
    // A read of the source as the page's are, so it counts toward their four in flight (#2744).
    return heldInFlight(sourceId, () => this.#ports.pageRows(sourceId, address, this.#table, asked)).then(
      (rows) => {
        if (!lands()) return false;
        if (rows === null) {
          this.#none.add(place);
          this.#rows = new Map();
          this.#again = null;
          return false;
        }
        const answered = new Map(rows.map((row) => [row.key, row]));
        const next = new Map(this.#rows);
        for (const key of asked) {
          const row = answered.get(key);
          next.set(key, row === undefined ? unknown(next.get(key)) : { row, muted: false });
        }
        this.#rows = next;
        again();
        return rows.length > 0;
      },
      () => {
        if (!lands()) return false;
        // The rows stay as they were drawn: one answered before keeps that answer, one never answered is drawn as it was,
        // unmuted, and asked again by the next read. Muted only once the source says it no longer knows the key.
        this.#rows = new Map([...this.#rows].filter(([, known]) => known !== "waiting"));
        again();
        return false;
      },
    );
  }

  /** Let no read under way land. */
  stop(): void {
    this.#turn += 1;
    this.#out = null;
    this.#again = null;
  }
}
