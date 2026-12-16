/**
 * Pure rules for a form block's searchable `choice` field (#3018): when a list is long enough to narrow instead of a
 * plain `<select>`, how typed words match anywhere in an option's label, how the active row holds its place across a
 * watch read, and how leaving the box takes only an option.
 */
import type { ChoiceOption } from "../../ipc/entity";
import { matcherOf } from "../filter/filter";

/** The fewest options a form's `choice` field draws as a narrowed box rather than a `<select>` (#3018; same threshold as `ValuePicker`). */
export const CHOICE_SEARCH_FROM = 9;

/** Which option is highlighted: its `value` so a watch read keeps the reader's place, and a `fallback` index if it vanishes. */
export interface ActiveChoice {
  readonly value: string | null;
  readonly fallback: number;
}

/** Whether a `choice` field's options are many enough to draw as a narrowed box instead of a `<select>` (#3018). */
export function isSearchableChoice(options: readonly ChoiceOption[]): boolean {
  return options.length >= CHOICE_SEARCH_FROM;
}

/** The shown label of `value` in `options`, or `value` itself when none matches. */
export function choiceLabel(options: readonly ChoiceOption[], value: string): string {
  return options.find((option) => option.value === value)?.label ?? value;
}

/**
 * The options whose label holds every word typed, in any order, ignoring case, keeping the adapter's own order (#3018).
 * While `typed` is false (the list just opened on focus before the reader typed), every option is shown.
 */
export function filterChoiceOptions(options: readonly ChoiceOption[], text: string, typed: boolean): readonly ChoiceOption[] {
  if (!typed || text.trim() === "") return options;
  const holds = matcherOf(text);
  return options.filter((option) => holds(option.label));
}

/**
 * Which index in `shown` is active (#3018): `active.value` if it is still in `shown` (so a read that lands while the
 * list is open keeps the reader's place even when options shift), else `active.fallback` clamped into `shown`, or `-1`
 * when `shown` is empty.
 */
export function resolveActiveIndex(shown: readonly ChoiceOption[], active: ActiveChoice): number {
  if (shown.length === 0) return -1;
  if (active.value !== null) {
    const at = shown.findIndex((option) => option.value === active.value);
    if (at !== -1) return at;
  }
  return Math.min(Math.max(active.fallback, 0), shown.length - 1);
}

/**
 * Step the active option by `delta` (`1` for ↓, `-1` for ↑), clamped to `shown`; returns `-1` when `shown` is empty.
 */
export function stepActiveIndex(shown: readonly ChoiceOption[], currentIndex: number, delta: 1 | -1): number {
  if (shown.length === 0) return -1;
  if (currentIndex < 0) return delta > 0 ? 0 : shown.length - 1;
  return Math.min(Math.max(currentIndex + delta, 0), shown.length - 1);
}

/**
 * What leaving the box takes when the reader typed and blurred without pressing `Enter` (#3018): the unique option
 * whose trimmed label matches `text` ignoring case, or `null` otherwise (leaving the field's value as it was).
 * Never commits while `typed` is false or `text` is blank.
 */
export function exactChoiceOnBlur(options: readonly ChoiceOption[], text: string, typed: boolean): ChoiceOption | null {
  if (!typed) return null;
  const needle = text.trim().toLowerCase();
  if (needle === "") return null;
  let match: ChoiceOption | null = null;
  for (const option of options) {
    if (option.label.trim().toLowerCase() !== needle) continue;
    if (match !== null) return null;
    match = option;
  }
  return match;
}
