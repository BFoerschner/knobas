/**
 * **The installed adapter pages, as the nav holds them** (spec #2719, #2726, ADR-0066): each page an installed adapter
 * brings is a section of the shell's while an enabled source fills its role, added to the one list of sections
 * (`../sections.svelte.ts`), so its nav entry stands after the built-in sections and before *Link sets* and *Time*.
 *
 * Each is opened ahead of its first press, after the built-in sections (#2729): hidden, it sends no request to its
 * source until it is shown (`TfAdapterPage`).
 *
 * The shell hands this the answer of `installed_pages` ({@link holdPages}). A page with no enabled source has no entry;
 * a page whose name changed gets its entry again under the new one. The page's component reads the page it draws by its
 * section ({@link installedPage}): its name, its role and its sources, which are what the backend answers per source.
 */
import type { InstalledPage } from "../../ipc/sources";
import { addSection } from "../sections.svelte";
import { pageHash, pageSectionId } from "./address";

/** The pages that have an entry, by section id. */
let held = $state.raw<ReadonlyMap<string, InstalledPage>>(new Map());
/**
 * Where items open (#2740), read off {@link held} once per answer: by source id, then by kind, the section of the page
 * that opens the kind and the path it is declared at, holding `{key}` once. Only a page the shell holds is here, so an
 * item never opens a dead page; a source that fills two pages opens each kind on the page that declares it.
 */
/** Where a kind of a source opens: the section of the page, and the path, holding `{key}` once. */
type ItemPlace = { section: string; path: string };
let opening: { of: ReadonlyMap<string, InstalledPage>; by: Map<string, Map<string, ItemPlace>> } | null = null;
/** How each entry is taken away again, by section id. */
const entries = new Map<string, { name: string; remove: () => void }>();

/**
 * Hold `pages` as the installed pages: an entry for each one an enabled source fills, none for the rest. An id the
 * shell already has (it cannot be one, by {@link pageSectionId}) gets no entry rather than a second meaning.
 */
export function holdPages(pages: readonly InstalledPage[]): void {
  const shown = new Map(pages.filter((page) => page.sources.length > 0).map((page) => [pageSectionId(page.role), page]));
  for (const [id, entry] of entries) {
    if (shown.get(id)?.name === entry.name) continue;
    entry.remove();
    entries.delete(id);
  }
  for (const [id, page] of shown) {
    if (entries.has(id)) continue;
    try {
      entries.set(id, { name: page.name, remove: addSection({ id, name: page.name, detail: "A page an installed adapter brings", ahead: true }) });
    } catch {
      shown.delete(id);
    }
  }
  // No page before and none now (most windows): nothing a route's match reads has changed, so nothing is told.
  if (shown.size > 0 || held.size > 0) held = shown;
}

/** {@link opening} for the pages held now, built again only when {@link held} is another answer. */
function openingNow(): Map<string, Map<string, ItemPlace>> {
  const pages = held;
  if (opening?.of === pages) return opening.by;
  const by = new Map<string, Map<string, ItemPlace>>();
  for (const [section, page] of pages) {
    for (const source of page.sources) {
      const kinds = by.get(source.id) ?? new Map<string, ItemPlace>();
      for (const [kind, path] of Object.entries(page.item_paths)) if (!kinds.has(kind)) kinds.set(kind, { section, path });
      by.set(source.id, kinds);
    }
  }
  opening = { of: pages, by };
  return by;
}

/** The placeholder an item's path holds once, which its key takes the place of (`knobas_spi_types::payload::OpensAt::KEY`). */
const KEY = "{key}";

/**
 * **Where an item opens on a page** (spec #2719, #2740): the address of item `entityId` of `kind` on the page its source
 * fills, when that page opens the kind, or `null`, and the item opens its detail. The entity id is `<source>:<key>`;
 * the key takes `{key}`'s place in the path the kind declares. A source removed or switched off, or an adapter no longer
 * installed, fills no page held here, so its items open their detail and never a page that is not there.
 */
export function itemPageHash(entityId: string, kind: string): string | null {
  // Read first, so a caller's `href` is derived again when the pages arrive; with none held (most windows), done.
  const by = openingNow();
  if (by.size === 0) return null;
  const at = entityId.indexOf(":");
  if (at <= 0 || at === entityId.length - 1) return null;
  const source = entityId.slice(0, at);
  const place = by.get(source)?.get(kind);
  if (place === undefined || !place.path.includes(KEY)) return null;
  return pageHash(place.section, source, place.path.replace(KEY, () => entityId.slice(at + 1)));
}

/**
 * **The item an address on a page is** (#2740), the other way round from {@link itemPageHash}: on page `section`, the
 * source and path of `rest` (the route's decoded segments after the section), the entity id of the one item whose kind
 * opens at that path, or `null`. An address two kinds' paths could both be is no one item's.
 */
export function itemAtPage(section: string, rest: readonly string[]): string | null {
  const [source, ...segments] = rest;
  if (source === undefined || source === "" || segments.length === 0) return null;
  const path = segments.join("/");
  const keys: string[] = [];
  for (const place of openingNow().get(source)?.values() ?? []) {
    if (place.section !== section) continue;
    const at = place.path.indexOf(KEY);
    if (at < 0) continue;
    const before = place.path.slice(0, at);
    const after = place.path.slice(at + KEY.length);
    if (path.length > before.length + after.length && path.startsWith(before) && path.endsWith(after)) {
      keys.push(path.slice(before.length, path.length - after.length));
    }
  }
  return keys.length === 1 ? `${source}:${keys[0]}` : null;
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
  opening = null;
}
