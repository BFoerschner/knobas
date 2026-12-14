/**
 * The folded *Changes*' switches, remembered per page (spec #2939, #2948): *Everything* or the item's own values only,
 * *Clock times* and *Every step open*. Like the view a reader picks, they hold for every item of the page, and never
 * reach the address or the adapter. They're kept in the webview's `localStorage` (`knobas.changes-switches`, by page),
 * and for this run where it has none.
 *
 * Its own module so that *Step by step*'s switches (#2944) can share one store with it later.
 */
import { keptValue, windowStorage, type KeptStorage } from "../kept-value";

export interface ChangesSwitches {
  /** The item's own values only: a step's parameters are left out. */
  own: boolean;
  /** Times as the clock said them, in place of the time since the run began. */
  clock: boolean;
  /** Every row and every pass open; a press closes one. */
  every: boolean;
}

export const SWITCHES_OFF: ChangesSwitches = { own: false, clock: false, every: false };

const KEY = "knobas.changes-switches";
/** What this run keeps, by page, whatever the storage holds or refuses. */
const kept = new Map<string, ChangesSwitches>();

function stored(storage: () => KeptStorage | null): Record<string, Partial<ChangesSwitches>> {
  try {
    const all: unknown = JSON.parse(keptValue(storage, KEY).read() ?? "{}");
    return all !== null && typeof all === "object" ? (all as Record<string, Partial<ChangesSwitches>>) : {};
  } catch {
    return {};
  }
}

/** The switches kept for `page`; all off for a page that has none, or none to keep them for (`null`, a detail). */
export function keptSwitches(page: string | null, storage: () => KeptStorage | null = windowStorage): ChangesSwitches {
  if (page === null) return SWITCHES_OFF;
  const here = kept.get(page);
  if (here !== undefined) return here;
  const one = stored(storage)[page] ?? {};
  return { own: one.own === true, clock: one.clock === true, every: one.every === true };
}

/** Keeps `switches` for `page`, for this run and in the storage where there is one. */
export function keepSwitches(page: string | null, switches: ChangesSwitches, storage: () => KeptStorage | null = windowStorage): void {
  if (page === null) return;
  kept.set(page, switches);
  keptValue(storage, KEY).write(JSON.stringify({ ...stored(storage), [page]: switches }));
}

/** Forgets what this run kept, as a new run starts: for the tests, which each start one. */
export function forgetSwitches(): void {
  kept.clear();
}
