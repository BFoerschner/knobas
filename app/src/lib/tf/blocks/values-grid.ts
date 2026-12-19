/**
 * The grid of a *values by step* block (#2862): what each cell of a row draws, how wide its columns are, and where a
 * read leaves its sideways scroll. The widths are numbers here, never measured, so a column that joins moves none of
 * those drawn, a landing reads no layout it doesn't need, and which columns are in view is known before any is drawn (#2868).
 */
import type { HeldValue, ValueColumn, ValueWrite } from "../../ipc/entity";
import { thousands } from "../counted";
import { columnAt, tipWords, type ValueRow } from "./values-by-step";

/** A cell of a row, from column `at`. A value that holds and an empty stretch are one cell over `span` columns. */
export type GridCell =
  | WrittenCell
  /** It holds what the last write left; `ends` where its name is gone in the column after. */
  | { kind: "holds"; at: number; span: number; value: HeldValue; ends: boolean }
  | { kind: "none"; at: number; span: number };

/** What the writes of one column did to one name. */
export type WrittenCell =
  /**
   * A write of this column set it: the value it left, what the column's first write took the place of by its own word
   * (`undefined`: nothing), as the other views say it, and how many writes set it. `ended` where its name was gone in this column first, so the value is a new one and no change of `was`;
   * `gone` where the name is gone after it.
   */
  | { kind: "set"; at: number; value: HeldValue; was: HeldValue | undefined; sets: number; ended: boolean; gone: boolean }
  /** Its name is gone with its path in this column. */
  | { kind: "gone"; at: number; was: HeldValue | undefined };

/** What `writes`, all of one name in column `at` and at least one, did to it: the grid's cell, and *At a step*'s row. */
export function writtenCell(at: number, writes: readonly ValueWrite[]): WrittenCell {
  const was = writes[0]?.before;
  let value: HeldValue | undefined;
  let [sets, ended, gone] = [0, false, false];
  for (const { after } of writes) {
    if (after !== undefined) [value, sets, ended] = [after, sets + 1, ended || gone];
    gone = after === undefined;
  }
  return value === undefined ? { kind: "gone", at, was } : { kind: "set", at, value, was, sets, ended, gone };
}

/** The cells of `row` over `columns` columns, in order, each column in one of them. */
export function gridCells(row: ValueRow, columns: number): GridCell[] {
  const cells: GridCell[] = [];
  // What stood before the first column is drawn in its own column, and a parameter holds past none.
  let held = row.side === undefined ? row.start : undefined;
  let next = 0;
  const stretch = (to: number, ends: boolean) => {
    if (to <= next) return;
    const place = { at: next, span: to - next };
    cells.push(held === undefined ? { kind: "none", ...place } : { kind: "holds", ...place, value: held, ends });
  };
  // By column: where two paths ran at once (#2964), a row's writes go back and forth between their columns. The grid
  // runs a value on in column order, and what it runs on is the latest write by entry among the columns so far.
  const placed = row.writes.filter(({ column }) => column >= 0).sort((a, b) => a.column - b.column);
  let latest: ValueWrite | undefined;
  for (let i = 0; i < placed.length; ) {
    const { column, write } = placed[i]!;
    stretch(column, write.after === undefined);
    const writes: ValueWrite[] = [];
    for (; placed[i]?.column === column; i += 1) writes.push(placed[i]!.write);
    for (const one of writes) if (latest === undefined || one.entry >= latest.entry) latest = one;
    // A parameter holds inside its own column alone (#2942): no line runs on after it.
    held = row.side === undefined ? latest!.after : undefined;
    cells.push(writtenCell(column, writes));
    next = column + 1;
  }
  stretch(columns, false);
  return cells;
}

/** A stretch of a grid's columns: from column `from` to before column `to`. */
export interface Stretch {
  from: number;
  to: number;
}

/** Every column of a grid, however many it has. */
export const WHOLE: Stretch = { from: 0, to: Infinity };

/** A stretch of undrawn columns (#2868): room in a row for as many. `n` counts a row's own, so one keeps its element as it grows. */
export interface Gap {
  kind: "gap";
  n: number;
  span: number;
}

/**
 * What a row of `columns` columns draws where only those of `parts` are drawn (#2868): each of `cells`, which are in order
 * and may span columns, that reaches into one of them, whole, and the {@link Gap}s between. A value's line is one cell
 * however long, so it is drawn whole too.
 */
export function drawnCells<T extends { at: number; span?: number }>(cells: readonly T[], columns: number, parts: readonly Stretch[]): (T | Gap)[] {
  const drawn: (T | Gap)[] = [];
  let next = 0;
  let gaps = 0;
  const gap = (to: number) => {
    if (to > next) drawn.push({ kind: "gap", n: gaps++, span: to - next });
  };
  for (const cell of cells) {
    const end = cell.at + (cell.span ?? 1);
    if (!parts.some(({ from, to }) => cell.at < to && end > from)) continue;
    gap(cell.at);
    drawn.push(cell);
    next = end;
  }
  gap(columns);
  return drawn;
}

