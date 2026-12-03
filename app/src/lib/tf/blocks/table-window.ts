import type { WindowedOptions } from "../../shell/windowed.svelte";

/** How far past the view a table draws its rows each way: `Windowed`'s own default, made explicit for the margin below. */
const OVERSCAN = 600;
/** How many rows a scroll changes at a time. */
const ROWS_A_SWAP = 3;

/**
 * A table's window over its rows (`Windowed`'s options): one height for every row, 46 px with a key column's second line.
 *
 * Its rows change three at a time (#2768). A table row is a cell per column (the yard's ten, with a glyph and step marks),
 * several times a list row's style, layout and paint, and at `Windowed`'s default margin (half the overscan) a steady
 * scroll changed seven or eight rows every 300 px: about 30 ms of a 6x frame, one frame dropped each, so the yard's 3,000
 * transfers scrolled at 50 fps. Three rows' swap fits a frame more often than not, and still changes rows every few frames,
 * not on most (PR #2479). The overscan stays, so a scroll the compositor runs ahead has as much drawn to show.
 */
export function tableWindow(twoLines: boolean): Required<Pick<WindowedOptions<unknown>, "estimate" | "from" | "overscan" | "margin">> {
  const estimate = twoLines ? 46 : 36;
  return { estimate, from: 40, overscan: OVERSCAN, margin: OVERSCAN - ROWS_A_SWAP * estimate };
}
