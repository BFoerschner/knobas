/**
 * What *Step by step* draws of a *values by step* block (spec #2939, #2942; CONTEXT.md *Step by step*), apart from how
 * `TfStepByStep.svelte` lays it out: the rows, the step the address holds open, the three groups of an open step, the
 * run's length and each step's span on it. All of it is the block's own data and the clock: nothing here asks anybody.
 *
 * A **row** is a column of the block, a step. Its **key** is what the block's `pick` holds for it: its first entry in
 * the whole record (`9`), so a copied address holds however a window moves. A loop's passes nest under their row as
 * rows of their own (#2946), keyed `9/27`; the part before `/` is the step.
 */
import type { ValueColumn, ValueWrite, ViewWindow } from "../../ipc/entity";
import { thousands } from "../counted";
import { placedWrites, type ValuesBlock } from "./values-by-step";

/** The block's `view` that draws it *Step by step*, and the one that draws its *Changes* (`knobas_source::view`). */
export const STEP_BY_STEP = "step_by_step";
export const CHANGES = "changes";

/** One row of the table: a step, by its place among the block's columns, or a pass of a loop under it (#2946). */
export interface StepRow {
  /** What the block's `pick` holds while it is open: the step's first entry, a pass's after its loop's (`9/27`). */
  key: string;
  /** Its step's place among the block's columns, from 0: a pass's is its loop's. */
  at: number;
  column: ValueColumn;
  /** A pass's place in its loop, from 1, and how many the loop ran, `null` where the window cuts it; `null` for a step. */
  pass: { n: number; of: number | null } | null;
}

/** The block's rows, in the order the run reached them: its steps, without the passes under a loop. */
export function stepRows({ columns }: Pick<ValuesBlock, "columns">): StepRow[] {
  return columns.map((column, at) => ({ key: String(column.first), at, column, pass: null }));
}

/** Whether a column is a loop (#2946): it says what it runs over, or has passes. One that found nothing has none. */
export const isLoop = (column: ValueColumn): boolean => column.loop !== undefined || (column.passes?.length ?? 0) > 0;

/**
 * Whether the block's window cuts a loop (#2946): it begins where the window does, or ends where it does, with entries
 * of the whole before or after. One that only begins there is taken as cut too: knobas can't tell the two apart.
 */
export function cutLoop(column: ValueColumn, window: ViewWindow | undefined): boolean {
  if (window === undefined) return false;
  return (column.first === window.first && window.first > 0) || (column.last === window.last && window.last + 1 < window.total);
}

/** A loop that ran once, whole in the block: it opens straight to its one pass, with no row for it (#2946). */
export const straight = (column: ValueColumn, window: ViewWindow | undefined): boolean => column.passes?.length === 1 && !cutLoop(column, window);

/** How often a loop ran, as its row says it beside its name: `×10`, `×0`; `×7+` where the window cuts it. */
export function timesWords(column: ValueColumn, window: ViewWindow | undefined): string {
  return `×${thousands(column.passes?.length ?? 0)}${cutLoop(column, window) ? "+" : ""}`;
}

/** The rows of the passes under the loop at `row`, in order; none for a step, a loop that ran once, or one that found nothing. */
export function passRows(row: StepRow, window: ViewWindow | undefined): StepRow[] {
  const passes = row.column.passes ?? [];
  if (row.pass !== null || straight(row.column, window)) return [];
  const of = cutLoop(row.column, window) ? null : passes.length;
  return passes.map((column, n) => ({ key: `${row.key}/${column.first}`, at: row.at, column, pass: { n: n + 1, of } }));
}

/** *pass 6 of 10*, where the loop is whole in the block; `null` under a loop the window cuts, which shows the label alone. */
export const passWords = ({ n, of }: { n: number; of: number | null }): string | null => (of === null ? null : `pass ${thousands(n)} of ${thousands(of)}`);

/** What the address holds open: a step, and a pass of it where it is a loop; `null` for none. */
export interface OpenRows {
  step: StepRow;
  pass: StepRow | null;
}