/** What a cell says on hover: its value, as much as a tip holds, and what it was. */
export function cellTip(cell: GridCell): string | undefined {
  switch (cell.kind) {
    case "none":
      return undefined;
    case "holds":
      return `Still ${tipWords(cell.value)}`;
    case "gone":
      return cell.was === undefined ? "Gone here." : `Gone here. It was ${tipWords(cell.was)}.`;
    case "set":
      return [
        tipWords(cell.value),
        ...(cell.ended ? ["One before it is gone here."] : []),
        ...(cell.was === undefined ? [] : [`It was ${tipWords(cell.was)}.`]),
        ...(cell.sets > 1 ? [`Written ${thousands(cell.sets)} times here, this one last.`] : []),
        ...(cell.gone ? ["Gone here too."] : []),
      ].join("\n");
  }
}

/** The names' column, a column of a step and a narrow one, in pixels. */
export const NAMES = 230;
const WIDE = 148;
const NARROW = 104;

/** A column's own width, by its label alone, so it never changes under a read: one of up to three characters, as a pass is named, is narrow. */
export const columnWidth = (label: string): number => (label.length <= 3 ? NARROW : WIDE);

/** What the columns of a grid are: the label of the one before the first, `undefined` where none stands there, then each. */
export interface GridTracks {
  before: string | undefined;
  columns: readonly ValueColumn[];
  /** How much wider than its label's width a column is for a chip in it ({@link widened}), by its first entry. */
  wider?: ReadonlyMap<number, number>;
}

/**
 * How wide column `at` of a grid is. A pass the adapter leaves unnamed (#2962) is narrow, as a named pass is: its head,
 * *pass 87*, fits the narrow column, and a loop is as wide whether its adapter names its passes or not.
 */
export const trackWidth = ({ columns, wider }: GridTracks, at: number): number => {
  const { label, first } = columns[at]!;
  return (label === undefined ? NARROW : columnWidth(label)) + (wider?.get(first) ?? 0);
};

/** How far each column of a grid stands from the names' column, and how wide it is. */
export function columnEdges(tracks: GridTracks): { left: number; width: number }[] {
  let next = tracks.before === undefined ? 0 : columnWidth(tracks.before);
  return tracks.columns.map((_, at) => {
    const [left, width] = [next, trackWidth(tracks, at)];
    next += width;
    return { left, width };
  });
}

/** How wide a grid is, its names' column and all. */
export function gridWidth(tracks: GridTracks): number {
  const last = columnEdges(tracks).at(-1);
  return NAMES + (last === undefined ? 0 : last.left + last.width);
}

/** The columns of a grid that stand over the pixels from `left` to `right`, counted from the names' column's end. */
export function columnsOver(tracks: GridTracks, left: number, right: number): Stretch {
  const edges = columnEdges(tracks);
  const from = edges.findIndex((edge) => edge.left + edge.width > left);
  const to = edges.findIndex((edge) => edge.left >= right);
  return { from: from < 0 ? edges.length : from, to: to < 0 ? edges.length : to };
}

/** The most the last column gives up so that a grid a few pixels too wide fits without a scrollbar. */
const GIVES = 24;

/**
 * The width of column `at` as CSS, inside the box that scrolls the grid (`100cqi`). The last one gives up the few pixels
 * the box lacks, and none where it lacks more than {@link GIVES}: nothing stands after it to move, and it has its own
 * width again once another column joins.
 */
export function drawnWidth(tracks: GridTracks, at: number): string {
  const width = trackWidth(tracks, at);
  if (at < tracks.columns.length - 1) return `${width}px`;
  const all = gridWidth(tracks);
  // What it lacks; the middle of the clamp is below 0 past GIVES, and past any lack before that.
  return `calc(${width}px - clamp(0px, (100cqi - ${all - GIVES - 1}px) * 1000, max(0px, ${all}px - 100cqi)))`;
}

/**
 * `tracks.wider` with the columns in `lacks` as much wider as a chip in each lacks to say all its words, in order, as long
 * as the grid still fits a box of `room` pixels.
 */
export function widened(tracks: GridTracks, lacks: ReadonlyMap<number, number>, room: number): ReadonlyMap<number, number> {
  let free = room - gridWidth(tracks);
  const wider = new Map(tracks.wider);
  for (const [at, lack] of [...lacks].sort(([a], [b]) => a - b)) {
    if (lack > free) continue;
    const { first } = tracks.columns[at]!;
    wider.set(first, (wider.get(first) ?? 0) + lack);
    free -= lack;
  }
  return wider;
}

/** Where a grid `room` pixels wide stands so that column `at` is in view: at its start where it is, else with the column at its right edge. */
export function scrolledTo(tracks: GridTracks, at: number, room: number): number {
  const edges = columnEdges(tracks)[at];
  return edges === undefined ? 0 : Math.max(0, NAMES + edges.left + edges.width - room);
}

/**
 * Where a grid scrolled to `left` over `was` stands once `now` is drawn, so that the columns in view stay where they are:
 * a window that slid on has lost columns at its start. It goes by the first column in view that is drawn in both, the one
 * of `now` that holds its last entry; where none is, the scroll is left as it is. It takes the columns to stand in the
 * order of their `last` as of their `first`, which two paths that ran at once break (#2964): there the kept place may be
 * off by a column, a known limit.
 */
export function scrolledOver(left: number, was: GridTracks, now: GridTracks): number {
  const begins = now.columns[0]?.first ?? Infinity;
  const [then, next] = [columnEdges(was), columnEdges(now)];
  const at = was.columns.findIndex(({ last }, n) => then[n]!.left + then[n]!.width > left && last >= begins);
  if (at < 0) return left;
  return Math.max(0, left + next[columnAt(now.columns, was.columns[at]!.last)]!.left - then[at]!.left);
}
