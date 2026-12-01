/**
 * **The list a reader came from** (spec #2719, #2733): a row of a page's table opens its address, and from there `J`
 * and `K` step through the rows of the list it was opened from, in the order the list drew them, so twelve items are
 * twelve key presses. `Esc` goes back to the list, where the row last stood at is picked.
 *
 * One walk at a time: the rows that have an address, as the table drew them when one was opened, and which of them
 * stands open. An address reached any other way (the launcher, a link, a typed address) is not on the walk, and there
 * `J` and `K` do nothing. The keys are the shell's: nothing here comes from an adapter's answer.
 */

/** One row on a walk: its key in its table, and the path of the address it opens. */
export interface WalkRow {
  key: string;
  path: string;
}

/** The list a row was opened from. */
export interface Walk {
  /** The page's section and the source the list is of: the walk's addresses are on that page and source. */
  section: string;
  source: string;
  /** The list's own address, which `Esc` goes back to. */
  list: string;
  /** What the list's address is called, for *Back to <name>*. */
  name: string;
  /** The rows that have an address, in the order the list drew them. */
  rows: readonly WalkRow[];
  /** Which of them stands open. */
  at: number;
}

let walk = $state.raw<Walk | null>(null);

/** The walk, or `null` while no row was opened from a list. */
export function currentWalk(): Walk | null {
  return walk;
}

/** A row of a list is opened: the walk is that list, at that row. */
export function startWalk(next: Walk): void {
  walk = next;
}

/**
 * The walk when the address on `section` and `source` at `path` is the row it stands at, else `null`: an address reached
 * another way has no list to walk.
 */
export function walkAt(section: string, source: string, path: string): Walk | null {
  const at = walk;
  return at !== null && at.section === section && at.source === source && at.rows[at.at]?.path === path ? at : null;
}

/** The walk moved `by` rows, stopped at its ends: the row it then stands at, or `null` at an end. */
export function stepWalk(by: 1 | -1): WalkRow | null {
  const at = walk;
  if (at === null) return null;
  const to = at.at + by;
  const row = at.rows[to];
  if (row === undefined) return null;
  walk = { ...at, at: to };
  return row;
}

/** For tests: no walk. */
export function forgetWalk(): void {
  walk = null;
}
