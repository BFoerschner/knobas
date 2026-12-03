/**
 * **A watch brings the mirror up to date** (spec #2719, #2746, ADR-0067): after a read of the address in front lands,
 * the rows on screen that name an item are handed to the backend (`page_catch_up`), which compares each with the mirror
 * and refreshes the items it lacks or holds in another state, a few a read, in the background lane, and none while a
 * run of the source holds its lock. So the launcher and the nav's counts are current while the reader looks.
 *
 * A row says which item it names by its `entity` (the adapter's); the shell derives none, and a row without one is
 * left out. Its state is the word its state cell shows. The answer's own rows, and the rows it left out that the source
 * answered by their keys (#2766), drawn in their new state: those are the rows whose state changed (#2773). Not rows
 * read past the mirror (#2747): they name items the mirror lacks by construction, and handing them over would refresh
 * the whole log as the reader scrolls. Only rows on screen: a table's rows outside the scroller's view are left out.
 */
import type { SourceView, TableRow } from "../../ipc/entity";
import type { CaughtUp, SeenRow } from "../../ipc/sources";
import { everyBlock } from "../blocks/arrange";
import { heldInFlight } from "./watch.svelte";

/** The page's port to the backend's catch-up, injectable so a test needs no bridge. */
export interface CatchUpPorts {
  pageCatchUp: (sourceId: string, page: string, rows: SeenRow[]) => Promise<CaughtUp>;
}

/**
 * The rows of `view`'s tables, those an arrangement holds too, whose key is in `onScreen` and that name an item, top
 * first, each item once: its id and the word of the row's state cell (the first column of kind `state`), `null` where it
 * has none. `byKey` answers each table's rows the source answered by their keys (by its `id`), after the table's own;
 * without `answer`, only those.
 */
export function seenRows(view: SourceView, onScreen: ReadonlySet<string>, byKey: (table: string) => readonly TableRow[] = () => [], answer = true): SeenRow[] {
  const seen: SeenRow[] = [];
  const named = new Set<string>();
  for (const section of view.sections) {
    if (section.deferred) continue;
    // Every table, those an arrangement holds too (#2731).
    for (const block of section.blocks.flatMap(everyBlock)) {
      if (block.type !== "table") continue;
      const at = block.columns.findIndex((column) => column.kind === "state");
      for (const row of [...(answer ? block.rows : []), ...byKey(block.id ?? "")]) {
        const entity = row.entity ?? null;
        if (entity === null || !onScreen.has(row.key) || named.has(entity)) continue;
        named.add(entity);
        const cell = at < 0 ? null : (row.cells[at] ?? null);
        seen.push({ entity, state: cell !== null && cell.type === "state" ? cell.word : null });
      }
    }
  }
  return seen;
}

/** Whether `box` overlaps `view`, edges included. */
const overlaps = (box: DOMRect, view: DOMRect) => box.bottom >= view.top && box.top <= view.bottom && box.right >= view.left && box.left <= view.right;

/**
 * The keys of the table rows drawn under `root` that stand in the view: inside the scroller that holds them (where one
 * does), inside a side panel that scrolls on its own (#2773), and inside the window. A table draws only the rows near
 * the view (`shell/windowed.svelte.ts`), so this reads a screen's worth of boxes.
 */
export function keysOnScreen(root: Element): Set<string> {
  const scroller = root.closest(".tf-scroller");
  const shown = scroller?.getBoundingClientRect() ?? null;
  const window_ = new DOMRect(0, 0, window.innerWidth, window.innerHeight);
  /** Each side panel's box, where it scrolls: its rows scrolled out of it are out of view. */
  const panels = new Map<Element, DOMRect | null>();
  const panelOf = (row: Element) => {
    const panel = row.closest(".tf-bside-panel");
    if (panel === null) return null;
    if (!panels.has(panel)) panels.set(panel, panel.scrollHeight > panel.clientHeight ? panel.getBoundingClientRect() : null);
    return panels.get(panel)!;
  };
  const keys = new Set<string>();
  for (const row of root.querySelectorAll<HTMLElement>(".tf-vt-body .tf-vt-row[data-key]")) {
    const box = row.getBoundingClientRect();
    const panel = panelOf(row);
    if ((shown === null || overlaps(box, shown)) && (panel === null || overlaps(box, panel)) && overlaps(box, window_)) keys.add(row.dataset["key"]!);
  }
  return keys;
}

/**
 * One catch-up out per source at a time: a read that lands while the last one's catch-up is still out hands nothing
 * over, and the next read does. Through the page's cap of four in flight per source (`heldInFlight`), since it asks the
 * source too. A catch-up that fails is only a failed read: nothing is said, and the next read hands its rows over again.
 */
export class CatchUp {
  readonly #ports: CatchUpPorts;
  readonly #out = new Set<string>();

  constructor(ports: CatchUpPorts) {
    this.#ports = ports;
  }

  /** Hand `rows` of source `sourceId`'s page `page` over; `null` where nothing was asked. */
  after(sourceId: string, page: string, rows: SeenRow[]): Promise<CaughtUp | null> {
    if (rows.length === 0 || this.#out.has(sourceId)) return Promise.resolve(null);
    this.#out.add(sourceId);
    return heldInFlight(sourceId, () => this.#ports.pageCatchUp(sourceId, page, rows))
      .catch(() => null)
      .finally(() => this.#out.delete(sourceId));
  }
}
