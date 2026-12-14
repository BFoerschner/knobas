/**
 * What the folded *Changes* draws of a *values by step* block (spec #2939, #2948; CONTEXT.md *values by step*), apart
 * from how `TfChanges.svelte` lays it out: a row per step that wrote something, what it set and its counts, and an open
 * loop's passes that wrote something between its own writes. The rows are *Step by step*'s (`step-by-step.ts`), so `pick`
 * means the same on both tabs, and `J` and `K` walk them, past the ones *Changes* lists no row for. All of it is the block's own data: knobas counts, and the adapter hands nothing for it.
 */
import type { ValueColumn, ViewWindow, WriteSide } from "../../ipc/entity";
import { counted, thousands } from "../counted";
import { keptBy } from "./loop-own";
import { openRow, passRows, type StepRow } from "./step-by-step";
import type { Change } from "./values-views";

/** The three groups a write falls in, as *Step by step* opens them: passed in, came back, and set in the item. */
export type Group = "in" | "out" | "set";

/** The group of a write: its parameter's side, else *set*. */
export const groupOf = ({ side }: { side?: WriteSide | undefined }): Group => side ?? "set";

/** The sign and the word each group says itself by, besides its tint, in the order a folded row counts them. */
export const GROUPS: readonly (readonly [Group, string, string])[] = [
  ["in", "→", "passed in"],
  ["out", "←", "came back"],
  ["set", "=", "set"],
];

/**
 * What a folded row says of its writes: the names of the item's values they set, once each, and each group's count. A
 * name only let go is counted with the writes, and not named: it was set to nothing. Nor is a name the row's loop keeps
 * (#2947): it is the loop's, not the item's, and stands among the open row's writes by its full name.
 */
export interface Tally {
  set: string[];
  counts: Record<Group, number>;
}

export function tally(writes: readonly Change[], keeps?: readonly string[]): Tally {
  const counts: Record<Group, number> = { in: 0, out: 0, set: 0 };
  const set = new Set<string>();
  for (const { write } of writes) {
    const group = groupOf(write);
    counts[group] += 1;
    if (group === "set" && write.after !== undefined && !keptBy(keeps, write.name)) set.add(write.name);
  }
  return { set: [...set], counts };
}

const holds = (column: ValueColumn, entry: number): boolean => column.first <= entry && entry <= column.last;

/** The writes among `changes` in `column`'s entries, in order. */
export const writesOf = (changes: readonly Change[], column: ValueColumn): Change[] => changes.filter(({ write }) => holds(column, write.entry));

/** A row of *Changes*: a step of *Step by step*, or what stood before the first one ({@link before}), with its writes. */
export interface FoldedRow {
  row: StepRow;
  writes: Change[];
}

/** The key of the row of writes before the first step, which no `pick` names: an entry is never a word. */
export const BEFORE_KEY = "before";

/**
 * The rows *Changes* lists, each with the writes among `changes` it holds: the steps of `rows` that wrote one, in order,
 * after a row of the writes before the first step where there are any, named by the block's label for it (`before`).
 */
export function foldedRows(rows: readonly StepRow[], changes: readonly Change[], before: string): FoldedRow[] {
  const first = rows[0]?.column.first ?? Infinity;
  const ahead = changes.filter(({ write }) => write.entry < first);
  const lead: FoldedRow[] = ahead.length === 0 ? [] : [{ row: { key: BEFORE_KEY, at: -1, column: { label: before, tone: "ok", first: ahead[0]!.write.entry, last: first - 1 }, pass: null }, writes: ahead }];
  return [...lead, ...rows.map((row) => ({ row, writes: writesOf(changes, row.column) })).filter(({ writes }) => writes.length > 0)];
}

/** A part of an open loop, in the order of its entries: one of its passes, or its own writes between them. */
export type LoopPart = { pass: StepRow; writes: Change[] } | { own: Change[] };

/**
 * What an open loop lists (#2946): its passes that wrote something, each with its writes, and its own writes, outside
 * every pass, where they fall between them. A pass that wrote nothing has no row, as a step that wrote nothing has none.
 * `null` for a row that opens straight to its writes: a step, a loop that ran once, or one that found nothing.
 */
export function loopParts({ row, writes }: FoldedRow, window: ViewWindow | undefined): LoopPart[] | null {
  const passes = passRows(row, window);
  if (passes.length === 0) return null;
  const parts: LoopPart[] = [];
  let at = 0;
  const own = (before: number) => {
    const from = at;
    while (at < writes.length && writes[at]!.write.entry < before) at += 1;
    const mine = writes.slice(from, at).filter(({ write }) => !passes.some(({ column }) => holds(column, write.entry)));
    if (mine.length > 0) parts.push({ own: mine });
  };
  for (const pass of passes) {
    own(pass.column.first);
    const inside = writesOf(writes.slice(at), pass.column);
    at += inside.length;
    if (inside.length > 0) parts.push({ pass, writes: inside });
  }
  own(Infinity);
  return parts;
}

/** How many writes the bar says are shown: *50 writes*, or *12 of 50 writes* where a switch or the filter keeps fewer. */
export const shownWords = (shown: number, all: number): string => (shown === all ? counted(all, "write", "writes", thousands) : `${thousands(shown)} of ${counted(all, "write", "writes", thousands)}`);

/**
 * The row `J` (`by` 1) or `K` (-1) opens from the one keyed `from`, as *Step by step*'s `walk` does over the rows
 * *Changes* lists: every step that wrote something, and the passes listed under the loop `from` stands in or on. From a
 * step or a pass that has no row here (it wrote nothing, and *Step by step* opened it), the walk goes on from where it
 * stands, by its entry: the next listed row after it or the one before it. `null` at an end; the first or the last row
 * from none.
 */
export function walkChanges(folded: readonly FoldedRow[], from: string | null, by: 1 | -1, window: ViewWindow | undefined): StepRow | null {
  const steps = folded.filter(({ row }) => row.key !== BEFORE_KEY);
  const open = openRow(
    steps.map(({ row }) => row),
    from,
    window,
  );
  const list = steps.flatMap((one) => (one.row === open?.step ? [one.row, ...(loopParts(one, window) ?? []).flatMap((part) => ("pass" in part ? [part.pass] : []))] : [one.row]));
  if (from === null) return (by === 1 ? list[0] : list.at(-1)) ?? null;
  const at = list.findIndex(({ key }) => key === from);
  if (at >= 0) return list[at + by] ?? null;
  if (open === null) {
    // A step that wrote nothing, or a pass of a loop that wrote nothing: `pick`'s entry, or its loop's before the `/`.
    const entry = Number(from.split("/")[0]);
    if (!Number.isFinite(entry)) return null;
    return (by === 1 ? list.find(({ column }) => column.first > entry) : list.filter(({ column }) => column.first < entry).at(-1)) ?? null;
  }
  if (open.pass === null) return null;
  const { first } = open.pass.column;
  if (by === 1) return list.find(({ column }) => column.first > first) ?? null;
  // Back to the listed pass before it, else to its loop.
  return list.filter((row) => row.pass !== null && row.column.first < first).at(-1) ?? open.step;
}
