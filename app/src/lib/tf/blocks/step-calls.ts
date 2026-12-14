/**
 * What *Step by step* says of a step's calls and its errors and warnings (spec #2939, #2945; CONTEXT.md *Step by
 * step*): the block's own data, nothing asked. A column's `called` are its *It called* chips; its `lines` stand under
 * its row, the first on the folded row, all of them open. A step with an `err` line is drawn in that tone, its row and
 * its bar. *Only problems* keeps the rows whose column has an `err` or `warn` tone or a line, a loop where one of its
 * passes has.
 */
import type { Tone, ValueColumn } from "../../ipc/entity";
import type { StepRow } from "./step-by-step";

/** The tone a step's row and bar are drawn in: `err` where a line of it is, else its own. */
export const rowTone = (column: ValueColumn): Tone => (column.lines?.some(({ tone }) => tone === "err") ? "err" : column.tone);

/** Whether a column is a problem: its tone is `err` or `warn`, or it has a line. */
export const problem = (column: ValueColumn): boolean => column.tone === "err" || column.tone === "warn" || (column.lines?.length ?? 0) > 0;

/** Whether *Only problems* keeps a step's row: it is a problem, or it is a loop one of whose passes is. */
export const problemStep = (column: ValueColumn): boolean => problem(column) || (column.passes ?? []).some(problem);

/** The rows *Only problems* keeps where `only`: a problem step, and a loop where it or one of its passes is one. */
export function problemRows(rows: readonly StepRow[], only: boolean): StepRow[] {
  if (!only) return [...rows];
  return rows.filter(({ column }) => problemStep(column));
}
