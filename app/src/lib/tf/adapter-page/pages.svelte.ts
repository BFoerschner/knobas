/**
 * **The installed adapter pages, as the nav holds them** (spec #2719, #2726, ADR-0066): each page an installed adapter
 * brings is a section of the shell's while an enabled source fills its role, added to the one list of sections
 * (`../sections.svelte.ts`), so its nav entry stands after the built-in sections and before *Link sets* and *Time*.
 *
 * Each is opened ahead of its first press, after the built-in sections (#2729): hidden, it sends no request to its
 * source until it is shown (`TfAdapterPage`).
 *
 * The shell hands this the answer of `installed_pages` ({@link holdPages}), and again whenever Settings changed what it
 * answers or a run ended that may have judged a page's role ({@link askPages}). A page with no source that fills its
 * role has no entry; a page whose name changed gets its entry again under the new one; a page the reader hid has its
 * section and no entry (#2727). The page's component reads the page it draws by its section ({@link installedPage}): its
 * name, its role and its sources, which are what the backend answers per source.
 */
import type { InstalledPage } from "../../ipc/sources";
import { addSection } from "../sections.svelte";
import { pageSectionId } from "./address";

/** The pages that have an entry, by section id. */
let held = $state.raw<ReadonlyMap<string, InstalledPage>>(new Map());
/** How each section is taken away again, by section id, with what it was added as. */
const entries = new Map<string, { name: string; hidden: boolean; remove: () => void }>();
/** Moves when something may have changed which pages there are ({@link askPages}): the shell reads them again. */
let asked = $state(0);
/** The last answer named a page, filled or not: only then can a run's end change which entries stand. */
let declared = false;

/**
 * Hold `pages` as the installed pages: a section for each one an enabled source fills, none for the rest, in the order
 * the answer has them (the order their adapters were installed, #2727). A page the reader hid in Settings keeps its
 * section, so its addresses open, with no nav entry. An id the shell already has (it cannot be one, by
 * {@link pageSectionId}) gets no section rather than a second meaning.
 */
export function holdPages(pages: readonly InstalledPage[]): void {
  declared = pages.length > 0;
  const shown = new Map(pages.filter((page) => page.sources.length > 0).map((page) => [pageSectionId(page.role), page]));
  // The entries kept as they are: the longest run, from the first, that is the answer's in its order, named and
  // hidden as it says. Every entry after it is added again, so a page whose source came back stands in its place.
  const order = [...shown.keys()];
  let kept = 0;
  for (const [id, entry] of entries) {
    const page = shown.get(id);
    if (order[kept] !== id || page?.name !== entry.name || page.hidden !== entry.hidden) break;
    kept += 1;
  }
  for (const [id, entry] of [...entries].slice(kept)) {
    entry.remove();
    entries.delete(id);
  }
  for (const id of order.slice(kept)) {
    const page = shown.get(id)!;
    try {
      // A hidden page is not opened ahead: nothing presses it until an address does.
      const remove = addSection({ id, name: page.name, detail: "A page an installed adapter brings", ahead: !page.hidden, hidden: page.hidden });
      entries.set(id, { name: page.name, hidden: page.hidden, remove });
    } catch {
      shown.delete(id);
    }
  }
  // Nothing a route's match reads has changed (no page before and none now, as in most windows, or the same answer
  // again after a run): nothing is told.
  if (!samePages(held, shown)) held = shown;
}

function samePages(before: ReadonlyMap<string, InstalledPage>, after: ReadonlyMap<string, InstalledPage>): boolean {
  return before.size === after.size && JSON.stringify([...before]) === JSON.stringify([...after]);
}

/**
 * Ask for the installed pages again: a source was added, removed, switched on or off, an adapter installed, updated or
 * uninstalled, or a page's entry hidden or shown (#2727). The shell reads `installed_pages` once more, so an entry
 * comes and goes without a restart.
 */
export function askPages(): void {
  asked += 1;
}

/**
 * Whether an installed adapter brings a page at all, as the last answer said: a window without one asks nothing when a
 * run ends.
 */
export function pagesDeclared(): boolean {
  return declared;
}

/** How many times {@link askPages} asked: the shell's read follows it. */
export function pagesAsked(): number {
  return asked;
}

/** Every page that has a section, by section id: what the shell reads the pages' counts for (#2741). */
export function heldPages(): ReadonlyMap<string, InstalledPage> {
  return held;
}

/** The page drawn at section `id`, while it has an entry. */
export function installedPage(id: string): InstalledPage | undefined {
  return held.get(id);
}

/** The page source `sourceId` fills, while it has an entry: Settings shows its pace there (#2743). */
export function pageOfSource(sourceId: string): InstalledPage | undefined {
  for (const page of held.values()) if (page.sources.some((source) => source.id === sourceId)) return page;
  return undefined;
}

/** Tests only: no page held, no entry added. */
export function forgetPages(): void {
  for (const entry of entries.values()) entry.remove();
  entries.clear();
  held = new Map();
  asked = 0;
  declared = false;
}
