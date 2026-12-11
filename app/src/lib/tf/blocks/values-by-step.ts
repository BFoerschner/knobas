/**
 * What a *values by step* block says of each name (spec #2857, #2862; CONTEXT.md *values by step*), apart from how a view
 * draws it: the grid reads it, and so do the block's other views. Nothing here asks anybody: it is the block's own data,
 * read again on each answer of the watch.
 *
 * A **row** is a name together with its line: two paths of an item may each hold a local value of the same name. A
 * **column** is meant by its place in the block's columns, from 0; `-1` is before the first one.
 */
import type { HeldValue, ValueColumn, ValueWrite, ViewBlock, ViewWindow } from "../../ipc/entity";
import { thousands } from "../counted";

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
  /** What it held before the first column; `undefined` where it had no value. */
  start: HeldValue | undefined;
  /** Every write of it, in the order they happened. */
  writes: PlacedWrite[];
}

/** The key of the row a write or a held value belongs to ({@link ValueRow.key}). */
export const rowKey = ({ name, local }: { name: string; local?: string }): string => (local === undefined ? name : `${name}\n${local}`);

/** The block's writes, in order, each with the column it falls in. */
export function placedWrites({ columns, writes }: Pick<ValuesBlock, "columns" | "writes">): PlacedWrite[] {
  let column = -1;
  return writes.map((write) => {
    // The writes are in order, as the columns are (battery clause 44), so each looks on from the one before it.
    while (column + 1 < columns.length && columns[column + 1]!.first <= write.entry) column += 1;
    return { write, column };
  });
}

/**
 * The block's rows: the item's own names first, then the local ones, each sorted by name, and two local ones of one name
 * by their lines. A name that stood before the first column and is never written is a row too.
 */
export function valueRows({ columns, writes, before }: Pick<ValuesBlock, "columns" | "writes" | "before">): ValueRow[] {
  const rows = new Map<string, ValueRow>();
  const rowOf = (of: { name: string; local?: string }): ValueRow => {
    const key = rowKey(of);
    let row = rows.get(key);
    if (row === undefined) rows.set(key, (row = { key, name: of.name, local: of.local, start: undefined, writes: [] }));
    return row;
  };
  for (const held of before?.values ?? []) rowOf(held).start = held.value;
  for (const placed of placedWrites({ columns, writes })) {
    const row = rowOf(placed.write);
    row.writes.push(placed);
    if (placed.column < 0) row.start = placed.write.after;
  }
  return [...rows.values()].sort(
    (a, b) => Number(a.local !== undefined) - Number(b.local !== undefined) || byWords(a.name, b.name) || byWords(a.local ?? "", b.local ?? ""),
  );
}

const byWords = new Intl.Collator("en").compare;

/** The column `entry` falls in: the last one that begins at or before it, `-1` before the first. */
export function columnAt(columns: readonly ValueColumn[], entry: number): number {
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
  return stands === undefined ? focusColumn(block) : columns.findIndex(({ first, last }) => first <= stands && stands <= last);
}

/** The writes of `row` in column `at`, in order. */
export function writesIn(row: ValueRow, at: number): ValueWrite[] {
  return row.writes.filter(({ column }) => column === at).map(({ write }) => write);
}

/**
 * What `row` holds once column `at` is over, and the write that left it so: no write where it stands as it did before the
 * first column, and no value where it has none yet or is gone.
 */
export function heldAt(row: ValueRow, at: number): { value: HeldValue | undefined; by: PlacedWrite | undefined } {
  const by = row.writes.filter(({ column }) => column <= at).at(-1);
  return { value: by === undefined ? row.start : by.write.after, by };
}

/** What column `at` is called; what stood before the first one by the block's label for it, *Before* where it has none. */
export const columnWords = ({ columns, before }: { columns: readonly ValueColumn[]; before: string | undefined }, at: number): string => columns[at]?.label ?? before ?? "Before";

/** Since when a name holds what stood before the first column, in the block's words for it: *since before entry 27*, *since start*. */
export const sinceBefore = (before: string | undefined): string => {
  const label = columnWords({ columns: [], before }, -1);
  // A label's own capital goes inside the sentence, but not that of a name or an abbreviation: *SAP*, *B03*.
  return `since ${/^[A-Z][a-z ]/.test(label) ? `${label[0]!.toLowerCase()}${label.slice(1)}` : label}`;
};

/** The most of a text a tip says: a value may be 64 KiB, and a tip is read at a glance. */
const TIP = 1_000;

/** `value` in words, at most `most` characters of it: a file by its chip's words, an empty text as *empty*. */
export function valueWords(value: HeldValue, most = TIP): string {
  if (value.type === "file") return value.opens.label;
  if (value.text === "") return "empty";
  return value.text.length > most ? `${value.text.slice(0, most)}…` : value.text;
}

/** `value` as a tip says it: its words, and that the adapter cut it where it did. */
export const tipWords = (value: HeldValue): string => (value.type === "text" && value.cut === true ? `${valueWords(value)} (cut by the source)` : valueWords(value));

/** Where a window's entries stand in their whole: *27 to 526 of 527*. */
const placeWords = ({ first, last, total }: ViewWindow): string => `${thousands(first)} to ${thousands(last)} of ${thousands(total)}`;

/** The part of a whole a block covers, as each block that covers one says it: *entries 27 to 526 of 527*. */
export const windowWords = (window: ViewWindow): string => `entries ${placeWords(window)}`;

/** {@link windowWords} where they stand alone, as at a steps bar's start: *Entries 27 to 526 of 527*. */
export const windowTitle = (window: ViewWindow): string => `Entries ${placeWords(window)}`;
