/**
 * **The list a reader came from** (spec #2719, #2733): a row of a page's table opens its address, and from there `J`
 * and `K` step through the rows of the list it was opened from, in the order the list drew them, so twelve items are
 * twelve key presses. `Esc` goes back to the list, where the row last stood at is picked.
 *
 * One walk at a time: the rows that have an address, as the table drew them when one was opened, and which of them
 * stands open. The walk holds while the reader moves along it: its own steps, a step through history (`⌘[`, `⌘]`,
 * `Esc`) to its rows or its list, and a press on the row it stands at that changes only its view state, a tab or a pick
 * (#2846). Until the page has heard of the walk's own step the row drawn is still the one it left, so a press there
 * moves the walk back to that row (#2953). Any other arrival ends it ({@link settleWalk}): an address reached another
 * way (the launcher, a nav entry, a link to another row, a typed address) is not on the walk, even a row's, and there
 * `J` and `K` do nothing. The keys are the shell's: nothing here comes from an adapter's answer.
 *
 * A step carries the path of the loose file the address it left showed (spec #2838, #2846), so the next transfer's
 * file list shows the same message: the walk holds it for the row the step went to, and only there.
 */
import { arrivalAt } from "../opener";
import type { ViewState } from "./address";

/**
 * One row on a walk: its key in its table, the path of the address it opens, and the view state it opens with (#2972),
 * in place of the address's own; absent, a step keeps the tab the reader is on.
 */
export interface WalkRow {
  key: string;
  path: string;
  state?: ViewState;
}

/** Whether every key `row`'s view state names holds the same values in `state`, the address's (#2972). */
function holdsWhole(row: WalkRow, state: ViewState): boolean {
  return Object.entries(row.state ?? {}).every(([key, values]) => {
    const there = state[key] ?? [];
    return there.length === values.length && values.every((value) => there.includes(value));
  });
}

/**
 * The row of `on` at the address at `path` with view state `state` (#2972): by path first; among rows of one path the
 * row the walk stands at, else the one whose state the address holds whole, else the first. `-1` for none.
 */
function rowAt(on: Walk, path: string, state: ViewState | undefined): number {
  const of = on.rows.flatMap((row, n) => (row.path === path ? [n] : []));
  if (of.length === 0) return -1;
  if (of.includes(on.at)) return on.at;
  return (state === undefined ? undefined : of.find((n) => holdsWhole(on.rows[n]!, state))) ?? of[0]!;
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
  /** Which of them stands open, or stood open last while the list is shown. */
  at: number;
  /** The `id` of the list's table on its view (#2773), empty for the table that names none: the table `Esc` picks in. */
  table?: string;
  /** The loose file's path the step to row `at` carried (#2846), for that row alone. */
  carried?: { at: number; path: string };
}

let walk = $state.raw<Walk | null>(null);
/** The walk's own step, until the page arrives where it went; `null` while none is under way. */
let step: {
  /** The address it went to. */
  to: string;
  /** The walk as it stood before it, which *Stay* puts back (#2873): the step never came. */
  before: Walk | null;
  /** The row whose page is still drawn (#2953); `null` where a row was opened, which leaves none of the walk's. */
  left: number | null;
} | null = null;

/** The walk, or `null` while no row was opened from a list. */
export function currentWalk(): Walk | null {
  return walk;
}

/** The walk's own step to `hash`, an address on it, from the walk `before` and the page of its row `left`. */
function go(hash: string, before: Walk | null, left: number | null): void {
  const from = location.hash;
  location.hash = hash;
  // Two rows may share an address: nothing arrives then, so the step is over as it is made.
  if (location.hash !== from || step !== null) step = { to: location.hash, before, left };
}

/** *Discard your changes?* was answered *Stay* (`leave-guard.svelte.ts`): a step under way never came, so it is undone. */
export function stayWalk(): void {
  if (step === null || step.to === location.hash) return;
  walk = step.before;
  step = null;
}

/** A row of a list is opened: the walk is that list, at that row, and the page goes to `hash`, the row's address. */
export function startWalk(next: Walk, hash: string): void {
  const from = walk;
  walk = next;
  go(hash, from, null);
}

