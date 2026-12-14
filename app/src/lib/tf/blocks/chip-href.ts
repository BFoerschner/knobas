/**
 * Where a chip leads (spec #2939, #2941, #2945): the one rule the table, the model dialog and *Step by step* draw a
 * chip's link by. A gone chip leads nowhere, nor one that names no path; any other opens its path with its view state.
 */
import type { Chip } from "../../ipc/entity";
import type { ViewState } from "../adapter-page/address";

/** The `href` of `chip`'s link, by `to` (the page's address of a path and a view state); `null` where it leads nowhere. */
export function chipHref(chip: Chip, to: (path: string, state: ViewState) => string | null): string | null {
  if (chip.gone === true || chip.path === null || chip.path === undefined) return null;
  return to(chip.path, chip.state ?? {});
}