const holds = (column: ValueColumn, entry: number): boolean => column.first <= entry && entry <= column.last;

/**
 * What `picked` opens: the step whose entries hold the part before `/` (`9` of `9/27`), and of a loop the pass that holds
 * the part after it. A pass of a loop that ran once is its loop alone. Held entries, not equal keys: a window that moves
 * cuts a loop and its pass at another entry, and a copied address still opens them. `null` for none.
 */
export function openRow(rows: readonly StepRow[], picked: string | null, window?: ViewWindow): OpenRows | null {
  if (picked === null) return null;
  const [step, pass] = picked.split("/").map((part) => (/^\d+$/.test(part) ? Number(part) : NaN));
  const row = rows.find(({ column }) => holds(column, step!));
  if (row === undefined) return null;
  const under = pass === undefined ? undefined : passRows(row, window).find(({ column }) => holds(column, pass));
  return { step: row, pass: under ?? null };
}

/**
 * The rows `J` and `K` walk from the row keyed `from` (#2946): every step, and the passes of the loop `from` stands in
 * or on, after it. With every step open (`all`, #2944), every loop's passes after it: every row drawn.
 */
export function walkRows(rows: readonly StepRow[], from: string | null, window: ViewWindow | undefined, all = false): StepRow[] {
  if (all) return rows.flatMap((row) => [row, ...passRows(row, window)]);
  const open = openRow(rows, from, window);
  if (open === null) return [...rows];
  const under = passRows(open.step, window);
  return rows.flatMap((row) => (row === open.step ? [row, ...under] : [row]));
}

/**
 * The row `J` (`by` 1) or `K` (-1) opens from the one keyed `from`: into an open loop's passes and back out, or every row
 * with `all`; `null` at an end, or where `from` is none of them. It lands only on a row `shows` says is drawn, given the
 * row and its step (#2944, #2945): a pass of a loop closed with every step open, or a row *Only problems* hides, is
 * stepped over, and a hidden `from` still moves to the drawn row next to it.
 */
export function walk(
  rows: readonly StepRow[],
  from: string | null,
  by: 1 | -1,
  window: ViewWindow | undefined,
  all = false,
  shows: (row: StepRow, step: StepRow) => boolean = () => true,
): StepRow | null {
  const list = walkRows(rows, from, window, all);
  // A pass comes after its step, so the last step seen is a pass's own.
  let step = list[0];
  const drawn = list.map((row) => {
    if (row.pass === null) step = row;
    return shows(row, step!);
  });
  const at = from === null ? (by === 1 ? -1 : list.length) : list.findIndex((row) => row.key === from);
  if (at < 0 && from !== null) return null;
  for (let n = at + by; n >= 0 && n < list.length; n += by) if (drawn[n]) return list[n]!;
  return null;
}

/** What an open step shows: its parameters passed in and handed back, and what it set in the item. */
export interface StepGroups {
  passedIn: ValueWrite[];
  cameBack: ValueWrite[];
  /** The item's own values it wrote, and those local to one path: never one it let go, since nothing is drawn as gone. */
  set: ValueWrite[];
}

/** The groups of the step at place `at`, each in the order it was written. */
export function stepGroups(block: Pick<ValuesBlock, "columns" | "writes">, at: number): StepGroups {
  const groups: StepGroups = { passedIn: [], cameBack: [], set: [] };
  for (const { write, column } of placedWrites(block)) {
    if (column !== at || write.after === undefined) continue;
    (write.side === "in" ? groups.passedIn : write.side === "out" ? groups.cameBack : groups.set).push(write);
  }
  return groups;
}

/** The groups of what wrote in `column`'s entries, a pass's or a loop's that ran once: by entry, not by column (#2946). */
export function entryGroups(block: Pick<ValuesBlock, "writes">, column: ValueColumn): StepGroups {
  const groups: StepGroups = { passedIn: [], cameBack: [], set: [] };
  for (const write of block.writes) {
    if (!holds(column, write.entry) || write.after === undefined) continue;
    (write.side === "in" ? groups.passedIn : write.side === "out" ? groups.cameBack : groups.set).push(write);
  }
  return groups;
}

