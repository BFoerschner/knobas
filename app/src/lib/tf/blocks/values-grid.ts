/**
 * The grid of a *values by step* block (#2862): what each cell of a row draws, how wide its columns are, and where a
 * read leaves its sideways scroll. The widths are numbers here, never measured, so a column that joins moves none of
 * those drawn and a landing reads no layout it doesn't need.
 */
import type { HeldValue, ValueColumn } from "../../ipc/entity";
import { columnAt, valueWords, type ValueRow } from "./values-by-step";

/** A cell of a row, from column `at`. A value that holds and an empty stretch are one cell over `span` columns. */
export type GridCell =
  /**
   * A write of this column set it: the value it left, what stood before the column (`undefined`: nothing), and how many
   * writes set it. `ended` where its name was gone in this column first, so the value is a new one and no change of `was`;
   * `gone` where the name is gone after it.
   */
  | { kind: "set"; at: number; value: HeldValue; was: HeldValue | undefined; sets: number; ended: boolean; gone: boolean }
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
    const was = held ?? write.before;
    stretch(column, write.after === undefined);
    let value: HeldValue | undefined;
    let [sets, ended, gone] = [0, false, false];
    for (; placed[i]?.column === column; i += 1) {
      held = placed[i]!.write.after;
      if (held !== undefined) [value, sets, ended] = [held, sets + 1, ended || gone];
      gone = held === undefined;
    }
    cells.push(value === undefined ? { kind: "gone", at: column, was } : { kind: "set", at: column, value, was, sets, ended, gone });
    next = column + 1;
  }
  stretch(columns, false);
  return cells;
}

/** What a cell says on hover: its value, as much as a tip holds, and what it was. */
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
        ...(cell.ended ? ["One before it is gone here."] : []),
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

/** What the columns of a grid are: the label of the one before the first, `undefined` where none stands there, then each. */
export interface GridTracks {
  before: string | undefined;
  columns: readonly ValueColumn[];
}

/** How far each column of a grid stands from the names' column, and how wide it is. */
export function columnEdges({ before, columns }: GridTracks): { left: number; width: number }[] {
  let next = before === undefined ? 0 : columnWidth(before);
  return columns.map(({ label }) => {
    const [left, width] = [next, columnWidth(label)];
    next += width;
    return { left, width };
  });
}

/** Where a grid `room` pixels wide stands so that column `at` is in view: at its start where it is, else with the column at its right edge. */
export function scrolledTo(tracks: GridTracks, at: number, room: number): number {
  const edges = columnEdges(tracks)[at];
  return edges === undefined ? 0 : Math.max(0, NAMES + edges.left + edges.width - room);
}

/**
 * Where a grid scrolled to `left` over `was` stands once `now` is drawn, so that the columns in view stay where they are:
 * a window that slid on has lost columns at its start. It goes by the first column in view that is drawn in both, the one
 * of `now` that holds its last entry; where none is, the scroll is left as it is.
 */
export function scrolledOver(left: number, was: GridTracks, now: GridTracks): number {
  const begins = now.columns[0]?.first ?? Infinity;
  const [then, next] = [columnEdges(was), columnEdges(now)];
  const at = was.columns.findIndex(({ last }, n) => then[n]!.left + then[n]!.width > left && last >= begins);
  if (at < 0) return left;
  return Math.max(0, left + next[columnAt(now.columns, was.columns[at]!.last)]!.left - then[at]!.left);
}
