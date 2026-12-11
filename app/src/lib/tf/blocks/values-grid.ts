/**
 * The grid of a *values by step* block (#2862): what each cell of a row draws, how wide its columns are, and where a
 * read leaves its sideways scroll. The widths are numbers here, never measured, so a column that joins moves none of
 * those drawn and a landing reads no layout it doesn't need.
 */
import type { HeldValue, ValueColumn } from "../../ipc/entity";
import { valueWords, type ValueRow } from "./values-by-step";

/** A cell of a row, from column `at`. A value that holds and an empty stretch are one cell over `span` columns. */
export type GridCell =
  /** A write of this column set it: the value it left, what it was before (`undefined`: nothing), how many writes set it. */
  | { kind: "set"; at: number; value: HeldValue; was: HeldValue | undefined; sets: number; gone: boolean }
  /** It holds what the last write left; `ends` where its name is gone in the column after. */
  | { kind: "holds"; at: number; span: number; value: HeldValue; ends: boolean }
  /** Its name is gone with its path in this column. */
  | { kind: "gone"; at: number; was: HeldValue | undefined }
  | { kind: "none"; at: number; span: number };

/** The cells of `row` over `columns` columns, in order, each column in one of them. */
export function gridCells(row: ValueRow, columns: number): GridCell[] {
  const cells: GridCell[] = [];
  let held = row.start;
  let next = 0;
  const stretch = (to: number, ends: boolean) => {
    if (to <= next) return;
    const place = { at: next, span: to - next };
    cells.push(held === undefined ? { kind: "none", ...place } : { kind: "holds", ...place, value: held, ends });
  };
  const placed = row.writes.filter(({ column }) => column >= 0);
  for (let i = 0; i < placed.length; ) {
    const { column, write } = placed[i]!;
    const here: (HeldValue | undefined)[] = [];
    for (; placed[i]?.column === column; i += 1) here.push(placed[i]!.write.after);
    const sets = here.filter((value) => value !== undefined);
    const value = sets.at(-1);
    const was = held ?? write.before;
    stretch(column, value === undefined);
    held = here.at(-1);
    cells.push(value === undefined ? { kind: "gone", at: column, was } : { kind: "set", at: column, value, was, sets: sets.length, gone: held === undefined });
    next = column + 1;
  }
  stretch(columns, false);
  return cells;
}

/** What a cell says on hover: its value whole, and what it was. */
export function cellTip(cell: GridCell): string | undefined {
  switch (cell.kind) {
    case "none":
      return undefined;
    case "holds":
      return `Still ${valueWords(cell.value)}`;
    case "gone":
      return cell.was === undefined ? "Gone here." : `Gone here. It was ${valueWords(cell.was)}.`;
    case "set":
      return [
        valueWords(cell.value),
        ...(cell.value.type === "text" && cell.value.cut === true ? ["The source cut it."] : []),
        ...(cell.was === undefined ? [] : [`It was ${valueWords(cell.was)}.`]),
        ...(cell.sets > 1 ? [`Written ${cell.sets} times here, this one last.`] : []),
        ...(cell.gone ? ["Gone here too."] : []),
      ].join("\n");
  }
}

/** The names' column, a column of a step and a narrow one, in pixels. */
export const NAMES = 230;
const WIDE = 148;
const NARROW = 104;

/** A column's width, by its label alone, so it never changes under a read: one of up to three characters, as a pass is named, is narrow. */
export const columnWidth = (label: string): number => (label.length <= 3 ? NARROW : WIDE);

/** What the columns of a grid are: whether one stands before the first, then each of them. */
export interface GridTracks {
  before: boolean;
  columns: readonly ValueColumn[];
}

/** How far column `at` of `tracks` stands from the names' column, and how wide it is. */
export function columnEdges({ before, columns }: GridTracks, at: number): { left: number; width: number } {
  const left = columns.slice(0, at).reduce((sum, { label }) => sum + columnWidth(label), before ? WIDE : 0);
  return { left, width: columnWidth(columns[at]!.label) };
}

/** Where a grid `room` pixels wide stands so that column `at` is in view: at its start where it is, else with the column at its right edge. */
export function scrolledTo(tracks: GridTracks, at: number, room: number): number {
  if (at < 0) return 0;
  const { left, width } = columnEdges(tracks, at);
  return Math.max(0, NAMES + left + width - room);
}

/**
 * Where a grid scrolled to `left` over `was` stands once `now` is drawn, so that the columns in view stay where they are:
 * a window that slid on has lost columns at its start. A column is the same where it covers the same last entry; where
 * the one at the left edge is gone, the scroll is left as it is.
 */
export function scrolledOver(left: number, was: GridTracks, now: GridTracks): number {
  let at = was.columns.findIndex((_, n) => {
    const edges = columnEdges(was, n);
    return edges.left + edges.width > left;
  });
  if (at < 0) at = was.columns.length - 1;
  const entry = was.columns[at]?.last;
  const stays = entry === undefined ? -1 : now.columns.findIndex((column) => column.first <= entry && entry <= column.last);
  return stays < 0 ? left : Math.max(0, left + columnEdges(now, stays).left - columnEdges(was, at).left);
}
