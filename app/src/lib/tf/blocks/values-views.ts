/**
 * What the *At a step* and *Changes* views of a *values by step* block draw (#2863), which view comes first, and how a
 * press in any of the three opens a name's history (#2864). All of it is the block's own data, as the grid's is
 * (`values-by-step.ts`, `values-grid.ts`).
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import type { ValuesView } from "../../ipc/sources";
import { columnAt, heldAt, placedWrites, rowKey, writesIn, type PlacedWrite, type ValueRow, type ValuesBlock } from "./values-by-step";
import { writtenCell, type WrittenCell } from "./values-grid";

/** The views in the order their switch draws them, each with its words. */
export const VIEWS: readonly (readonly [ValuesView, string])[] = [
  ["grid", "Grid"],
  ["at_step", "At a step"],
  ["changes", "Changes"],
];

/** The most columns the grid is drawn first for: past them it scrolls sideways. */
const FITS = 9;

/** The view drawn first where the reader has picked none for the page: the grid where it fits, else *At a step*. A pass is one column. */
export const firstView = ({ columns }: Pick<ValuesBlock, "columns">): ValuesView => (columns.length <= FITS ? "grid" : "at_step");

/** The most characters of a value that a row of *At a step* and *Changes* draws, over as many lines as they take. */
export const DRAWN = 200;

/** A write as the views list it. */
export interface Change extends PlacedWrite {
  /**
   * Apart from every other write's, and the same from read to read: its name, its entry and which write of that name at
   * that entry it is. Its place in the block is not: a window that slides on moves every one.
   */
  key: string;
  /** The key of its name's row ({@link ValueRow.key}). */
  row: string;
}

/** Every write of the block, in the order they happened. */
export function changesOf(block: Pick<ValuesBlock, "columns" | "writes">): Change[] {
  const seen = new Map<string, number>();
  return placedWrites(block).map(({ write, column }) => {
    const row = rowKey(write);
    const at = `${row}\n${write.entry}`;
    const nth = seen.get(at) ?? 0;
    seen.set(at, nth + 1);
    return { write, column, row, key: `${at}\n${nth}` };
  });
}

/** A name that a column left alone: what it holds once the column is over, and the write that left it so (`heldAt`). */
export interface KeptValue {
  row: ValueRow;
  value: HeldValue;
  by: PlacedWrite | undefined;
}

/** A name that a column wrote: what it was before the column and what the column left, as the grid's cell has it. */
export interface WrittenValue {
  row: ValueRow;
  left: WrittenCell;
  /** How many writes of the column that took, and the last of them. */
  writes: number;
  last: ValueWrite;
  /**
   * What stood after the column's last entry where another path wrote it later, before that entry (#2964), and the write
   * that left it so: *then scanning, since Scan*. Left out where what the column left is what stood.
   */
  stands?: { value: HeldValue | undefined; by: PlacedWrite };
}

/** Everything as column `at` left it. */
export interface AtColumn {
  /** The names the column wrote, once each, in the rows' order. */
  wrote: WrittenValue[];
  /** The names it left alone that hold a value, the item's own and the local ones, in the rows' order. */
  own: KeptValue[];
  local: KeptValue[];
  /** How many names hold a value once the column is over. */
  held: number;
}

/**
 * What *At a step* lists for column `at` of `columns`: what stood after its last entry (#2964). Before the first one
 * (`-1`) nothing was written: what stood there is all of it, a write before the first column included, as the grid's
 * column before it has it.
 */
export function atColumn(rows: readonly ValueRow[], at: number, columns: readonly ValueColumn[]): AtColumn {
  const wrote: WrittenValue[] = [];
  const [own, local]: [KeptValue[], KeptValue[]] = [[], []];
  let held = 0;
  for (const row of rows) {
    const writes = at < 0 ? [] : writesIn(row, at);
    const { value, by } = heldAt(row, at, columns);
    if (writes.length > 0) {
      const said: WrittenValue = { row, left: writtenCell(at, writes), writes: writes.length, last: writes.at(-1)! };
      wrote.push(by !== undefined && by.column !== at ? { ...said, stands: { value, by } } : said);
    }
    if (value === undefined) continue;
    held += 1;
    if (writes.length === 0) (row.local === undefined ? own : local).push({ row, value, by });
  }
  return { wrote, own, local, held };
}

