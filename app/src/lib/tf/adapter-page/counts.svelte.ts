/**
 * **The counts on an adapter page's nav entry** (spec #2719, #2741): the items that wait for the reader (`warn`, amber)
 * and the ones that failed (`err`, red), as `page_counts` reads them from the mirror over the sources whose *Count on
 * the navigation* is on. A closed page costs no request to its source: the counts are read again when a run or a
 * refresh changed a page source's items, when the pages or a switch changed, when a state's
 * colour was set, and when the reader marked or opened an item that can be read (#3020).
 *
 * The shell hands this the read ({@link useCountsRead}) and asks ({@link askCounts}); one read is in flight at a time,
 * and asks while it is out make one more read after it, so a burst of refreshes is two reads, not one per refresh.
 */
import type { Tone } from "../../ipc/entity";
import type { PageCounts } from "../../ipc/sources";
import { pageSectionId } from "./address";

/** What the nav draws beside a page's entry: zero draws nothing. */
export interface NavCounts {
  readonly warn: number;
  readonly err: number;
}

/** The counts by section id, as last read. */
let held = $state.raw<ReadonlyMap<string, NavCounts>>(new Map());
let read: (() => Promise<PageCounts[]>) | null = null;
let reading = false;
let again = false;
/** Moves with each ask: what changed the nav's counts changed the unread numbers beside a page's rail too (#3020). */
let asks = $state(0);

/** How often the counts were asked, for a page to follow. */
export function countsAsked(): number {
  return asks;
}

/** The read the shell has: `page_counts`, once the database answers. */
export function useCountsRead(next: (() => Promise<PageCounts[]>) | null): void {
  read = next;
}

/** Read the counts again, now or once the read in flight is back. Nothing happens before the shell hands the read. */
export function askCounts(): void {
  asks += 1;
  const now = read;
  if (now === null) return;
  if (reading) {
    again = true;
    return;
  }
  reading = true;
  void now()
    .then(holdCounts, () => {})
    .finally(() => {
      reading = false;
      if (again) {
        again = false;
        askCounts();
      }
    });
}

/** Hold `pages`' counts: the tones the nav draws, by the page's section. */
export function holdCounts(pages: readonly PageCounts[]): void {
  const next = new Map<string, NavCounts>();
  for (const page of pages) {
    const of = (tone: Tone) => page.counts.find((one) => one.tone === tone)?.count ?? 0;
    next.set(pageSectionId(page.role), { warn: of("warn"), err: of("err") });
  }
  // The same counts again (a run that changed nothing waiting or failed): nothing drawn is told.
  if (JSON.stringify([...next]) !== JSON.stringify([...held])) held = next;
}

/** The counts beside section `id`'s entry, or `null` where nothing is drawn: no page, or nothing waits or failed. */
export function navCounts(id: string): NavCounts | null {
  const counts = held.get(id);
  return counts === undefined || (counts.warn <= 0 && counts.err <= 0) ? null : counts;
}

/** The counts in words, for the title and a screen reader: "2 wait for you, 1 failed", "1 waits for you". */
export function countsWords(counts: NavCounts): string {
  return [counts.warn > 0 ? `${counts.warn} ${counts.warn === 1 ? "waits" : "wait"} for you` : "", counts.err > 0 ? `${counts.err} failed` : ""].filter((part) => part !== "").join(", ");
}

/** Tests only: no counts, no read. */
export function forgetCounts(): void {
  held = new Map();
  read = null;
  reading = false;
  again = false;
  asks = 0;
}
