/**
 * What a loop of a *values by step* block keeps, and what only repeats (spec #2939, #2947; CONTEXT.md *Step by step*).
 * knobas works all of it out from the block's own data: the adapter hands a loop's `keeps` and nothing more.
 *
 * - **The loop's own writes**, of the names it keeps, stand in its muted box: on the loop's row, those at its own entries
 *   before its first pass, between two and after its last; on each pass, its own. A name the loop keeps is never one of
 *   the item's values there: not in a *Set in the …*, not in the panel's values. Any other write at the loop's own
 *   entries stands in groups on the loop's row, where it falls, never in a pass it was not written in.
 * - **A list** is the names `base[digits]`, one row `base` with its count of entries, where `base` is what the loop keeps.
 * - **A repeat** is a parameter drawn lighter: a pass's that equals the same name on the same side in the pass before, or
 *   one that came back as it was passed in. Equal is the same text, or the same loose file's key.
 *
 * Everything here is one walk over the loop's writes, each pass read beside the one before it, never beside all of them:
 * a loop of 130 passes costs 130 passes (#2951).
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { heldBy, holds } from "./runs";

/** A list's entry, `boxes[12]`: its base and its place as written; `null` for any other name. */
export function listEntry(name: string): { base: string; at: string } | null {
  const found = /^(.+)\[(\d+)\]$/.exec(name);
  return found === null ? null : { base: found[1]!, at: found[2]! };
}

/** Whether the loop that keeps `keeps` keeps `name`: one of them, or an entry of a list among them. */
export function keptBy(keeps: readonly string[] | undefined, name: string): boolean {
  if (keeps === undefined || keeps.length === 0) return false;
  return keeps.includes(name) || keeps.includes(listEntry(name)?.base ?? "");
}

/** The first of `writes`, in order by entry, at or after `entry`; `writeOf` reads the write of each. */
function firstAt<T>(writes: readonly T[], entry: number, writeOf: (one: T) => ValueWrite): number {
  let [low, high] = [0, writes.length];
  while (low < high) {
    const mid = (low + high) >> 1;
    if (writeOf(writes[mid]!).entry < entry) low = mid + 1;
    else high = mid;
  }
  return low;
}

/** The column of `columns` whose entries, its runs (#2964), hold `entry`; `undefined` for none. */
export function columnOf(columns: readonly ValueColumn[], entry: number): ValueColumn | undefined {
  const at = heldBy(columns, entry);
  return at < 0 ? undefined : columns[at];
}

/**
 * Whether `write` is the loop's, not the item's (#2947): a name the loop `holder` keeps, set at its entries, its own or a
 * pass's, and no parameter. `holder` is the step whose entries hold the write, `undefined` for none: a step keeps nothing.
 * *Step by step*, its panel and *Changes* each ask this, so none of them counts a kept name among the item's values.
 */
export const loopKeeps = (holder: ValueColumn | undefined, write: Pick<ValueWrite, "name" | "side">): boolean => write.side === undefined && keptBy(holder?.keeps, write.name);

/** A loop's writes by where they stand (#2947): at its own entries, outside every pass (#2946), and in each pass. */
export interface LoopParts<T = ValueWrite> {
  /**
   * Its writes at its own entries, where they fall: `own[0]` before its first pass, `own[k]` after pass `k` (from 1) and
   * before the next, the last after its last pass. One more than its passes: one for a loop that found nothing, which
   * holds every write at its entries.
   */
  own: T[][];
  /** Each pass's writes, in the order of the loop's `passes`. */
  passes: T[][];
}

/**
 * The writes among `writes` (in order by entry) at the entries of `loop`, by where they stand, in one walk: a write in a
 * pass is that pass's; one at the loop's own entries stands on the loop's row, before its passes, between two, or after
 * them. A write at an entry of another path, between the loop's runs (#2964), is none of the loop's. *Step by step*
 * draws its parts from it (`partsOf`), *Changes* lists its open loop by it (`changesParts`), so the
 * two place every write alike, as the panel says it. Which of them the loop keeps is {@link loopKeeps}'s. A write let go
 * stands where it was let go: *Changes* lists it as gone, and *Step by step* draws nothing as gone.
 *
 * `writeOf` reads the write of each of `writes`, where they are not writes themselves: *Changes*' are its listed ones.
 */
export function loopParts(writes: readonly ValueWrite[], loop: ValueColumn): LoopParts;
export function loopParts<T>(writes: readonly T[], loop: ValueColumn, writeOf: (one: T) => ValueWrite): LoopParts<T>;
export function loopParts<T>(writes: readonly T[], loop: ValueColumn, writeOf: (one: T) => ValueWrite = (one) => one as ValueWrite): LoopParts<T> {
  const passes = loop.passes ?? [];
  const parts: LoopParts<T> = { own: [[], ...passes.map((): T[] => [])], passes: passes.map((): T[] => []) };
  const last = passes.length - 1;
  // The last pass begun at the write's entry, `-1` before the first.
  let pass = -1;
  for (let at = firstAt(writes, loop.first, writeOf); at < writes.length; at += 1) {
    const one = writes[at]!;
    const { entry } = writeOf(one);
    if (entry > loop.last) break;
    if (!holds(loop, entry)) continue;
    while (pass < last && passes[pass + 1]!.first <= entry) pass += 1;
    // The pass whose runs hold it: the last one begun, or one before it whose path runs beside (#2964).
    const inside = pass >= 0 && holds(passes[pass]!, entry) ? pass : heldBy(passes, entry);
    if (inside >= 0) parts.passes[inside]!.push(one);
    else parts.own[pass + 1]!.push(one);
  }
  return parts;
}

