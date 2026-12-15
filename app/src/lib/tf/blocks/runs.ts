/**
 * Which column of a *values by step* block holds an entry (#2964; CONTEXT.md *values by step*). A column's entries may be
 * several **runs**, where the item ran two paths at once: one path's step holds entries 4, 8, 12 and 13, the other's 6,
 * 7, 9 and 10. A column without `runs` is one run, `first` to `last`. The runs of a block's columns stand apart, and so
 * do those of a loop's passes (battery clause 44), so at most one column holds an entry.
 */
import type { ValueColumn, ValueRun } from "../../ipc/entity";

/** `column`'s runs, in order: its `runs`, or one from its `first` to its `last`. */
export const runsOf = (column: ValueColumn): readonly ValueRun[] =>
  column.runs !== undefined && column.runs.length > 0 ? column.runs : [{ first: column.first, last: column.last }];

/** Whether one of `column`'s runs holds `entry`. */
export function holds(column: ValueColumn, entry: number): boolean {
  if (column.runs === undefined || column.runs.length === 0) return column.first <= entry && entry <= column.last;
  return column.runs.some(({ first, last }) => first <= entry && entry <= last);
}

/** Every run of a list of columns, sorted by where it begins, each with its column's place. */
type RunIndex = readonly { first: number; last: number; at: number }[];

/** Each list's runs, sorted once: a block's columns are new with every read, and asked for each of its writes. */
const indexed = new WeakMap<readonly ValueColumn[], RunIndex>();

function indexOf(columns: readonly ValueColumn[]): RunIndex {
  let index = indexed.get(columns);
  if (index === undefined) {
    index = columns.flatMap((column, at) => runsOf(column).map(({ first, last }) => ({ first, last, at }))).sort((a, b) => a.first - b.first);
    indexed.set(columns, index);
  }
  return index;
}

/** The place among `columns` of the one whose runs hold `entry`, `-1` for none. */
export function heldBy(columns: readonly ValueColumn[], entry: number): number {
  const index = indexOf(columns);
  let [low, high] = [0, index.length - 1];
  while (low <= high) {
    const mid = (low + high) >> 1;
    const run = index[mid]!;
    if (entry < run.first) high = mid - 1;
    else if (entry > run.last) low = mid + 1;
    else return run.at;
  }
  return -1;
}

/**
 * `column` cut to the entries `first` to `last`: its runs inside them, each cut to them, and its own `first` and `last`
 * those of what is left. `null` where none of its entries lie there.
 */
export function cutTo(column: ValueColumn, first: number, last: number): ValueColumn | null {
  if (first > last) return null;
  const runs = runsOf(column).flatMap((run) => (run.last < first || run.first > last ? [] : [{ first: Math.max(first, run.first), last: Math.min(last, run.last) }]));
  if (runs.length === 0) return null;
  const { runs: _runs, ...rest } = column;
  const cut = { ...rest, first: runs[0]!.first, last: runs.at(-1)!.last };
  return runs.length > 1 ? { ...cut, runs } : cut;
}
