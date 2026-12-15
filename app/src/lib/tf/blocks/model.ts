/**
 * The picture as a dialog (spec #2939, #2949): a picture block with `dialog` is drawn only in a dialog, opened by its
 * button in the page head or `M`. The ring stands on the marks of the step the address is on until a press or `J` and `K`
 * pick a mark and it moves there, and *Go to this step* or `Enter` opens the picked one, keeping the tab and every other key.
 */
import type { PictureMark } from "../../ipc/entity";
import type { ViewState } from "../adapter-page/address";

/**
 * The marks of `marks` the ring stands on at an address of view state `state`: each that opens something and whose every
 * key holds the address's value. Where no mark's keys equal the address's, a pass's value, `9/27`, holds the value of its
 * loop's entry, `9`, so a loop's marks keep the ring while one of its passes is open. Equal first: a key whose values
 * hold a slash for another reason (`src/lib`) rings its own mark, never the one of `src` beside it. knobas compares; the
 * adapter sends nothing for it.
 */
export function ringed<T extends Opens>(marks: readonly T[], state: ViewState): Set<T> {
  const by = (holds: (held: string, value: string) => boolean) => new Set(marks.filter((mark) => rings(mark, state, holds)));
  const equal = by((held, value) => held === value);
  return equal.size > 0 ? equal : by((held, value) => held === value || held.startsWith(`${value}/`));
}

/**
 * The marks the ring stands on once the reader picked `mark` (a press, `J` or `K`): it moves with the pick, onto every
 * mark of the step `mark` names (a loop's three while one is picked), or onto `mark` alone where it names none.
 */
export function ringedPick<T extends Opens>(marks: readonly T[], mark: T): Set<T> {
  return Object.keys(mark.state ?? {}).length > 0 ? ringed(marks, mark.state!) : new Set([mark]);
}

/** What the ring is reckoned of: a mark, or a step or a pass of a *Steps* bar (#2976), each by the view state it opens. */
type Opens = { state?: Record<string, string[]> | undefined };

/** Whether `mark` opens something and every key it names holds its values at `state`, each by `holds`. */
function rings(mark: Opens, state: ViewState, holds: (held: string, value: string) => boolean): boolean {
  const named = Object.entries(mark.state ?? {});
  return named.length > 0 && named.every(([key, values]) => (state[key] ?? []).length === values.length && values.every((value, n) => holds(state[key]![n]!, value)));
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
