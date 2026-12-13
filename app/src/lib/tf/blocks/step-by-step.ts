/**
 * What *Step by step* draws of a *values by step* block (spec #2939, #2942; CONTEXT.md *Step by step*), apart from how
 * `TfStepByStep.svelte` lays it out: the rows, the step the address holds open, the three groups of an open step, the
 * run's length and each step's span on it. All of it is the block's own data and the clock: nothing here asks anybody.
 *
 * A **row** is a column of the block, a step. Its **key** is what the block's `pick` holds for it: its first entry in
 * the whole record (`9`), so a copied address holds however a window moves. A loop's passes nest under their row as
 * rows of their own (#2946), keyed `9/27`; the part before `/` is the step.
 */
import type { ValueColumn, ValueWrite } from "../../ipc/entity";
import { placedWrites, type ValuesBlock } from "./values-by-step";

/** The block's `view` that draws it *Step by step*, and the one that draws its *Changes* (`knobas_source::view`). */
export const STEP_BY_STEP = "step_by_step";
export const CHANGES = "changes";

/** One row of the table: a step, by its place among the block's columns. */
export interface StepRow {
  /** What the block's `pick` holds while it is open. */
  key: string;
  /** Its place among the block's columns, from 0. */
  at: number;
  column: ValueColumn;
}

/** The block's rows, in the order the run reached them. */
export function stepRows({ columns }: Pick<ValuesBlock, "columns">): StepRow[] {
  return columns.map((column, at) => ({ key: String(column.first), at, column }));
}

/** The row the address holds open: the one whose key is the step part of `picked` (`9` of `9/27`); `null` for none. */
export function openRow(rows: readonly StepRow[], picked: string | null): StepRow | null {
  if (picked === null) return null;
  const step = picked.split("/")[0];
  return rows.find((row) => row.key === step) ?? null;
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
