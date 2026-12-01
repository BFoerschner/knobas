/**
 * **The rows a read left out, read by their keys** (spec #2719, #2766, ADR-0067): a watched table keeps a row where
 * the reader had it when a later answer of its address leaves it out, because it stopped matching the reader's filter
 * (a running transfer under *running* that finished), until the reader filters again (#2745). The adapter filters, so
 * its answer cannot say the row's new state: after each read of the address that answered, the page asks the source
 * for those keys (`page_rows`), in the background lane and within its four page reads in flight, and the table draws
 * each row as answered, in its new state where it stood. A key the source no longer knows is muted, as last answered;
 * so is every row of a source that reads no rows by key, and one whose read failed before it was ever answered.
 *
 * Kept for the address drawn alone: another address, the reader's filter, starts again, as the table's places do.
 */
import type { PageAddress, TableRow } from "../../ipc/entity";
import { heldToFour } from "./watch.svelte";

/** The most keys one read asks for: the rows left out a reader has scrolled through, not a whole history. */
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
  pageRows: (sourceId: string, address: PageAddress, keys: readonly string[]) => Promise<TableRow[] | null>;
}

export class LeftOut {
  /** The address the rows below are of, as `[source, address]` in one string. */
  #at: string | null = null;
  #rows = $state.raw<ReadonlyMap<string, LeftOutRow>>(new Map());
  /** The sources that answered no rows by key: their rows left out are muted, and they are not asked again. */
  #none = new Set<string>();
  /** Moves on a new address and on {@link LeftOut.stop}: an answer of an earlier one lands nowhere. */
  #turn = 0;
  /** Each ask's number, and the last that landed: a slower earlier answer never lands over a later one. */
  #asked = 0;
  #landed = 0;
  readonly #ports: LeftOutPorts;

  constructor(ports: LeftOutPorts) {
    this.#ports = ports;
  }

  /** What the page knows of the row keyed `key` that address `at`'s answer left out; `undefined` for one never asked. */
  of(at: string | null, key: string): LeftOutRow | undefined {
    if (at === null || at !== this.#at) return undefined;
    const [sourceId] = JSON.parse(at) as [string];
    return this.#none.has(sourceId) ? unknown(undefined) : this.#rows.get(key);
  }

  /**
   * Ask the source of address `at` (`[source, address]` in one string) for the rows keyed `keys` that its answer just
   * drawn left out: each not answered before waits, drawn as it was, until the source answers; one answered before
   * keeps that answer until then. A new address forgets the last one's.
   */
  ask(at: string, keys: readonly string[]): void {
    if (at !== this.#at) {
      this.#at = at;
      this.#rows = new Map();
      this.#turn += 1;
    }
    const [sourceId, address] = JSON.parse(at) as [string, PageAddress];
    const [turn, nth] = [this.#turn, ++this.#asked];
    const lands = () => turn === this.#turn && nth > this.#landed && ((this.#landed = nth), true);
    if (keys.length === 0 || this.#none.has(sourceId)) return;
    const asked = keys.slice(0, LEFT_OUT_MOST);
    const waiting = new Map(this.#rows);
    for (const key of asked) if (!waiting.has(key)) waiting.set(key, "waiting");
    this.#rows = waiting;
    // A read of the source as the page's are, so it counts toward their four in flight (#2744).
    heldToFour(sourceId, () => this.#ports.pageRows(sourceId, address, asked)).then(
      (rows) => {
        if (!lands()) return;
        if (rows === null) {
          this.#none.add(sourceId);
          this.#rows = new Map();
          return;
        }
        const answered = new Map(rows.map((row) => [row.key, row]));
        const next = new Map(this.#rows);
        for (const key of asked) {
          const row = answered.get(key);
          next.set(key, row === undefined ? unknown(next.get(key)) : { row, muted: false });
        }
        this.#rows = next;
      },
      () => {
        if (!lands()) return;
        // The rows stay as they were drawn: one answered before keeps it, one never answered is muted, as last answered.
        this.#rows = new Map([...this.#rows].map(([key, known]) => [key, known === "waiting" ? unknown(known) : known]));
      },
    );
  }

  /** Let no read under way land. */
  stop(): void {
    this.#turn += 1;
  }
}