/**
 * What the open row shows (#2946): a step's groups; a pass's, and those of a loop that ran once, by its one pass; none
 * written in a loop that found nothing, since it ran no pass; `null` for a loop with passes and none open, which lists
 * them instead. A loop's own writes, outside its passes, are #2947's.
 */
export function openGroups(block: Pick<ValuesBlock, "columns" | "writes" | "window">, open: OpenRows | null): StepGroups | null {
  if (open === null) return null;
  if (open.pass !== null) return entryGroups(block, open.pass.column);
  const { column } = open.step;
  if (!isLoop(column)) return stepGroups(block, open.step.at);
  const passes = column.passes ?? [];
  if (passes.length === 0) return { passedIn: [], cameBack: [], set: [] };
  return straight(column, block.window) ? entryGroups(block, passes[0]!) : null;
}

/** The words of the three groups, the third naming the item by its kind's word: *Set in the transfer*. */
export const groupWords = (item: string) => ({ passedIn: "Passed in", cameBack: "Came back", set: `Set in the ${item}` });

/** An instant of RFC 3339 in ms, `null` for none or one that doesn't parse. */
const instant = (said: string | undefined): number | null => {
  const at = said === undefined ? NaN : Date.parse(said);
  return Number.isNaN(at) ? null : at;
};

/** When a step began and ended, in ms; `ended` is `null` while it runs. */
export interface StepTimes {
  began: number | null;
  ended: number | null;
}

export const stepTimes = (column: ValueColumn): StepTimes => ({ began: instant(column.began), ended: instant(column.ended) });

/**
 * The run's length, which every bar is drawn on: from the first step's beginning to the last one's end, or to `now` while
 * the last runs. `null` where the steps say no beginning.
 */
export function runLength(columns: readonly ValueColumn[], now: number): { from: number; to: number } | null {
  const from = instant(columns[0]?.began);
  if (from === null) return null;
  const last = columns.at(-1)!;
  const to = instant(last.ended) ?? (last.ended === undefined ? now : null) ?? from;
  return { from, to: Math.max(from, to) };
}

/** Whether a step still runs: it began and has no end. Its *Took* counts on, and the run with it. */
export const running = (column: ValueColumn): boolean => column.began !== undefined && column.ended === undefined;

/** Where a step's bar stands on the run's length, as fractions of it; `null` where it says no beginning. */
export function barOf(times: StepTimes, run: { from: number; to: number }, now: number): { left: number; width: number } | null {
  if (times.began === null) return null;
  const length = run.to - run.from;
  if (length <= 0) return { left: 0, width: 1 };
  const to = Math.min(times.ended ?? now, run.to);
  const left = Math.min(1, Math.max(0, (times.began - run.from) / length));
  return { left, width: Math.max(0, Math.min(1 - left, (to - times.began) / length)) };
}

/** A length of time in the words the table says it in: `8 ms` under a second, `2.4 s` under ten, then `1 min 12 s`. */
export function lengthWords(ms: number): string {
  const at = Math.max(0, ms);
  if (at < 1_000) return `${Math.round(at)} ms`;
  if (at < 10_000) return `${(Math.round(at / 100) / 10).toFixed(1)} s`;
  const s = Math.round(at / 1_000);
  if (s < 60) return `${s} s`;
  const [m, rest] = [Math.floor(s / 60), s % 60];
  if (m < 60) return rest === 0 ? `${m} min` : `${m} min ${rest} s`;
  return `${Math.floor(m / 60)} h ${m % 60} min`;
}

/** When a step began, said as the time since the run began: `+5 ms`. */
export const sinceWords = (began: number, run: { from: number }): string => `+${lengthWords(began - run.from)}`;

/** When a step began on the clock, as *Clock times* says it (#2944): `12:59:40.500`, in the reader's zone, 24 hours. */
export function clockWords(at: number): string {
  const day = new Date(at);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(day.getHours())}:${two(day.getMinutes())}:${two(day.getSeconds())}.${String(day.getMilliseconds()).padStart(3, "0")}`;
}
