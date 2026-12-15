/**
 * What the folded *Changes* draws of a *values by step* block (spec #2939, #2948; CONTEXT.md *values by step*), apart
 * from how `TfChanges.svelte` lays it out: a row per step that wrote something, what it set and its counts, and an open
 * loop's passes that wrote something between its own writes. The rows are *Step by step*'s (`step-by-step.ts`), so `pick`
 * means the same on both tabs, and `J` and `K` walk them with its `walk`, past the ones *Changes* lists no row for
 * ({@link listedBy}). All of it is the block's own data: knobas counts, and the adapter hands nothing for it.
 */
import type { ValueColumn, ValueWrite, ViewWindow, WriteSide } from "../../ipc/entity";
import { counted, thousands } from "../counted";
import { loopKeeps, loopParts } from "./loop-own";
import { holds } from "./runs";
import { passKey, passRows, type StepRow } from "./step-by-step";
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
 * name only let go is counted with the writes, and not named: it was set to nothing. A name the row's loop keeps (#2947)
 * is neither named nor counted: it is the loop's, not the item's, and stands among the open row's writes by its full
 * name, under *Everything* alone (ruling of 2026-12-14, #2947, #2948).
 */
export interface Tally {
  set: string[];
  counts: Record<Group, number>;
}

/** The tally of `writes`, the writes of a row whose step is `holder`: a loop's, a pass's under it. */
export function tally(writes: readonly Change[], holder: ValueColumn | undefined): Tally {
  const counts: Record<Group, number> = { in: 0, out: 0, set: 0 };
  const set = new Set<string>();
  for (const { write } of writes) {
    if (loopKeeps(holder, write)) continue;
    const group = groupOf(write);
    counts[group] += 1;
    if (group === "set" && write.after !== undefined) set.add(write.name);
  }
  return { set: [...set], counts };
}

/** The write a listed change stands for. */
const writeOf = ({ write }: Change): ValueWrite => write;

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
 * `null` for a row that opens straight to its writes: a step, a loop that ran once, or one that found nothing. Where
 * each write stands is `loopParts`'s, as *Step by step* draws it.
 */
export function changesParts({ row, writes }: FoldedRow, window: ViewWindow | undefined): LoopPart[] | null {
  const passes = passRows(row, window);
  if (passes.length === 0) return null;
  const { own, passes: inside } = loopParts(writes, row.column, writeOf);
  const parts: LoopPart[] = [];
  const ownAt = (k: number) => {
    if (own[k]!.length > 0) parts.push({ own: own[k]! });
  };
  passes.forEach((pass, k) => {
    ownAt(k);
    if (inside[k]!.length > 0) parts.push({ pass, writes: inside[k]! });
  });
  ownAt(passes.length);
  return parts;
}

/** How many writes the bar says are shown: *50 writes*, or *12 of 50 writes* where a switch or the filter keeps fewer. */
export const shownWords = (shown: number, all: number): string => (shown === all ? counted(all, "write", "writes", thousands) : `${thousands(shown)} of ${counted(all, "write", "writes", thousands)}`);

/**
 * Whether *Changes* lists `row`, as *Step by step*'s `walk` asks of the step `step` it stands in: a step that wrote one
 * of the folded rows' writes, and a pass of such a loop that wrote one, where its loop is drawn open (`opens`, given the
 * loop's key and its writes). `walk` steps over the rest, so `J` and `K` go on from a step or a pass *Step by step*
 * opened that has no row here (it wrote nothing) to the listed row next to it. Each loop's passes are read once a
 * `folded`; `opens` is asked on each walk, since which loop is open moves with the keys.
 */
export function listedBy(folded: readonly FoldedRow[]): (opens: (key: string, writes: readonly Change[]) => boolean) => (row: StepRow, step: StepRow) => boolean {
  const steps = new Map(folded.filter(({ row }) => row.key !== BEFORE_KEY).map(({ row, writes }) => [row.key, writes]));
  const passes = new Set<string>();
  for (const { row, writes } of folded) {
    const columns = row.column.passes ?? [];
    if (row.key === BEFORE_KEY || columns.length === 0) continue;
    loopParts(writes, row.column, writeOf).passes.forEach((inside, k) => {
      if (inside.length > 0) passes.add(passKey(row.key, columns[k]!));
    });
  }
  return (opens) => (row, step) => {
    const writes = steps.get(step.key);
    return writes !== undefined && (row.pass === null || (passes.has(row.key) && opens(step.key, writes)));
  };
}