/**
 * The walk when the address on `section` and `source` at `path` is the row it stands at, else `null`: an address reached
 * another way has no list to walk.
 */
export function walkAt(section: string, source: string, path: string): Walk | null {
  const at = walk;
  return at !== null && at.section === section && at.source === source && at.rows[at.at]?.path === path ? at : null;
}

/**
 * The walk a key press on the address at `path` steps along: the one it stands at, or while the walk's own step from
 * this row has not landed, the one that step is on, so `J` pressed again at once is one row further (#2891).
 */
export function walkOn(section: string, source: string, path: string): Walk | null {
  const at = walk;
  const leaving = at !== null && step?.to === location.hash && at.section === section && at.source === source;
  return walkAt(section, source, path) ?? (leaving && at.rows.some((row) => row.path === path) ? at : null);
}

/**
 * The page arrived at the address `hash`, on `section` and `source` at `path` with view state `state`: the walk follows
 * it there when the walk took the step, or history stepped back or forth to one of its rows or its list, and ends on
 * any other arrival. A press on the page a step under way had yet to leave (#2953) arrives at the row left: the walk goes
 * back to stand there, without the path the step carried.
 */
export function settleWalk(section: string, source: string, path: string, hash: string, state?: ViewState): void {
  const at = walk;
  const own = step?.to === hash;
  const left = step?.left ?? null;
  step = null;
  if (at === null) return;
  const arrival = arrivalAt(hash);
  const returned = arrival !== null && (arrival.returning || arrival.how === "back");
  if (hash === at.list) {
    if (!returned) walk = null;
    return;
  }
  const here = at.section === section && at.source === source;
  const index = here ? rowAt(at, path, state) : -1;
  // A press on the row it stands at for another tab or pick stays on that row (#2846): the walk holds. The launcher and
  // a nav entry come from outside, to that row as to any (as Docs' rail tells them apart).
  const outside = arrival?.how === "launched" || arrival?.how === "unopened";
  if (here && !own && !outside && left !== null && at.rows[left]?.path === path) {
    const { carried: _dropped, ...rest } = at;
    walk = { ...rest, at: left };
    return;
  }
  if (index === at.at && !outside) return;
  if (index < 0 || !(own || returned)) walk = null;
  else walk = { ...at, at: index };
}

/**
 * The address moved and is again the one the page stands at, so nothing arrives: a step from a row was taken back, by a
 * press on the tab already open (#2953) or by `K` after `J`. Settled as an arrival is; with no such step, nothing.
 */
export function settleTakenBack(section: string, source: string, path: string, hash: string, state?: ViewState): void {
  if (step !== null && step.left !== null) settleWalk(section, source, path, hash, state);
}

/**
 * The path of the loose file the step to the row the walk stands at carried (#2846), when the address on `section` and
 * `source` at `path` is that row; else `null`.
 */
export function carriedAt(section: string, source: string, path: string): string | null {
  const at = walkAt(section, source, path);
  return at === null ? null : carriedOn(at);
}

/** The path the step to the row `on` stands at carried, if it carried one. */
export function carriedOn(on: Walk): string | null {
  return on.carried?.at === on.at ? on.carried.path : null;
}

/**
 * The walk moved `by` rows, stopped at its ends: goes to the row it then stands at, and answers whether it moved.
 * `carry` is the path of the loose file the address it leaves shows (#2846), which the row it goes to picks again.
 */
export function stepWalk(by: 1 | -1, hashOf: (row: WalkRow) => string, carry: string | null = null): boolean {
  const at = walk;
  if (at === null) return false;
  const to = at.at + by;
  const row = at.rows[to];
  if (row === undefined) return false;
  const { carried: _dropped, ...rest } = at;
  walk = carry === null ? { ...rest, at: to } : { ...rest, at: to, carried: { at: to, path: carry } };
  // Steps taken before the page heard of the first count as one: the row drawn is the one the first left.
  go(hashOf(row), at, step === null ? at.at : step.left);
  return true;
}

/** For tests: no walk. */
export function forgetWalk(): void {
  walk = null;
  step = null;
}
