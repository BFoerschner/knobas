/**
 * The picture as a dialog (spec #2939, #2949): a picture block with `dialog` is drawn only in a dialog, opened by its
 * button in the page head or `M`. The ring stands on the marks of the step the address is on, a press or `J` and `K`
 * pick a mark, and *Go to this step* or `Enter` opens the picked one, keeping the tab and every other key.
 */
import type { PictureMark } from "../../ipc/entity";
import type { ViewState } from "../adapter-page/address";

/**
 * Whether the ring stands on `mark` at an address of view state `state`: the mark opens something, and every key it
 * names holds its value there. A pass's value, `9/27`, holds the value of its loop's entry, `9`, so a loop's mark keeps
 * its ring while one of its passes is open. knobas compares; the adapter sends nothing for it.
 */
export function rings(mark: PictureMark, state: ViewState): boolean {
  const named = Object.entries(mark.state ?? {});
  return named.length > 0 && named.every(([key, values]) => holds(state[key] ?? [], values));
}

/** Whether `held`, an address's values of a key, are `values`, each one or a pass under it. */
function holds(held: readonly string[], values: readonly string[]): boolean {
  return held.length === values.length && values.every((value, n) => held[n] === value || held[n]!.startsWith(`${value}/`));
}

/** The mark `J` (`by` 1) or `K` (-1) picks after mark `from` of `count`, in the order the adapter sent them, stopping at the ends; with none picked, the first or the last. */
export function walkMarks(from: number | null, by: 1 | -1, count: number): number | null {
  if (count === 0) return null;
  if (from === null) return by === 1 ? 0 : count - 1;
  return Math.min(count - 1, Math.max(0, from + by));
}

/** The view state *Go to this step* opens: `mark`'s keys set over `state`, the tab and every other key kept. */
export function goTo(state: ViewState, mark: PictureMark): ViewState {
  return { ...state, ...mark.state };
}
