/**
 * What *Step by step*'s panel says (spec #2939, #2944; CONTEXT.md *Step by step*): the item's own values as the open
 * step or pass left them, *at the end* with none open. A parameter never stands there, nor a value local to one path:
 * the panel is the item's. What the open row changed is *set here*, with what it was before; every other value says
 * since which step it holds so, or since what stood before the first step. A name in the block's `keys` is tagged
 * *key*, and one in its `unset` is *not set yet* until a write sets it. A value let go is not listed: nothing is drawn as
 * gone.
 *
 * All of it is the block's own data, by entry, so a loop's pass is read as its entries and a window that moves changes
 * nothing. The loop's own names, kept by the engine, are #2947's section under these.
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import type { OpenRows } from "./step-by-step";
import { sinceBefore, type ValuesBlock } from "./values-by-step";

/** One value of the panel. */
export interface PanelValue {
  name: string;
  /** What it holds; `undefined` for a name not set yet. */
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
}

export interface Panel {
  /** *at the end*, or *as step 6, prepare_cache_message, left them*. */
  heading: string;
  values: PanelValue[];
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

/** The panel of `block` with `open` open, `null` for none. */
export function panelOf(block: Pick<ValuesBlock, "columns" | "writes" | "before" | "keys" | "unset">, open: OpenRows | null): Panel {
  const at = open === null ? null : (open.pass ?? open.step).column;
  const until = at?.last ?? Infinity;
  const keys = new Set(block.keys ?? []);
  const unset = new Set(block.unset ?? []);
  const started = new Map<string, HeldValue>((block.before?.values ?? []).filter((held) => held.local === undefined).map((held) => [held.name, held.value]));
  /** Each own name's writes up to where the panel stands, in order. */
  const written = new Map<string, ValueWrite[]>();
  for (const write of block.writes) {
    if (write.entry > until || !own(write)) continue;
    written.set(write.name, [...(written.get(write.name) ?? []), write]);
  }
  const stepOf = (entry: number) => block.columns.find(({ first, last }) => first <= entry && entry <= last);
  const names = [...new Set([...started.keys(), ...written.keys(), ...unset])].sort(byWords);
  const values: PanelValue[] = [];
  for (const name of names) {
    const writes = written.get(name) ?? [];
    const by = writes.at(-1);
    const value = by === undefined ? started.get(name) : by.after;
    const base = { name, key: keys.has(name), unset: false, here: false, was: undefined, since: null };
    if (by === undefined && value === undefined) {
      if (unset.has(name)) values.push({ ...base, value: undefined, unset: true });
      continue;
    }
    if (value === undefined) continue;
    const inOpen = at !== null && by !== undefined && by.entry >= at.first;
    if (inOpen) {
      const first = writes.find((write) => write.entry >= at.first)!;
      values.push({ ...base, value, here: true, was: first.before });
      continue;
    }
    const step = by === undefined ? undefined : stepOf(by.entry);
    values.push({ ...base, value, since: step === undefined ? sinceBefore(block.before?.label) : `since ${stepWords(step)}` });
  }
  return { heading: headingOf(open), values };
}
