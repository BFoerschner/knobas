/**
 * What a *values by step* block says of each name (spec #2857, #2862; CONTEXT.md *values by step*), apart from how a view
 * draws it: the grid reads it, and so do the block's other views. Nothing here asks anybody: it is the block's own data,
 * read again on each answer of the watch.
 *
 * A **row** is a name together with its line: two paths of an item may each hold a local value of the same name. A
 * **column** is meant by its place in the block's columns, from 0; `-1` is before the first one.
 */
import { inSentence } from "../adapter-page/address";
import type { EarlierLink, HeldValue, ValueColumn, ValueRun, ValueWrite, ViewBlock, ViewWindow, WriteSide } from "../../ipc/entity";
import { thousands } from "../counted";
import { labelOrPass } from "../pass-name";
import { cutTo, heldBy, runsOf } from "./runs";

/**
 * What the item's own values are called (#2976): by the kind, *Values of the transfer*, or by the source's own word where
 * the block hands one (`values`, *Process variables*), as written. `heading` heads *Step by step*'s panel and is its
 * switch, `title` is the switch's title, `choice` is *Changes*' choice of writes. A step's groups keep the kind's word.
 */
export function ownWords({ values }: { values?: string | undefined }, item: string): { heading: string; title: string; choice: string } {
  if (values === undefined) return { heading: `Values of the ${item}`, title: `Show the ${item}'s values beside the steps`, choice: `The ${item}'s values` };
  return { heading: values, title: `Show the ${inSentence(values)} beside the steps`, choice: values };
}

/** The block, as the adapter sends it. */
export type ValuesBlock = Extract<ViewBlock, { type: "values_by_step" }>;

/** A write and the column it falls in, `-1` where it happened before the first one. */
export interface PlacedWrite {
  write: ValueWrite;
  column: number;
}

/** A name of the block, and all that happened to it. */
export interface ValueRow {
  /** Apart from every other row's: the name and its line. */
  key: string;
  name: string;
  /** The line of a local name; `undefined` for the item's own. */
  local: string | undefined;
  /**
   * The side of a step's parameter (spec #2939, #2942): it holds only inside the column it was written in, so no line
   * runs on after it and it's never gone. `undefined` for the item's own and a local one.
   */
  side: WriteSide | undefined;
  /** What it held before the first column; `undefined` where it had no value. */
  start: HeldValue | undefined;
  /** Every write of it, in the order they happened. */
  writes: PlacedWrite[];
}

/** The key of the row a write or a held value belongs to ({@link ValueRow.key}); a parameter's apart from a value's of its name. */
export const rowKey = ({ name, local, side }: { name: string; local?: string; side?: WriteSide }): string =>
  `${local === undefined ? name : `${name}\n${local}`}${side === undefined ? "" : `\n${side}`}`;

/** The words of a parameter's side, as a row says it in place of a local name's line. */
export const sideWords = (side: WriteSide): string => (side === "in" ? "passed in" : "came back");

/** The line a row's name stands with: a local one's, a parameter's side, none for the item's own. */
export const lineOf = ({ local, side }: { local?: string | undefined; side?: WriteSide | undefined }): string | undefined =>
  local ?? (side === undefined ? undefined : sideWords(side));

/**
 * The block as the grid, *At a step* and *Changes* draw it (#2946): a loop's passes as columns of their own, as a block
 * of flat columns from an older adapter is drawn, each column a step. A loop's entries before its first pass, its own,
 * are a column of the loop's ahead of them; a loop that found nothing is its own column. Where the loop has runs
 * (#2964), its own entries are its runs less every pass's, and each stretch of them after a pass is that pass's column's,
 * so no other path's column holds it.
 */
export function flatBlock(block: ValuesBlock): ValuesBlock {
  if (!block.columns.some((column) => (column.passes?.length ?? 0) > 0)) return block;
  const columns = block.columns.flatMap(({ passes, ...column }): ValueColumn[] => {
    if (passes === undefined || passes.length === 0) return [column];
    if (column.runs !== undefined && column.runs.length > 0) return ownedBy(column, passes);
    const lead = passes[0]!.first > column.first ? cutTo(column, column.first, passes[0]!.first - 1) : null;
    return [...(lead === null ? [] : [lead]), ...passes];
  });
  // A pass may begin after a column of another path that began after its loop (#2964): the columns stand by their first.
  return { ...block, columns: columns.sort((a, b) => a.first - b.first) };
}

