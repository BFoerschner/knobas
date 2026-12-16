/**
 * **What a call tree keeps while the reader jumps in it** (#2982): the block's {@link TreeState}, its own scroll, the row
 * that holds the keys, and its branch reads. An adapter page keeps one per source (`TfAdapterPage.svelte`), so a press on
 * a row's chip, which opens another address, and *Back* find the tree as the reader left it, whether the block was drawn anew
 * or not; an item's detail, which stands on no page, gives each block one of its own.
 */
import { ipcErrorMessage } from "../../ipc";
import type { CallRow } from "../../ipc/entity";
import { EMPTY_TREE, landed, marked, placed, reading, toggled, wayToPath, type TreeState } from "./call-tree";

/** Reads the children of the row keyed `key` of the address drawn: `null` where the source reads none. */
export type BranchRead = (key: string) => Promise<CallRow[] | null>;

export class TreeKeep {
  /** The tree's folds, branches and the row last `here`. */
  state = $state.raw<TreeState>(EMPTY_TREE);
  /** The key of the row that holds the keys (roving `tabindex`): `here` until the reader moves. */
  active = $state<string | null>(null);
  /** The block's own scroll, as the reader left it. */
  scroll = 0;
  /** The tree was started afresh and `here` not yet brought into view in the block. */
  bring = false;
  /** Where the block stood in the page's scroller as a press on a chip left `from` for `to`: kept until the source answers (#3035). */
  anchor: { top: number; from: string | null; to: string | null } | null = null;
  /** The answer last placed. */
  #rows: readonly CallRow[] | null = null;
  /** Each key's last read, by its turn: the answer of an earlier one lands nowhere. */
  #turns = new Map<string, number>();

  /** Place the answer `rows` over what is kept (`placed`); the same answer again changes nothing. */
  place(rows: readonly CallRow[]): void {
    if (rows === this.#rows) return;
    this.#rows = rows;
    const next = placed(this.state, rows);
    if (next.fresh) {
      // Reads out for the tree left go nowhere.
      this.#turns.clear();
      this.bring = true;
      this.scroll = 0;
      this.anchor = null;
      this.active = next.here;
    } else if (next.here !== this.state.here && next.here !== null) {
      this.active = next.here;
    }
    this.state = next;
  }

  /** Move the mark at once to the row whose chip leads to `path` on a jump (#3035), before any answer lands. */
  mark(path: string): void {
    if (this.anchor !== null && this.anchor.to !== path) this.anchor = null;
    const next = marked(this.#rows ?? [], this.state, path);
    if (next === this.state) return;
    if (next.here !== this.state.here && next.here !== null) this.active = next.here;
    this.state = next;
  }

  /** Fold or open the row keyed `key`; opened with its children unsent, they are read again (`read`). */
  toggle(key: string, open: boolean, unsent: boolean, read: BranchRead | null): void {
    this.state = toggled(this.state, key, open);
    if (open && unsent) this.read(key, read);
  }

  /** Read the children of the row keyed `key` with `read`; with none, the row says they can't be read here. */
  read(key: string, read: BranchRead | null): void {
    if (read === null) {
      this.state = landed(this.state, key, { none: true });
      return;
    }
    const turn = (this.#turns.get(key) ?? 0) + 1;
    this.#turns.set(key, turn);
    this.state = reading(this.state, key);
    read(key).then(
      (rows) => {
        if (this.#turns.get(key) === turn) this.state = landed(this.state, key, rows === null ? { none: true } : { rows });
      },
      (error: unknown) => {
        if (this.#turns.get(key) === turn) this.state = landed(this.state, key, { failed: ipcErrorMessage(error) });
      },
    );
  }

  /** Whether a row of the tree, sent or read, leads to `path`: a press on it, or *Back* to it, keeps the tree drawn. */
  leadsTo(path: string): boolean {
    return wayToPath(this.#rows ?? [], this.state, path) !== null;
  }
}
