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
import { loopKeeps, loopParts, repeats, type LoopParts, type Repeat } from "./loop-own";
import { labelOrPass } from "../pass-name";
import { placedWrites, type ValuesBlock } from "./values-by-step";
import { problem, problemStep, rowTone } from "./step-calls";
import { holds } from "./runs";
import type { ViewZone } from "../../time/zone";
import { entryClock, entryTitle } from "./timeline";

/**
 * The block's `view` that draws it *Step by step*, the one that draws its *Changes*, and the one that draws each name's
 * life (#2972, `lives.ts`) (`knobas_source::view`).
 */
export const STEP_BY_STEP = "step_by_step";
export const CHANGES = "changes";
export const LIVES = "lives";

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
  return passes.map((column, n) => ({ key: passKey(row.key, column), at: row.at, column, pass: { n: n + 1, of } }));
}

/** The key of the pass `pass` of the loop keyed `step`: `9/27`, its loop's and its first entry. */
export const passKey = (step: string, pass: ValueColumn): string => `${step}/${pass.first}`;

/** *pass 6 of 10*, where the loop is whole in the block; `null` under a loop the window cuts, which shows the label alone. */
export const passWords = ({ n, of }: { n: number; of: number | null }): string | null => (of === null ? null : `pass ${thousands(n)} of ${thousands(of)}`);

/**
 * What the row of pass `pass` of a loop, its column `column`, says by its fold (#2962): `said`, knobas's words in the
 * interface face, then its `label`, `null` for none. A named pass says *pass 3 of 6 B03* under a whole loop and *B03*
 * under a cut one; an unnamed one *pass 1 of 6* and *pass 87*, the number its adapter hands: knobas counts nothing in a
 * cut loop.
 */
export function passHead(pass: NonNullable<StepRow["pass"]>, column: ValueColumn): { said: string | null; label: string | null } {
  const label = column.label ?? null;
  return { said: passWords(pass) ?? (label === null ? labelOrPass(column) : null), label };
}

