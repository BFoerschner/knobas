/**
 * The part of a longer whole a block shows (spec #2857, #2861; CONTEXT.md *window*), as every block says it: *entries 27
 * to 526 of 527*. Both ends are places in the whole, from 0, as the adapter hands them.
 */
import type { ViewWindow } from "../../ipc/entity";

/** `part` in words, to stand inside a block's own line. */
export function windowWords({ first, last, total }: ViewWindow): string {
  const said = (n: number) => n.toLocaleString("en-US");
  return `entries ${said(first)} to ${said(last)} of ${said(total)}`;
}
