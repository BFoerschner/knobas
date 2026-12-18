/**
 * The explorers' pane (ux31, section 4; shared by the API explorer, the XML view and the schema explorer): how many
 * columns the file view's width holds. How tall the pane is, is its room
 * (`render/frame-room.ts`).
 */

/** From this width of the file view a request column stands beside the reference. */
export const THREE_FROM = 1480;
/** From this width the answer has a column of its own. */
export const FOUR_FROM = 2500;

/** The columns a file view `width` px wide holds: rail and page; then the request; then the answer. */
export function columnsFor(width: number): 2 | 3 | 4 {
  return width >= FOUR_FROM ? 4 : width >= THREE_FROM ? 3 : 2;
}

/**
 * The columns a width read or observed holds, or `null` where the file view has no width: a page kept hidden while
 * another is shown is not laid out and reports 0 px. Its columns stand as they were, so on its return they are drawn
 * in the first frame; taken as two, the side column came back a frame late and moved the XML view's *Levels* 798 px
 * at 2,560 px (`moves`, 2026-11-24).
 */
export function columnsSeen(width: number): 2 | 3 | 4 | null {
  return width > 0 ? columnsFor(width) : null;
}

/** An attachment on the pane: says the columns its file view's width holds, before the first frame and as it changes. */
export function columns(say: (cols: 2 | 3 | 4) => void) {
  return (el: HTMLElement) => {
    const view = el.closest<HTMLElement>(".tf-fileview") ?? el;
    const read = (width: number) => {
      const cols = columnsSeen(width);
      if (cols !== null) say(cols);
    };
    // Read at once: an observer answers a frame late.
    read(view.getBoundingClientRect().width);
    if (typeof ResizeObserver === "undefined") return;
    const seen = new ResizeObserver((entries) => read(entries[0]?.contentRect.width ?? 0));
    seen.observe(view);
    return () => seen.disconnect();
  };
}