/**
 * The flat columns of `loop`, a loop with runs (#2964), and its `passes`: its own entries, its runs less every pass's, each
 * stretch in the column of the last pass begun at or before it, as `loopParts` places a write there; those before its
 * first pass are a column of the loop's ahead of them.
 */
function ownedBy(loop: ValueColumn, passes: readonly ValueColumn[]): ValueColumn[] {
  const own = less(runsOf(loop), passes.flatMap(runsOf).sort((a, b) => a.first - b.first));
  const lead: ValueRun[] = [];
  const after = passes.map((): ValueRun[] => []);
  for (const run of own) {
    // The passes stand in the order of their first, so the last one begun is the last one counted.
    const at = passes.filter((pass) => pass.first <= run.first).length - 1;
    (at < 0 ? lead : after[at]!).push(run);
  }
  const { passes: _passes, ...head } = loop;
  return [...(lead.length === 0 ? [] : [withRuns(head, lead)]), ...passes.map((pass, k) => (after[k]!.length === 0 ? pass : withRuns(pass, [...runsOf(pass), ...after[k]!])))];
}

/** `runs`, in order, less the entries of `minus`, sorted by where each begins. */
function less(runs: readonly ValueRun[], minus: readonly ValueRun[]): ValueRun[] {
  const left: ValueRun[] = [];
  for (const run of runs) {
    let from = run.first;
    for (const cut of minus) {
      if (cut.last < from || cut.first > run.last) continue;
      if (cut.first > from) left.push({ first: from, last: cut.first - 1 });
      from = Math.max(from, cut.last + 1);
    }
    if (from <= run.last) left.push({ first: from, last: run.last });
  }
  return left;
}

/** `column` over `runs`, put in order: its `first` and `last` theirs, and `runs` only where there is more than one. */
function withRuns(column: ValueColumn, runs: readonly ValueRun[]): ValueColumn {
  const sorted = [...runs].sort((a, b) => a.first - b.first);
  const { runs: _runs, ...rest } = column;
  const placed = { ...rest, first: sorted[0]!.first, last: sorted.at(-1)!.last };
  return sorted.length > 1 ? { ...placed, runs: sorted } : placed;
}

/**
 * The block's writes, in order, each with the column it falls in: the one whose runs hold its entry (#2964), and where
 * none does, the last that begins before it, as a loop's own entries after a pass fall in that pass's.
 */
export function placedWrites({ columns, writes }: Pick<ValuesBlock, "columns" | "writes">): PlacedWrite[] {
  return writes.map((write) => ({ write, column: columnAt(columns, write.entry) }));
}

/**
 * The block's rows: the item's own names first, then the local ones, each sorted by name, and two local ones of one name
 * by their lines. A name that stood before the first column and is never written is a row too.
 */
export function valueRows({ columns, writes, before }: Pick<ValuesBlock, "columns" | "writes" | "before">): ValueRow[] {
  const rows = new Map<string, ValueRow>();
  const rowOf = (of: { name: string; local?: string; side?: WriteSide }): ValueRow => {
    const key = rowKey(of);
    let row = rows.get(key);
    if (row === undefined) rows.set(key, (row = { key, name: of.name, local: of.local, side: of.side, start: undefined, writes: [] }));
    return row;
  };
  for (const held of before?.values ?? []) rowOf(held).start = held.value;
  for (const placed of placedWrites({ columns, writes })) {
    const row = rowOf(placed.write);
    row.writes.push(placed);
    if (placed.column < 0) row.start = placed.write.after;
  }
  return [...rows.values()].sort((a, b) => rank(a) - rank(b) || byWords(a.name, b.name) || byWords(lineOf(a) ?? "", lineOf(b) ?? ""));
}

/** The item's own names first, then the local ones, then the steps' parameters. */
const rank = (row: ValueRow): number => (row.side !== undefined ? 2 : row.local !== undefined ? 1 : 0);

const byWords = new Intl.Collator("en").compare;

/**
 * The column `entry` falls in: the one whose runs hold it (#2964), else the last one that begins at or before it, `-1`
 * before the first.
 */
export function columnAt(columns: readonly ValueColumn[], entry: number): number {
  const held = heldBy(columns, entry);
  if (held >= 0) return held;
  const after = columns.findIndex((column) => column.first > entry);
  return (after < 0 ? columns.length : after) - 1;
}

/**
 * The column the block opens on: the one its focus falls in. The last where it names none or one no column covers, which
 * the battery refuses; `-1` where there is no column.
 */