/**
 * The changes whose name holds `words`, in any case. A name typed whole keeps that one alone, though another begins with
 * it: `status` is not `statusIn`. Two paths' local ones of one name are both kept.
 */
export function narrowed(changes: readonly Change[], words: string): readonly Change[] {
  const wanted = words.trim().toLowerCase();
  if (wanted === "") return changes;
  const whole = changes.filter(({ write }) => write.name.toLowerCase() === wanted);
  return whole.length > 0 ? whole : changes.filter(({ write }) => write.name.toLowerCase().includes(wanted));
}

/**
 * The column a pick stands on, by the last entry it covered when it was picked (`-1` for the one before the first): a
 * window that slides on moves its place and may cut its start, and the newest one gains entries. One that slid out is
 * part of what stood before the first column, which is drawn where the block has it, else the first.
 */
export function pickedColumn({ columns, before }: Pick<ValuesBlock, "columns" | "before">, last: number): number {
  const at = columnAt(columns, last);
  return at < 0 && before === undefined && columns.length > 0 ? 0 : at;
}

/**
 * How many columns `now` has lost at its start since `was`: a window that slid on. Negative where it begins earlier, and 0
 * where none of `was` is left in it. It takes the columns to stand in the order of their `last` as of their `first`, which
 * two paths that ran at once break (#2964): there the kept place may be off by a column, a known limit.
 */
export function slidBy(was: readonly ValueColumn[], now: readonly ValueColumn[]): number {
  const begins = now[0]?.first ?? Infinity;
  const at = was.findIndex(({ last }) => last >= begins);
  return at < 0 || was[at]!.first > now.at(-1)!.last ? 0 : at - columnAt(now, was[at]!.last);
}

/** In place of a write, what stood before the first column: where a history is opened at no write of the block's. */
export const BEFORE = "before";

/** What a press on a row was on: its name, or a value or the room beside one. */
export type Pressed = "name" | "value";

/** A name whose history is open, and the key of the write it was opened at ({@link BEFORE} for what stood before the first column). */
export type OpenedHistory = Pick<ValueRow, "key" | "name" | "local"> & { at: string | null };

/** Where the reader stands in a block: the step picked, by its last entry, the name filter and the open history. */
export interface ValuesPlace {
  picked: number | null;
  filter: string;
  history: OpenedHistory | null;
}

/**
 * Opens the history of the name `of` beside the view (#2864), at `write`, {@link BEFORE} or neither. Where that name's is
 * open, a press on the name closes it, and so does one on the value it's marked at; another value moves the mark.
 */
export type OpenHistory = (of: Pick<ValueRow, "key" | "name" | "local"> & { side?: ValueRow["side"] }, write: ValueWrite | typeof BEFORE | undefined, on: Pressed) => void;

/** Where a history of `row` opens from column `at` of `columns`: the write whose value stands there. */
export function writeAt(row: ValueRow, at: number, columns: readonly ValueColumn[]): ValueWrite | typeof BEFORE | undefined {
  const { by, value } = heldAt(row, at, columns);
  return by?.write ?? (value === undefined ? undefined : BEFORE);
}

/**
 * What a click on a row pressed, `null` where it is no press of the row's: one on a link in it, one that ended a selection of its words, which
 * stay selectable, or one with a modifier.
 */
export function rowPressed(event: MouseEvent): Pressed | null {
  if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return null;
  const on = event.target instanceof Element ? event.target : null;
  if (on !== null && on.closest("a") !== null) return null;
  const selection = getSelection();
  const host = event.currentTarget as HTMLElement;
  if (selection !== null && !selection.isCollapsed && selection.toString() !== "" && (host.contains(selection.anchorNode) || host.contains(selection.focusNode))) return null;
  return on !== null && on.closest(".tf-vbs-name") !== null ? "name" : "value";
}
