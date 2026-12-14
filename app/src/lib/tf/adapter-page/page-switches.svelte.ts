/**
 * **A page's switches** (spec #2939, #2944): the on/off choices a view of a block draws in its own toolbar, such as
 * *Step by step*'s *Clock times*, *Every step open* and its panel, and *Changes*' (#2948). Remembered per page, as the
 * view pick is: kept for the page's role, whatever item or source it shows, across a reload. Not in the address, and
 * the adapter never sees them.
 *
 * The reader's, in the webview's `localStorage` (`knobas.page-switches.<role>`, one JSON object of booleans a page),
 * as the diff layout is (`tf/diff/diff-layout.svelte.ts`): toggles drawn in a view's toolbar, not Settings entries, so
 * they need no command and no `knobas.setting` row (the spec adds no IPC command). A backup does not carry them.
 * Storage missing, blocked or holding rubbish costs the memory, never the switch: it reads as its view's default then.
 *
 * A switch is named `<view>.<switch>` (`step_by_step.clock`), so two views' switches on one page stay apart.
 */
import { SvelteMap } from "svelte/reactivity";
import { keptValue, windowStorage, type KeptStorage } from "../kept-value";

/** The switches of one page, or of a detail, which has none: there they last as long as the view is drawn. */
export interface PageSwitches {
  /** Whether switch `name` is on: `otherwise`, the view's default, until it is set. Reactive. */
  on(name: string, otherwise: boolean): boolean;
  set(name: string, on: boolean): void;
}

const PREFIX = "knobas.page-switches.";

/** Switches over `held`, written to `save` on each change. */
function switchesOver(held: SvelteMap<string, boolean>, save: (held: ReadonlyMap<string, boolean>) => void): PageSwitches {
  return {
    on: (name, otherwise) => held.get(name) ?? otherwise,
    set(name, on) {
      held.set(name, on);
      save(held);
    },
  };
}

/** Each page's switches by its role, over `storage`; one set a page for the window's life, read once. */
export function createPageSwitches(storage: () => KeptStorage | null): ((page: string) => PageSwitches) & { forget(): void } {
  const pages = new Map<string, PageSwitches>();
  const of = (page: string): PageSwitches => {
    const known = pages.get(page);
    if (known !== undefined) return known;
    const kept = keptValue(storage, `${PREFIX}${page}`);
    const held = new SvelteMap<string, boolean>();
    try {
      const stored = JSON.parse(kept.read() ?? "{}") as unknown;
      if (stored !== null && typeof stored === "object")
        for (const [name, on] of Object.entries(stored)) if (typeof on === "boolean") held.set(name, on);
    } catch {
      // Rubbish holds nothing.
    }
    const switches = switchesOver(held, (now) => kept.write(JSON.stringify(Object.fromEntries(now))));
    pages.set(page, switches);
    return switches;
  };
  // Tests only: forget what was read, as a reload does; what storage keeps stays.
  return Object.assign(of, { forget: () => pages.clear() });
}

/** The app's switches, over this viewer's `localStorage` where there is one. */
export const pageSwitches = createPageSwitches(windowStorage);

/** Switches kept nowhere, for a view with no page: a detail's. */
export const ownSwitches = (): PageSwitches => switchesOver(new SvelteMap(), () => {});