export function focusColumn({ columns, focus }: Pick<ValuesBlock, "columns" | "focus">): number {
  const at = focus === undefined ? -1 : columnAt(columns, focus);
  return at < 0 ? columns.length - 1 : at;
}

/**
 * The column the item stands or stopped in, whatever the block opens on: where its adapter doesn't say, the one it opens
 * on. `-1` where the block covers another part of the whole.
 */
export function standsColumn(block: Pick<ValuesBlock, "columns" | "focus" | "stands">): number {
  const { columns, stands } = block;
  return stands === undefined ? focusColumn(block) : heldBy(columns, stands);
}

/** The writes of `row` in column `at`, in order. */
export function writesIn(row: ValueRow, at: number): ValueWrite[] {
  return row.writes.filter(({ column }) => column === at).map(({ write }) => write);
}

/**
 * What `row` holds once column `at` of `columns` is over, after its last entry, and the write that left it so: no write
 * where it stands as it did before the first column, and no value where it has none yet or is gone. Where two paths ran
 * at once (#2964), what the other wrote before that entry stands too.
 */
export function heldAt(row: ValueRow, at: number, columns: readonly ValueColumn[]): { value: HeldValue | undefined; by: PlacedWrite | undefined } {
  const until = columns[at]?.last;
  // Before the first column, what was written there; after one, every write up to its last entry, and its own.
  const over = ({ column, write }: PlacedWrite) => column === at || (until !== undefined && write.entry <= until);
  // A parameter holds inside its own column alone (#2942).
  const by = row.writes.filter((placed) => (row.side === undefined ? over(placed) : placed.column === at)).at(-1);
  return { value: by === undefined ? (row.side === undefined || at < 0 ? row.start : undefined) : by.write.after, by };
}

/** What column `at` is called; what stood before the first one by the block's label for it, *Before* where it has none. */
export function columnWords({ columns, before }: { columns: readonly ValueColumn[]; before: string | undefined }, at: number): string {
  const column = columns[at];
  return column === undefined ? (before ?? "Before") : labelOrPass(column);
}

/** Since when a name holds what stood before the first column, in the block's words for it: *since before entry 27*, *since start*. */
export const sinceBefore = (before: string | undefined): string => {
  const label = columnWords({ columns: [], before }, -1);
  // A label's own capital goes inside the sentence, but not that of a name or an abbreviation: *SAP*, *B03*.
  return `since ${/^[A-Z][a-z ]/.test(label) ? `${label[0]!.toLowerCase()}${label.slice(1)}` : label}`;
};

/** The most of a text a tip says: a value may be 64 KiB, and a tip is read at a glance. */
const TIP = 1_000;

/** `value` in words, at most `most` characters of it: a file by its chip's words (and tag, where handed), an empty text as *empty*. */
export function valueWords(value: HeldValue, most = TIP): string {
  if (value.type === "file") return value.tag === undefined ? value.opens.label : `${value.opens.label} ${value.tag}`;
  if (value.text === "") return "empty";
  return value.text.length > most ? `${value.text.slice(0, most)}…` : value.text;
}

/** `value` as a tip says it: its words, and that the adapter cut it where it did. */
export const tipWords = (value: HeldValue): string => (value.type === "text" && value.cut === true ? `${valueWords(value)} (cut by the source)` : valueWords(value));

/** Where a window's entries stand in their whole: *27 to 526 of 527*. */
const placeWords = ({ first, last, total }: ViewWindow): string => `${thousands(first)} to ${thousands(last)} of ${thousands(total)}`;

/** The part of a whole a block covers, as each block that covers one says it: *entries 27 to 526 of 527*. */
export const windowWords = (window: ViewWindow): string => `entries ${placeWords(window)}`;

/**
 * A block's ways to the window before its own and back to the newest (#2959), `earlier` first, each as its words and
 * the address with its view state in place of the shown one's, as a timeline's are. None where `hrefAt` is `null`: a
 * detail has no view state to lead by.
 */
export function windowLinks({ earlier, later }: { earlier?: EarlierLink | undefined; later?: EarlierLink | undefined }, hrefAt: ((state: Record<string, string[]>) => string) | null): { label: string; href: string }[] {
  if (hrefAt === null) return [];
  return [earlier, later].flatMap((link) => (link === undefined ? [] : [{ label: link.label, href: hrefAt(link.state ?? {}) }]));
}

/** {@link windowWords} where they stand alone, as at a steps bar's start: *Entries 27 to 526 of 527*. */
export const windowTitle = (window: ViewWindow): string => `Entries ${placeWords(window)}`;