/**
 * How `names` fold into lists: a name `base[digits]` is an entry of the list `base`, unless `base` is itself one of the
 * names, written plain: then each keeps its own row, so no two rows share a name.
 */
export function listsOf(names: Iterable<string>): (name: string) => { base: string; at: string } | null {
  const plain = new Set<string>();
  for (const name of names) if (listEntry(name) === null) plain.add(name);
  return (name) => {
    const entry = listEntry(name);
    return entry === null || plain.has(entry.base) ? null : entry;
  };
}

/** One row of a loop's box or of the panel's section: a value, or a list folded to one row with its entries. */
export type KeptRow = { name: string; value: HeldValue; was: HeldValue | undefined; list: null } | { name: string; value: undefined; was: undefined; list: { at: string; value: HeldValue }[] };

/**
 * `writes`, in order, as the rows of a loop's box: a row a name, saying what it was left holding and what it held before
 * its first write here; a list's entries folded into one row of its base, each entry once, at its place.
 */
export function keptRows(writes: readonly ValueWrite[]): KeptRow[] {
  const rows: KeptRow[] = [];
  const named = new Map<string, KeptRow>();
  const lists = new Map<string, Map<string, HeldValue>>();
  const entryOf = listsOf(writes.map(({ name }) => name));
  for (const write of writes) {
    if (write.after === undefined) continue;
    const entry = entryOf(write.name);
    const name = entry?.base ?? write.name;
    let row = named.get(name);
    if (row === undefined) {
      row = entry === null ? { name, value: write.after, was: write.before, list: null } : { name, value: undefined, was: undefined, list: [] };
      named.set(name, row);
      rows.push(row);
    }
    if (entry === null) {
      if (row.list === null) row.value = write.after;
      continue;
    }
    const entries = lists.get(name) ?? new Map<string, HeldValue>();
    lists.set(name, entries);
    entries.set(entry.at, write.after);
  }
  for (const row of rows) if (row.list !== null) row.list = listed(lists.get(row.name)!);
  return rows;
}

/** A list's entries in order of their place: `[2]` before `[10]`. */
export const listed = (entries: ReadonlyMap<string, HeldValue>): { at: string; value: HeldValue }[] =>
  [...entries].map(([at, value]) => ({ at, value })).sort((a, b) => Number(a.at) - Number(b.at) || a.at.localeCompare(b.at));

/** Whether two values are the same: the same text, or the same loose file by its key. */
export function same(a: HeldValue | undefined, b: HeldValue | undefined): boolean {
  if (a === undefined || b === undefined) return false;
  if (a.type === "text" && b.type === "text") return a.text === b.text && (a.cut ?? false) === (b.cut ?? false);
  return a.type === "file" && b.type === "file" && a.file.key === b.file.key;
}

/** Why a parameter is drawn lighter: it came back as it was passed in, or it is as in the pass before. */
export type Repeat = "passed in" | "pass before";

/** The parameters of one step or pass, passed in and come back, each side's last write of a name. */
const lastOf = (writes: readonly ValueWrite[]): Map<string, ValueWrite> => new Map(writes.map((write) => [write.name, write]));

/**
 * Which parameters of a step or pass repeat (#2947): one that came back as it was passed in, and, where `before` is the
 * pass before's, one on either side equal to the same name on the same side there. Came back as passed in is said first.
 */
export function repeats(passedIn: readonly ValueWrite[], cameBack: readonly ValueWrite[], before: { passedIn: readonly ValueWrite[]; cameBack: readonly ValueWrite[] } | null): Map<ValueWrite, Repeat> {
  const found = new Map<ValueWrite, Repeat>();
  const went = lastOf(passedIn);
  const [wentBefore, cameBefore] = before === null ? [null, null] : [lastOf(before.passedIn), lastOf(before.cameBack)];
  for (const write of passedIn) if (wentBefore !== null && same(write.after, wentBefore.get(write.name)?.after)) found.set(write, "pass before");
  for (const write of cameBack) {
    if (same(write.after, went.get(write.name)?.after)) found.set(write, "passed in");
    else if (cameBefore !== null && same(write.after, cameBefore.get(write.name)?.after)) found.set(write, "pass before");
  }
  return found;
}

/** How a group's heading counts its repeats beside its values: `2 as in the pass before`, `4 as passed in`. */
export function repeatWords(writes: readonly ValueWrite[], found: ReadonlyMap<ValueWrite, Repeat>): string[] {
  const counts = { "passed in": 0, "pass before": 0 };
  for (const write of writes) {
    const why = found.get(write);
    if (why !== undefined) counts[why] += 1;
  }
  return [counts["passed in"] > 0 ? `${counts["passed in"]} as passed in` : null, counts["pass before"] > 0 ? `${counts["pass before"]} as in the pass before` : null].filter((said) => said !== null);
}
