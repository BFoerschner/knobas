/**
 * What *Step by step*'s panel says (spec #2939, #2944; CONTEXT.md *Step by step*): the item's own values as the open
 * step or pass left them, *at the end* with none open. A parameter never stands there, nor a value local to one path:
 * the panel is the item's. What the open row changed is *set here*, with what it was before; every other value says
 * since which step it holds so, or since what stood before the first step. A name in the block's `keys` is tagged
 * *key*, and one in its `unset` is *not set yet* until a write sets it. A value let go is not listed: nothing is drawn as
 * gone.
 *
 * All of it is the block's own data, by entry, so a loop's pass is read as its entries and a window that moves changes
 * nothing. The names a loop keeps (#2947) are never among the item's values: with the loop or one of its passes open,
 * they stand in a section of their own after them, *The loop's own, kept by the engine*. A list, names `base[digits]`,
 * is one row `base` with its entries, in both.
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { keptBy, listed, listsOf } from "./loop-own";
import { isLoop, type OpenRows } from "./step-by-step";
import { sinceBefore, type ValuesBlock } from "./values-by-step";

/** One value of the panel. */
export interface PanelValue {
  name: string;
  /** What it holds; `undefined` for a name not set yet, and for a list. */
  value: HeldValue | undefined;
  /** A name of the item's keys. */
  key: boolean;
  /** A name the item declares that nothing has written yet, where the panel stands. */
  unset: boolean;
  /** Set by the open row: it says so, and what it was before, `undefined` where it had no value. */
  here: boolean;
  was: HeldValue | undefined;
  /** Since when it holds so, `since 6 prepare_cache_message`, `since start`; `null` where it is set here or not set yet. */
  since: string | null;
  /** A list's entries, each at its place, where the name is a list's base (#2947); `null` for any other. */
  list: { at: string; value: HeldValue }[] | null;
}

export interface Panel {
  /** *at the end*, or *as step 6, prepare_cache_message, left them*. */
  heading: string;
  values: PanelValue[];
  /** The open loop's own names, kept by the engine (#2947); `null` where no loop that keeps names is open. */
  loop: PanelValue[] | null;
}

/** A step as the panel names it: `6 prepare_cache_message`, its label alone where the adapter hands no number. */
const stepWords = ({ number, label }: ValueColumn): string => (number === undefined ? label : `${number} ${label}`);

/** The panel's heading for what is open. */
function headingOf(open: OpenRows | null): string {
  if (open === null) return "at the end";
  const { column } = open.step;
  const step = column.number === undefined ? column.label : `step ${column.number}, ${column.label},`;
  const pass = open.pass === null ? "" : ` pass ${open.pass.column.label},`;
  return `as ${step}${pass} left them`;
}

const own = (write: ValueWrite): boolean => write.side === undefined && write.local === undefined;
const byWords = new Intl.Collator("en").compare;

/** The column of `columns`, in order, whose entries hold `entry`; `undefined` for none. */
function columnOf(columns: readonly ValueColumn[], entry: number): ValueColumn | undefined {
  let [low, high] = [0, columns.length - 1];
  while (low <= high) {
    const mid = (low + high) >> 1;
    const column = columns[mid]!;
    if (entry < column.first) high = mid - 1;
    else if (entry > column.last) low = mid + 1;
    else return column;
  }
  return undefined;
}

/** What one section lists from: each name's writes up to where the panel stands, and what stood before the first step. */
interface Written {
  writes: Map<string, ValueWrite[]>;
  started: Map<string, HeldValue>;
}
const written = (): Written => ({ writes: new Map(), started: new Map() });

/** The panel of `block` with `open` open, `null` for none. */
export function panelOf(block: Pick<ValuesBlock, "columns" | "writes" | "before" | "keys" | "unset" | "window">, open: OpenRows | null): Panel {
  const at = open === null ? null : (open.pass ?? open.step).column;
  const until = at?.last ?? Infinity;
  const loop = open !== null && isLoop(open.step.column) && (open.step.column.keeps?.length ?? 0) > 0 ? open.step.column : null;
  const item = written();
  const kept = written();
  // What stood before the block: a window that begins inside a loop carries what the loop kept (#2947).
  const first = block.columns[0];
  const carries = block.window !== undefined && first !== undefined && first.first === block.window.first;
  for (const held of block.before?.values ?? []) {
    if (held.local !== undefined) continue;
    const keptHere = carries && keptBy(first.keeps, held.name);
    if (!keptHere) item.started.set(held.name, held.value);
    else if (first === loop) kept.started.set(held.name, held.value);
  }
  for (const write of block.writes) {
    if (write.entry > until) break;
    if (!own(write)) continue;
    const holder = columnOf(block.columns, write.entry);
    const keptHere = holder !== undefined && keptBy(holder.keeps, write.name);
    const into = !keptHere ? item : holder === loop ? kept : null;
    const mine = into?.writes.get(write.name);
    if (mine !== undefined) mine.push(write);
    else into?.writes.set(write.name, [write]);
  }
  const keys = new Set(block.keys ?? []);
  const section = ({ writes, started }: Written, unset: ReadonlySet<string>): PanelValue[] => {
    /** Each name's value, with the entry of the write that left it so: a list says since its newest entry's. */
    const values: { value: PanelValue; by: number }[] = [];
    for (const name of new Set([...started.keys(), ...writes.keys(), ...unset])) {
      const all = writes.get(name) ?? [];
      const by = all.at(-1);
      const value = by === undefined ? started.get(name) : by.after;
      const base = { name, key: keys.has(name), unset: false, here: false, was: undefined, since: null, list: null };
      if (by === undefined && value === undefined) {
        if (unset.has(name)) values.push({ value: { ...base, value: undefined, unset: true }, by: -1 });
        continue;
      }
      if (value === undefined) continue;
      if (at !== null && by !== undefined && by.entry >= at.first) {
        const firstHere = all.find((write) => write.entry >= at.first)!;
        values.push({ value: { ...base, value, here: true, was: firstHere.before }, by: by.entry });
        continue;
      }
      const step = by === undefined ? undefined : columnOf(block.columns, by.entry);
      values.push({ value: { ...base, value, since: step === undefined ? sinceBefore(block.before?.label) : `since ${stepWords(step)}` }, by: by?.entry ?? -1 });
    }
    return fold(values).sort((a, b) => byWords(a.name, b.name));
  };
  return { heading: headingOf(open), values: section(item, new Set(block.unset ?? [])), loop: loop === null ? null : section(kept, new Set()) };
}

/** `values` with a list's entries, names `base[digits]`, folded into one row `base`, which says since its newest entry. */
function fold(values: readonly { value: PanelValue; by: number }[]): PanelValue[] {
  const rows: PanelValue[] = [];
  const lists = new Map<string, { row: PanelValue; by: number; entries: Map<string, HeldValue> }>();
  const entryOf = listsOf(values.map(({ value }) => value.name));
  for (const { value, by } of values) {
    const entry = entryOf(value.name);
    if (entry === null || value.value === undefined) {
      rows.push(value);
      continue;
    }
    let list = lists.get(entry.base);
    if (list === undefined) {
      list = { row: { ...value, name: entry.base, value: undefined, was: undefined, key: false, list: [] }, by: -2, entries: new Map() };
      lists.set(entry.base, list);
      rows.push(list.row);
    }
    list.entries.set(entry.at, value.value);
    list.row.here ||= value.here;
    if (by > list.by) [list.by, list.row.since] = [by, value.since];
  }
  for (const { row, entries } of lists.values()) {
    row.list = listed(entries);
    if (row.here) row.since = null;
  }
  return rows;
}
