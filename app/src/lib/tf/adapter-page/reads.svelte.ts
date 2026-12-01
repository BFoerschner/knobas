/**
 * **An adapter page's reads of its address** (#2726, #2730, ADR-0042): what the page draws and how it came to be.
 *
 * An address read before draws at once from the last answer knobas read for it (`page_held`), under the held line
 * that says from when, while the source is read behind it (`page_view`). The source's answer then lands over what is
 * drawn, replacing only what differs ({@link landOver}), so an unchanged block keeps its element. A read that fails
 * behind a drawn answer keeps the answer and says the failure in the held line. An address never read waits for the
 * source, as before.
 *
 * One instance per page: {@link PageReads.read} with a new address starts blank, unless only its view state changed (a
 * pill, the search, a tab: what is drawn stays until the new answer lands, #2734); with the same one it reads the source
 * again behind what is drawn (the page shown again; later the watch, #2742, and `R`).
 */
import { untrack } from "svelte";

import { ipcErrorMessage } from "../../ipc";
import type { PageAddress, ShownView, SourceView } from "../../ipc/entity";
import { unsent } from "./unsent";

/** The page's reads, injectable so a test needs no bridge. */
export interface PageReadPorts {
  pageView: (sourceId: string, address: PageAddress) => Promise<SourceView | null>;
  pageHeld: (sourceId: string, address: PageAddress) => Promise<ShownView | null>;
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

  readonly #ports: PageReadPorts;
  /** The address read last, as one string, and when the answer drawn for it was read. */
  #at: string | null = null;
  #drawnAt: string | null = null;
  /** Each read's turn: an answer of an earlier one lands nowhere. */
  #turn = 0;

  constructor(ports: PageReadPorts) {
    this.#ports = ports;
  }

  /**
   * Read `address` on `sourceId`: a new address starts blank and asks for its held answer beside the source. The same
   * address with nothing drawn yet asks for it again: a page hidden before its held answer landed let that one go.
   */
  read(sourceId: string, address: PageAddress): void {
    const turn = ++this.#turn;
    const at = JSON.stringify([sourceId, address]);
    let landed = false;
    const fresh = at !== this.#at;
    if (fresh) {
      // Only the view state changed (a pill, the search, a tab): what is drawn stays until the new address's answer
      // lands over it, so the filter bar keeps its field and its focus, and nothing goes blank under the press (#2734).
      // A kept answer keeps its held line too: it is still as old as it was, and the source is being read.
      const kept = this.#at !== null && untrack(() => this.view !== null) && samePlace(this.#at, at);
      this.#at = at;
      this.#drawnAt = null;
      if (!kept) {
        this.view = null;
        this.drawn = null;
        this.heldAt = null;
      }
      this.none = false;
      this.failed = null;
    }
    // Untracked: the page's read effect calls this, and must not read again each time an answer lands.
    if (fresh || untrack(() => this.view === null)) {
      this.#ports.pageHeld(sourceId, address).then(
        (held) => {
          if (turn !== this.#turn || landed || held === null || (this.view !== null && this.drawn === at)) return;
          const { held_at: heldAt, unsynced: _unsynced, tree_unkept: _unkept, ...view } = held;
          this.#drawnAt = heldAt ?? null;
          this.view = unsent(view);
          this.heldAt = heldAt ?? null;
          this.drawn = at;
        },
        () => {},
      );
    }
    this.#ports.pageView(sourceId, address).then(
      (view) => {
        if (turn !== this.#turn) return;
        landed = true;
        this.failed = null;
        this.heldAt = null;
        this.#drawnAt = new Date().toISOString();
        this.none = view === null;
        this.view = view === null ? null : landOver(this.view, unsent(view));
        this.drawn = view === null ? null : at;
      },
      (error: unknown) => {
        if (turn !== this.#turn) return;
        landed = true;
        this.failed = ipcErrorMessage(error);
        // Another address's answer, kept while this one was read, is not drawn under its failure.
        if (this.drawn !== at) {
          this.view = null;
          this.drawn = null;
        }
        this.heldAt = this.view === null ? null : this.#drawnAt;
      },
    );
  }

  /** Let no read under way land: the page is gone, or reads another address. */
  stop(): void {
    this.#turn += 1;
  }
}

/** Whether two reads' addresses (`[source, address]` in one string) are the same source's same path. */
function samePlace(one: string, other: string): boolean {
  const [a, b] = [JSON.parse(one) as [string, PageAddress], JSON.parse(other) as [string, PageAddress]];
  return a[0] === b[0] && a[1].page === b[1].page && a[1].path === b[1].path;
}

/**
 * `next` with every section and block that is unchanged from `drawn` kept as `drawn`'s own object, so what is drawn
 * from it is not drawn again: a new answer replaces only where it differs.
 */
export function landOver(drawn: SourceView | null, next: SourceView): SourceView {
  if (drawn === null) return next;
  const same = (left: unknown, right: unknown) => JSON.stringify(left) === JSON.stringify(right);
  const sections = next.sections.map((section) => {
    const was = drawn.sections.find((one) => one.id === section.id);
    if (was === undefined) return section;
    if (same(was, section)) return was;
    return { ...section, blocks: section.blocks.map((block, n) => (was.blocks[n] !== undefined && same(was.blocks[n], block) ? was.blocks[n] : block)) };
  });
  return same(drawn, next) ? drawn : { ...next, sections };
}
