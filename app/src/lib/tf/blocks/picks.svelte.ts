/**
 * The rows the reader picked on an adapter page's table (spec #2784, #2799), to take a bulk action together. Picks
 * are the shell's, kept by row key: never in the address, cleared when the reader filters (another address drawn), and
 * kept when a read lands. The table (`TfBlockTable.svelte`) owns one, draws a box on every row while a row carries a
 * bulk-able action ({@link bulkable}), and clears it on `Esc` before the page's own `Esc`.
 *
 * Not to be confused with the table's picked row (`aria-selected`), the one the arrows move and `Enter` opens.
 */
import type { TableRow, ViewAction } from "../../ipc/entity";

/** Whether `action` may be taken on several picked rows at once: the adapter marks it (`ViewAction.bulk`). */
export const bulkable = (action: ViewAction): boolean => action.bulk === true;

/** Whether a table draws its pick boxes: one of its rows carries a bulk-able action. */
export const picking = (rows: readonly TableRow[]): boolean => rows.some((row) => (row.actions ?? []).some(bulkable));

export class Picks {
  /** The picked rows' keys. A new set on every change, so a read of it is a read of the whole. */
  #keys = $state.raw<ReadonlySet<string>>(new Set());
  /** The key a shift-click stretches from: the row last picked or unpicked on its own. */
  #anchor: string | null = null;

  /** The picked rows' keys, in the order they were picked. */
  get keys(): ReadonlySet<string> {
    return this.#keys;
  }

  get size(): number {
    return this.#keys.size;
  }

  has(key: string): boolean {
    return this.#keys.has(key);
  }

  /** Picks the row keyed `key`, or unpicks it if picked, and stretches the next range from it. */
  flip(key: string): void {
    const next = new Set(this.#keys);
    if (!next.delete(key)) next.add(key);
    this.#keys = next;
    this.#anchor = key;
  }

  /**
   * A shift-click on the row keyed `key`: picks every row of `order` from the anchor to it, both included. With no
   * anchor in `order`, it picks or unpicks that row alone, as a plain press does.
   */
  stretch(order: readonly string[], key: string): void {
    const from = this.#anchor === null ? -1 : order.indexOf(this.#anchor);
    const to = order.indexOf(key);
    if (from === -1 || to === -1) return this.flip(key);
    const next = new Set(this.#keys);
    for (const one of order.slice(Math.min(from, to), Math.max(from, to) + 1)) next.add(one);
    this.#keys = next;
  }

  /** The header's box: picks every row of `order`, or clears the picks when each of them is picked already. */
  every(order: readonly string[]): void {
    if (order.length > 0 && order.every((key) => this.#keys.has(key))) return this.clear();
    this.#keys = new Set([...this.#keys, ...order]);
  }

  /** Whether every row of `order` is picked, and whether only some are: the header box's tick and its dash. */
  standing(order: readonly string[]): { all: boolean; some: boolean } {
    if (this.#keys.size === 0) return { all: false, some: false };
    const count = order.reduce((n, key) => n + (this.#keys.has(key) ? 1 : 0), 0);
    return { all: count > 0 && count === order.length, some: count > 0 && count < order.length };
  }

  /** The rows of `rows` that are picked, in the table's order. */
  of(rows: readonly TableRow[]): TableRow[] {
    return this.#keys.size === 0 ? [] : rows.filter((row) => this.#keys.has(row.key));
  }

  /** Keeps only the picks of `order`'s rows: a row no longer drawn can be neither seen nor acted on. */
  keep(order: readonly string[]): void {
    if (this.#keys.size === 0) return;
    const drawn = new Set(order);
    if ([...this.#keys].every((key) => drawn.has(key))) return;
    this.#keys = new Set([...this.#keys].filter((key) => drawn.has(key)));
    if (this.#anchor !== null && !drawn.has(this.#anchor)) this.#anchor = null;
  }

  clear(): void {
    this.#anchor = null;
    if (this.#keys.size > 0) this.#keys = new Set();
  }
}
