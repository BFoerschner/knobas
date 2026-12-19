/**
 * **The marks a reader's items of an adapter page carry** (#3020, ADR-0073), as the window holds them: which items of
 * the lists drawn are unread and which are read, and the presses that change it. The backend holds the marks; nothing
 * is sent to a source.
 *
 * - **What stands is asked** ({@link ItemMarks.look}) for the items a table draws, and again after a mark or a sync.
 * - ***Mark … as read*** is drawn at once on the rows it names and written behind; one that fails puts them back and
 *   says so. It says how many it marked, with *Undo*, which takes back exactly those ({@link ItemMarks.mark}). *Mark as
 *   unread* and *Undo* draw what the backend says it took back: an item that changed since stays as it is.
 * - **Opening an item reads it** ({@link ItemMarks.opened}): the page tells each arrival at an address, and the backend
 *   writes only for an unread item.
 * - Every change asks the nav's counts again (`askCounts`), which the pages follow (`countsAsked`) for the numbers beside
 *   their rails.
 */
import { SvelteMap } from "svelte/reactivity";

import { ipcErrorMessage } from "../../ipc";
import { itemsStand, markItemOpened, markItemsRead, markItemsUnread, type ItemMarkScope, type PageAddress } from "../../ipc/entity";
import { push, undoable } from "../../shell/toasts.svelte";
import { thousands } from "../counted";
import { askCounts } from "./counts.svelte";

/** The marks' commands, injectable so a test needs no bridge. */
export interface ItemMarksPorts {
  stand: typeof itemsStand;
  mark: typeof markItemsRead;
  unmark: typeof markItemsUnread;
  opened: typeof markItemOpened;
}

const BRIDGE: ItemMarksPorts = { stand: itemsStand, mark: markItemsRead, unmark: markItemsUnread, opened: markItemOpened };

export type Stand = "unread" | "read";

export class ItemMarks {
  readonly #stand = new SvelteMap<string, Stand>();
  /** Moves with each press, so an answer asked before it never draws over it. */
  #pressed = 0;
  ports: ItemMarksPorts = BRIDGE;

  /** Whether item `id` is unread or read; `undefined` for one that can't be read, or not asked yet. */
  of(id: string): Stand | undefined {
    return this.#stand.get(id);
  }

  /** Ask what `ids` of source `sourceId` stand at: the items a list draws. */
  async look(sourceId: string, ids: readonly string[]): Promise<void> {
    if (ids.length === 0) return;
    const before = this.#pressed;
    const stand = await this.ports.stand(sourceId, [...ids]).catch(() => null);
    if (stand === null) return;
    // A press was made while it was asked: ask again, so what it answers is drawn after the press.
    if (before !== this.#pressed) return this.look(sourceId, ids);
    const now = new Map<string, Stand>([...stand.unread.map((id) => [id, "unread"] as const), ...stand.read.map((id) => [id, "read"] as const)]);
    for (const id of ids) this.#draw(id, now.get(id));
  }

  #draw(id: string, stand: Stand | undefined): void {
    if (this.#stand.get(id) === stand) return;
    if (stand === undefined) this.#stand.delete(id);
    else this.#stand.set(id, stand);
  }

  #changed(): void {
    this.#pressed += 1;
    askCounts();
  }

  /** *Mark … as read* over `scope`. A press on one row (`quiet`) says nothing, as Builds' row mark: its dot goes. */
  async mark(scope: ItemMarkScope, quiet = false): Promise<void> {
    this.#pressed += 1;
    const named = scope.type === "items" ? scope.items.filter((id) => this.of(id) === "unread") : [];
    for (const id of named) this.#draw(id, "read");
    try {
      const { items, at } = await this.ports.mark(scope);
      for (const id of items) if (this.#stand.has(id)) this.#draw(id, "read");
      this.#changed();
      if (quiet) return;
      if (items.length === 0) push({ text: "Nothing new to mark as read", subject: "items-read" });
      else undoable(`Marked ${thousands(items.length)} as read`, () => void this.unmark(items, at));
    } catch (cause) {
      for (const id of named) this.#draw(id, "unread");
      push({ text: `Could not mark as read: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /** *Mark as unread* on `items`, or with `at` the *Undo* of the press made at it. */
  async unmark(items: readonly string[], at?: string): Promise<void> {
    this.#pressed += 1;
    try {
      // An *Undo* leaves what changed since, so it draws what it took back and nothing ahead of it.
      const gone = await this.ports.unmark([...items], at);
      for (const id of gone) if (this.#stand.has(id)) this.#draw(id, "unread");
      this.#changed();
    } catch (cause) {
      push({ text: `Could not mark as unread: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /** The reader arrived at `address` of source `sourceId`: its item is read, if it was unread. */
  async opened(sourceId: string, address: PageAddress): Promise<void> {
    const read = await this.ports.opened(sourceId, address).catch(() => null);
    if (read === null) return;
    if (this.#stand.has(read)) this.#draw(read, "read");
    this.#changed();
  }

  /** Tests only: nothing held, the bridge's ports. */
  forget(): void {
    this.#stand.clear();
    this.#pressed = 0;
    this.ports = BRIDGE;
  }
}

/** The window's one store. */
export const itemMarks = new ItemMarks();