/** What the address holds open: a step, and a pass of it where it is a loop; `null` for none. */
export interface OpenRows {
  step: StepRow;
  pass: StepRow | null;
}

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
 * The key of the row *Step by step* opens by itself where the address names none (#2978): its first row, a loop alone
 * with no pass of it. Where the item `failed` (its head's state is drawn in `err` or `warn`), the first row drawn in `err`
 * instead, by its tone or an error line, and of a loop its first pass drawn so: the steps after it that caught or passed
 * on the error are `err` too, so the first is the one that failed. `rows` are those drawn, so with *Only problems* it is
 * reckoned among those. `null` for no rows.
 */
export function firstOpen(rows: readonly StepRow[], failed: boolean, window: ViewWindow | undefined): string | null {
  const failing = failed ? rows.find(({ column }) => rowTone(column) === "err") : undefined;
  if (failing === undefined) return rows[0]?.key ?? null;
  return (passRows(failing, window).find(({ column }) => rowTone(column) === "err") ?? failing).key;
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

/** *Step by step*'s switches that hide rows (#2944, #2945): *Only problems*, *Every step open*, and the rows a press closed with it on. */
export interface Hides {
  problems: boolean;
  every: boolean;
  closed: ReadonlySet<string>;
}

/**
 * Whether *Step by step* draws `row`, a pass of `step` or `step` itself, as `walk` asks it: with *Only problems*, a step
 * that is a problem or holds a pass that is one, and of a loop only its passes that are; with *Every step open*, no pass
 * of a loop a press closed (#2944, #2945).
 */
export function drawnBy({ problems, every, closed }: Hides): (row: StepRow, step: StepRow) => boolean {
  // Whether a step is a problem, worked out once a step, not once each of its passes (#2951).
  const problemAt = new WeakMap<ValueColumn, boolean>();
  const problemOnce = (column: ValueColumn): boolean => {
    let found = problemAt.get(column);
    if (found === undefined) problemAt.set(column, (found = problemStep(column)));
    return found;
  };
  return (row, step) => (!problems || problemOnce(step.column)) && (row.pass === null || ((!problems || problem(row.column)) && (!every || !closed.has(step.key))));
}

/** What an open step shows: its parameters passed in and handed back, and what it set in the item. */
export interface StepGroups {
  passedIn: ValueWrite[];
  cameBack: ValueWrite[];
  /** The item's own values it wrote, and those local to one path: never one it let go, since nothing is drawn as gone. */
  set: ValueWrite[];
  /** A pass's writes of the names its loop keeps (#2947), which its box draws apart from the item's values. */
  kept: ValueWrite[];
  /** The parameters drawn lighter, and why (#2947). */
  repeats: Map<ValueWrite, Repeat>;
}

/** `writes` in the three groups and the box of `loop`, by side and by whether the loop keeps the name; a step keeps none. */
function grouped(writes: Iterable<ValueWrite>, loop?: ValueColumn): StepGroups {
  const groups: StepGroups = { passedIn: [], cameBack: [], set: [], kept: [], repeats: new Map() };
  for (const write of writes) {
    if (write.after === undefined) continue;
    if (write.side === "in") groups.passedIn.push(write);
    else if (write.side === "out") groups.cameBack.push(write);
    else (loopKeeps(loop, write) ? groups.kept : groups.set).push(write);
  }
  return groups;
}

/** The groups of the step at place `at`, each in the order it was written; what came back as passed in is a repeat. */
export function stepGroups(block: Pick<ValuesBlock, "columns" | "writes">, at: number): StepGroups {
  const groups = grouped(placedWrites(block).flatMap(({ write, column }) => (column === at ? [write] : [])));
  groups.repeats = repeats(groups.passedIn, groups.cameBack, null);
  return groups;
}

/** Each loop's writes by where they stand, worked out once a block (#2947): its writes and columns are new with every read. */
const parted = new WeakMap<readonly ValueWrite[], WeakMap<ValueColumn, LoopParts>>();
export function partsOf(block: Pick<ValuesBlock, "writes">, loop: ValueColumn): LoopParts {
  let loops = parted.get(block.writes);
  if (loops === undefined) parted.set(block.writes, (loops = new WeakMap()));
  let parts = loops.get(loop);
  if (parts === undefined) loops.set(loop, (parts = loopParts(block.writes, loop)));
  return parts;
}

/**
 * The groups of pass `n` of `loop`, from 0 (#2946, #2947): its writes by entry, the names the loop keeps in its box, and
 * its parameters that repeat the pass before's, or came back as passed in, drawn lighter. Read beside the pass before
 * alone, so every pass open costs one pass each.
 */
export function passGroups(block: Pick<ValuesBlock, "writes">, loop: ValueColumn, n: number): StepGroups {
  const parts = partsOf(block, loop);
  const groups = grouped(parts.passes[n] ?? [], loop);
  const before = n > 0 ? grouped(parts.passes[n - 1] ?? [], loop) : null;
  groups.repeats = repeats(groups.passedIn, groups.cameBack, before);
  return groups;
}

/** Nothing in any group: a loop that found nothing ran no pass. */
const none = (): StepGroups => ({ passedIn: [], cameBack: [], set: [], kept: [], repeats: new Map() });

/**
 * What the open row shows (#2946): a step's groups; a pass's, and those of a loop that ran once, by its one pass; `null`
 * for a loop with passes and none open, which lists them instead. A loop's own writes, outside its passes, stand on its
 * row (`ownGroups`, #2947): every write of a loop that found nothing is its own, so it shows `null` too, and *Nothing.*
 * only where it wrote nothing.
 */
export function openGroups(block: Pick<ValuesBlock, "columns" | "writes" | "window">, open: OpenRows | null): StepGroups | null {
  if (open === null) return null;
  const { column } = open.step;
  if (open.pass !== null) return passGroups(block, column, open.pass.pass!.n - 1);
  if (!isLoop(column)) return stepGroups(block, open.step.at);
  const passes = column.passes ?? [];
  if (passes.length === 0) return ownGroups(block, column)[0] === null ? none() : null;
  return straight(column, block.window) ? passGroups(block, column, 0) : null;
}

/**
 * What a loop's row draws at its own entries (#2947), as `LoopParts.own` places them: before its passes, after pass `k`,
 * after them; all of them, for a loop that found nothing. Each is the names the loop keeps, for its box, and any other
 * write in the three groups; `null` where nothing was written there, or only let go.
 */
export function ownGroups(block: Pick<ValuesBlock, "writes">, loop: ValueColumn): (StepGroups | null)[] {
  return partsOf(block, loop).own.map((writes) => {
    const groups = grouped(writes, loop);
    return keptOnly(groups) && groups.kept.length === 0 ? null : groups;
  });
}

/** Whether `groups` hold only what a loop keeps: its row draws its box alone, without three empty groups. */
export const keptOnly = ({ passedIn, cameBack, set }: StepGroups): boolean => passedIn.length + cameBack.length + set.length === 0;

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
 * the last runs. A step of another path that ran at once may end after the last one begun (#2964): the run ends with the
 * latest. `null` where the steps say no beginning.
 */
export function runLength(columns: readonly ValueColumn[], now: number): { from: number; to: number } | null {
  const from = instant(columns[0]?.began);
  if (from === null) return null;
  const last = columns.at(-1)!;
  const to = instant(last.ended) ?? (last.ended === undefined ? now : null) ?? from;
  // A step of the other path that still runs ends the run at now.
  const ends = columns.map((column) => instant(column.ended) ?? (running(column) ? now : -Infinity));
  return { from, to: Math.max(from, to, ...ends) };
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

/**
 * A length of time in the words every length to the millisecond is said in (#2992): `582 ms` under a second, hundredths
 * under a minute, `1.26 s` and `6.00 s`, so steps within one second can be told apart, then `1 min 12 s` and `2 h 5 min`.
 * Rounded before its unit is chosen, so 59,996 ms is `1 min`. One that still `runs` says the whole seconds it has
 * reached, floored: a counter never says a second it would step back from when the exact length is said.
 */
export function lengthWords(ms: number, runs = false): string {
  const at = Math.max(0, ms);
  if (!runs && Math.round(at) < 1_000) return `${Math.round(at)} ms`;
  const hundredths = Math.round(at / 10);
  if (!runs && hundredths < 6_000) return `${(hundredths / 100).toFixed(2)} s`;
  const s = runs ? Math.floor(at / 1_000) : Math.round(at / 1_000);
  if (s < 60) return `${s} s`;
  const [m, rest] = [Math.floor(s / 60), s % 60];
  if (m < 60) return rest === 0 ? `${m} min` : `${m} min ${rest} s`;
  return `${Math.floor(m / 60)} h ${m % 60} min`;
}

/** When a step began, said as the time since the run began: `+5 ms`. */
export const sinceWords = (began: number, run: { from: number }): string => `+${lengthWords(began - run.from)}`;

/** When something happened, in words: its milliseconds apart, drawn quieter, and what it says on hover, if anything. */
export interface WhenWords {
  words: string;
  ms: string;
  title?: string | undefined;
}

/**
 * When something happened, as *Step by step*'s and *Changes*' *Began* and *Changes*' *At* say it: the time since the run
 * began (`+5 ms`), or on the clock where *Clock times* is on or the run says no beginning, as the timeline says it
 * (`entryClock`, #2944): `12:59:40` and its milliseconds, `.500`, drawn quieter, and on hover both clocks where the view
 * names another zone than the reader's (`zone`, #3002). `null` for no instant.
 */
export function whenWords(at: string | undefined, clock: boolean, run: { from: number } | null, zone: ViewZone = null): WhenWords | null {
  const instant = at === undefined ? NaN : Date.parse(at);
  if (Number.isNaN(instant)) return null;
  if (clock || run === null) {
    const { clock: words, ms } = entryClock(at!, zone);
    return { words, ms, title: entryTitle(at!, zone) };
  }
  return { words: sinceWords(instant, run), ms: "" };
}
