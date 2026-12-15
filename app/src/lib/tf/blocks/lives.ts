/**
 * **A name's life** (#2972), the third fixed view of a *values by step* block, `lives`: a row for each of the item's own
 * names, its values in the order written, the step that wrote each under it, as the mockup's *Process variables, from
 * start to end* draws them. knobas works all of it out from the block's own data; the adapter hands the block as for
 * *Step by step*.
 *
 * - **A row** is a name of the item's own: never a step's parameter, never a name local to one path. Its life starts
 *   with what stood before the first step, where something did, then each write's value in order. A write that let the
 *   name go says so in *Changes*' word.
 * - **A list**, names `base[digits]`, is one row `base` whose value is its entries, each the newest value at its place.
 * - **A long life** is cut in its middle: past {@link LIFE_MOST} writes, the first two and the last two, and how many
 *   stand between, which opens the name's history.
 * - **The loop's own** names (`loop-own.ts`: a name a loop keeps, written at its entries) stand last, in a box of their
 *   own. The rest stand in the order of their first write.
 * - **Not set yet**: a name the item declares (`unset`) and nothing wrote; a name of the item's `keys` is tagged *key*.
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { columnOf, listEntry, loopKeeps } from "./loop-own";
import type { ValuesBlock } from "./values-by-step";

/** The most writes a life draws whole; past it the first two and the last two, and how many stand between. */
export const LIFE_MOST = 5;

/** One value of a life: what the name held from then on (`undefined`: let go), and the step that wrote it. */
export interface LifeValue {
  value: HeldValue | undefined;
  /** The step that wrote it, `null` for what stood before the first step. */
  by: ValueColumn | null;
  /** The write, `null` for what stood before the first step. */
  write: ValueWrite | null;
}

/** A list's entry: its place as written, and the newest value there. */
export interface LifeEntry {
  at: string;
  value: HeldValue;
}

/** One row of the view. */
export interface Life {
  name: string;
  /** Tagged *key*: one of the item's keys. */
  key: boolean;
  /** A name the item declares that nothing wrote yet. */
  unset: boolean;
  /** Its life whole, in order. */
  values: LifeValue[];
  /** As drawn: whole, or the first two and the last two with how many stand between. */
  drawn: { head: LifeValue[]; between: number; tail: LifeValue[] };
  /** A list's entries, at their places; `null` for any other name. */
  list: LifeEntry[] | null;
}

/** The view's rows: the item's own names, then the loop's own. */
export interface Lives {
  own: Life[];
  loop: Life[];
}

/** `values` as drawn: whole up to {@link LIFE_MOST} writes, else cut in the middle. */
function cutLife(values: LifeValue[]): Life["drawn"] {
  const writes = values.filter((one) => one.write !== null).length;
  if (writes <= LIFE_MOST) return { head: values, between: 0, tail: [] };
  // What stood before the first step leads, and two writes after it.
  const lead = values[0]?.write === null ? 3 : 2;
  return { head: values.slice(0, lead), between: values.length - lead - 2, tail: values.slice(-2) };
}

/** The rows of `block` (the block as handed, its loops nested), as {@link Lives} says. */
export function lives(block: Pick<ValuesBlock, "columns" | "writes" | "before" | "keys" | "unset">): Lives {
  type Gathered = { name: string; values: LifeValue[]; entries: Map<string, HeldValue> | null; loop: boolean; first: number };
  const found = new Map<string, Gathered>();
  const keys = new Set(block.keys ?? []);
  const gather = (name: string, loop: boolean, first: number): Gathered => {
    let one = found.get(name);
    if (one === undefined) found.set(name, (one = { name, values: [], entries: null, loop, first }));
    return one;
  };
  for (const held of block.before?.values ?? []) {
    if (held.local !== undefined) continue;
    const entry = listEntry(held.name);
    const one = gather(entry?.base ?? held.name, false, -1);
    if (entry !== null) (one.entries ??= new Map()).set(entry.at, held.value);
    else one.values.push({ value: held.value, by: null, write: null });
  }
  for (const write of block.writes) {
    if (write.local !== undefined || write.side !== undefined) continue;
    const holder = columnOf(block.columns, write.entry);
    const entry = listEntry(write.name);
    const one = gather(entry?.base ?? write.name, loopKeeps(holder, write), write.entry);
    if (entry !== null) {
      const entries = (one.entries ??= new Map());
      if (write.after === undefined) entries.delete(entry.at);
      else entries.set(entry.at, write.after);
    }
    one.values.push({ value: write.after, by: holder ?? null, write });
  }
  const rows = [...found.values()].sort((a, b) => a.first - b.first);
  const life = (one: Gathered): Life => ({
    name: one.name,
    key: keys.has(one.name),
    unset: false,
    values: one.values,
    drawn: one.entries === null ? cutLife(one.values) : { head: [], between: 0, tail: [] },
    list: one.entries === null ? null : [...one.entries].map(([at, value]) => ({ at, value })).sort((a, b) => Number(a.at) - Number(b.at)),
  });
  const own = rows.filter((one) => !one.loop).map(life);
  const unset = (block.unset ?? [])
    .filter((name) => !found.has(name))
    .map((name): Life => ({ name, key: keys.has(name), unset: true, values: [], drawn: { head: [], between: 0, tail: [] }, list: null }));
  return { own: [...own, ...unset], loop: rows.filter((one) => one.loop).map(life) };
}

/** The words under a value: the step that wrote it, `3 Map order`, or for what stood before the first step, `before`. */
export function byWords(one: LifeValue, before: string | undefined): string {
  if (one.by === null) return before ?? "before";
  const { number, label } = one.by;
  return [number, label].filter((part) => part !== undefined && part !== "").join(" ");
}
