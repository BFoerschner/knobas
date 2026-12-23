/**
 * **The page answers kept in memory** (spec #3047, #3058): the last {@link REMEMBERED_MOST} answers of the adapter pages'
 * reads, by address, for the session. An address among them paints from memory in the frame it is opened, and is read
 * from the source only once its pace has passed since that answer (`reads.svelte.ts`). This sits beside the held answer
 * (`sync.held_read`, ADR-0042), which answers across a start: memory answers within a session.
 *
 * Two kinds of answer are kept: the source's, with when it was read, and a draw from the mirror (or a held answer) asked
 * ahead for the addresses `J` and `K` lead to, which is never fresh and is read behind when opened. One store for the
 * window, so a page mounted again, or another page's reads, find what an earlier one read.
 */
import type { PageAddress, SourceView } from "../../ipc/entity";
import { NEW_KEY } from "./unread";

/** How many addresses are kept: the next past this pushes out the one least recently shown. */
export const REMEMBERED_MOST = 256;

/** One address's answer as kept. */
export interface Remembered {
  view: SourceView;
  /**
   * When the source gave it (`Date.now()`); `null` for a draw from the mirror or a held answer, or an answer a write on
   * its source may have overtaken since: those are read behind whenever opened.
   */
  readAt: number | null;
  /** The instant the held line says while the source is read behind: when it was read, or the draw's last sync. */
  heldAt: string | null;
  /** A draw from the mirror (#2738): its writes wait until the source answers. */
  synced: boolean;
  /** A write on the source may have overtaken this answer: still painted, but read behind (#3058). */
  stale?: boolean;
}

/**
 * The key an address's answer is kept and drawn under: `[source, address]` in one string. The one place it is built, so
 * `PageReads.drawn` and the page's checks against it agree, and {@link unfresh} can tell a source's keys by their start.
 */
export function addressKey(sourceId: string, address: PageAddress): string {
  return JSON.stringify([sourceId, address]);
}

/** By address ({@link addressKey}), least recently shown first. */
const remembered = new Map<string, Remembered>();

/** The answer kept for `at`, which now counts as the one most recently shown; `undefined` for none. */
export function recall(at: string): Remembered | undefined {
  const one = remembered.get(at);
  if (one !== undefined) {
    remembered.delete(at);
    remembered.set(at, one);
  }
  return one;
}

/** Whether an answer is kept for `at`, which leaves its place in the order as it was. */
export function remembers(at: string): boolean {
  return remembered.has(at);
}

/**
 * Keep `one` for `at`, as the one most recently shown, pushing out the least recently shown past the bound. A list narrowed
 * to its unread items (#3020) is not kept: each mark and each sync changes it, and the mirror draws it at once.
 */
export function remember(at: string, one: Remembered): void {
  if (at.includes(JSON.stringify(NEW_KEY))) return;
  remembered.delete(at);
  remembered.set(at, one);
  for (const oldest of remembered.keys()) {
    if (remembered.size <= REMEMBERED_MOST) break;
    remembered.delete(oldest);
  }
}

/** Keep nothing for `at`: the source says it brings no such page. */
export function forget(at: string): void {
  remembered.delete(at);
}

/**
 * A write was sent on source `sourceId`: its kept answers may show what the write changed as it was, so each is still
 * drawn but read behind when opened.
 */
export function unfresh(sourceId: string): void {
  // Every key of the source starts with its id as the array's first element ({@link addressKey}).
  const start = `[${JSON.stringify(sourceId)},`;
  for (const [at, one] of remembered) {
    if ((one.readAt !== null || one.stale !== true) && at.startsWith(start)) {
      remembered.set(at, { ...one, readAt: null, stale: true });
    }
  }
}

/** Tests only: keep nothing. */
export function forgetRemembered(): void {
  remembered.clear();
}
