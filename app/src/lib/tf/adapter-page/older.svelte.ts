/**
 * **The rows of a page's table past what the mirror keeps** (spec #2719, #2747): read from the source as the reader
 * reaches the table's end, a page at a time (`page_older`), each answer the source's items before the table's last row
 * drawn as its rows, joining under it, until the source says its history starts there. Nothing read so is kept but here,
 * for the address drawn: another address, a pill or a search, starts again from its own table. Each read counts toward
 * the four of the source's page reads in flight (`heldInFlight`). One for each table of the view that reads its older
 * rows, named by its `id` (#2773): each reads and holds its own.
 */
import { ipcErrorMessage } from "../../ipc";
import type { PageAddress, TableRow } from "../../ipc/entity";
import type { PageOlder } from "../../ipc/sources";
import { heldInFlight } from "./watch.svelte";

/** How many rows one read past the table asks for. */
export const OLDER_PAGE = 50;

/**
 * Where the reading of older rows stands: more to read, a read out, the start of the history, or why the last failed;
 * or waiting for the source's answer, while what is drawn is the mirror's draw (#2738), whose short table would read
 * rows the source's own table lists.
 */
export type OlderState = "more" | "reading" | "end" | "waiting" | { failed: string };

/** The read, injectable so a test needs no bridge. */
export interface OlderPorts {
  pageOlder: (sourceId: string, address: PageAddress, table: string, before: string, count: number) => Promise<PageOlder | null>;
}

export class OlderRows {
  /** The address the rows below are read for, as `[source, address]` in one string. */
  #at = $state<string | null>(null);
  #rows = $state.raw<readonly TableRow[]>([]);
  #state = $state<OlderState>("more");
  #turn = 0;
  readonly #ports: OlderPorts;
  /** The table's `id`, empty for the view's table that names none: what each read names. */
  readonly #table: string;

  constructor(ports: OlderPorts, table = "") {
    this.#ports = ports;
    this.#table = table;
  }

  /** The rows read past the table of address `at`, newest first; none for another address. */
  rows(at: string | null): readonly TableRow[] {
    return at !== null && at === this.#at ? this.#rows : [];
  }

  /** Where the reading for address `at` stands. */
  state(at: string | null): OlderState {
    return at !== null && at === this.#at ? this.#state : "more";
  }

  /**
   * Read the rows of address `at` (`[source, address]` in one string) before the row keyed `before` (empty: a table
   * with no row): nothing while a read is out or the history has started; a new address starts again.
   */
  more(at: string, before: string): void {
    if (at !== this.#at) {
      this.#at = at;
      this.#rows = [];
      this.#state = "more";
      this.#turn += 1;
    }
    if (this.#state === "reading" || this.#state === "end") return;
    const turn = ++this.#turn;
    this.#state = "reading";
    const [sourceId, address] = JSON.parse(at) as [string, PageAddress];
    // A read of the source as the page's are, so it counts toward their four in flight (#2744).
    heldInFlight(sourceId, () => this.#ports.pageOlder(sourceId, address, this.#table, before, OLDER_PAGE)).then(
      (older) => {
        if (turn !== this.#turn) return;
        if (older === null) {
          this.#state = "end";
          return;
        }
        const seen = new Set(this.#rows.map((row) => row.key));
        const joined = older.rows.filter((row) => !seen.has(row.key));
        this.#rows = [...this.#rows, ...joined];
        // An answer that brings no row past the last stops here: the next read would ask before the same row again.
        this.#state = older.end || joined.length === 0 ? "end" : "more";
      },
      (error: unknown) => {
        if (turn !== this.#turn) return;
        this.#state = { failed: ipcErrorMessage(error) };
      },
    );
  }

  /** Let no read under way land. */
  stop(): void {
    this.#turn += 1;
    if (this.#state === "reading") this.#state = "more";
  }
}
