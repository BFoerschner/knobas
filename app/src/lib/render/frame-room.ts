/**
 * A viewer's box and the room it stands in (#3005): one rule for a renderer's page, the folder renderer's drawing, the
 * XML view and the two explorers. {@link fitRoom} gives a box the room from its top to the bottom edge of the pane that
 * scrolls it, as `--tf-room`, and keeps it current, so the box's foot is in the window at rest whatever stands above it.
 *
 * A renderer's page in its sandboxed frame takes all of it (2026-11-17, Björn: "When I have an application render an
 * html for code folders I can't scroll it even though it's longer than the page"). The frame scrolls inside itself:
 * with no script in it, the page's height can't be read, so it can't be sized to its content. Its header (*Run again*,
 * *Stop*) and both of its scrollbars are in the window, and a wheel runs on into the pane only once the page is at its
 * end.
 *
 * A wheel over the frame goes to the frame's document, which the app can't hear, so ⌘ or Ctrl and the wheel never
 * reached the window's zoom there. {@link zoomThrough} takes the pointer off the frame while ⌘ or Ctrl is held, so the
 * wheel lands on the app and zooms it, as it does over the rest of the window.
 */

/** The least room a viewer has, where the pane is short or the box starts low: the pane scrolls then. */
export const ROOM_FLOOR = 360;
/** What is left between the box and the pane's bottom edge: the card's own edge and the page's margin under it. */
export const ROOM_GAP = 14;

/** The nearest box that scrolls up and down, `null` for the page itself. */
function paneOf(node: HTMLElement): HTMLElement | null {
  for (let at = node.parentElement; at !== null; at = at.parentElement) {
    const y = getComputedStyle(at).overflowY;
    if (y === "auto" || y === "scroll") return at;
  }
  return null;
}

/**
 * The room from `node`'s top, with its pane scrolled to the top, to the pane's bottom edge less {@link ROOM_GAP}; at
 * least {@link ROOM_FLOOR}. Where the pane stands now does not count, so a return to a scrolled page gives the same. A pane as tall
 * as what it holds up to a `max-height` (Settings' *Try it on*) gives the room up to that, or the box would be measured
 * by itself.
 */
export function roomIn(node: HTMLElement, pane: HTMLElement | null): number {
  const top = node.getBoundingClientRect().top;
  if (pane === null) return Math.max(ROOM_FLOOR, Math.floor(document.documentElement.clientHeight - (top + window.scrollY) - ROOM_GAP));
  const most = Number.parseFloat(getComputedStyle(pane).maxHeight);
  const tall = Number.isFinite(most) ? Math.max(pane.clientHeight, most) : pane.clientHeight;
  return Math.max(ROOM_FLOOR, Math.floor(pane.getBoundingClientRect().top + tall - (top + pane.scrollTop) - ROOM_GAP));
}

/**
 * An attachment: sets `--tf-room` on `node`, its room in the pane ({@link roomIn}), before its first frame, and again
 * when the pane's size changes or anything above the box grows, shrinks, comes or goes: a head drawn from the mirror and
 * then from the source, a banner, the viewer's own header. An observer answers before the frame is drawn, so the box's
 * foot never stands wrong in one. A scroll asks for nothing.
 *
 * What is above the box is every block before it and before each of its parents, up to the pane. One drawn without a box
 * of its own (`display: contents`, an adapter page's blocks) has no size to watch, so what it holds is watched instead.
 * `onroom` is told each room that differs from the last.
 */
export function fitRoom(onroom?: (room: number) => void) {
  return (node: HTMLElement) => {
    const pane = paneOf(node);
    let set: number | null = null;
    const fit = () => {
      // A page kept hidden is not laid out: its box keeps the room it had, and is measured as what stands above it
      // comes back.
      if (set !== null && node.getClientRects().length === 0) return;
      const room = roomIn(node, pane);
      if (room === set) return;
      set = room;
      node.style.setProperty("--tf-room", `${room}px`);
      onroom?.(room);
    };
    fit();
    if (typeof ResizeObserver === "undefined") return;

    const sizes = new ResizeObserver(fit);
    const lists = new MutationObserver(() => {
      watch();
      fit();
    });
    const above = (el: Element) => {
      if (getComputedStyle(el).display !== "contents") return sizes.observe(el);
      lists.observe(el, { childList: true });
      for (const child of el.children) above(child);
    };
    const watch = () => {
      sizes.disconnect();
      lists.disconnect();
      sizes.observe(pane ?? document.documentElement);
      for (let at: HTMLElement = node; at !== pane && at.parentElement !== null; at = at.parentElement) {
        lists.observe(at.parentElement, { childList: true });
        for (let before = at.previousElementSibling; before !== null; before = before.previousElementSibling) above(before);
      }
    };
    watch();
    return () => {
      sizes.disconnect();
      lists.disconnect();
    };
  };
}

/** The class that takes the pointer off a frame while ⌘ or Ctrl is held. */
export const ZOOM_THROUGH = "tf-zoomthrough";

/**
 * An attachment on a frame: while ⌘ or Ctrl is held, the frame takes no pointer (`ZOOM_THROUGH`), so ⌘ or Ctrl and
 * the wheel over it zoom the window. Read from every key and wheel the app hears; a blur lets go. Where focus is in the
 * page (after a press in it, so its keys scroll it), the app hears no key and no pointer over the frame (a frame of
 * another origin tells its parent nothing, measured in Chrome): a press anywhere outside the page gives the keys and
 * the zoom back to the app.
 */
export function zoomThrough(frame: HTMLElement) {
  let on = false;
  const hold = (now: boolean) => {
    if (now === on) return;
    on = now;
    frame.classList.toggle(ZOOM_THROUGH, now);
  };
  const read = (event: KeyboardEvent | MouseEvent) => hold(event.metaKey || event.ctrlKey);
  const off = () => hold(false);
  window.addEventListener("keydown", read, true);
  window.addEventListener("keyup", read, true);
  window.addEventListener("wheel", read, { capture: true, passive: true });
  window.addEventListener("blur", off);
  return () => {
    window.removeEventListener("keydown", read, true);
    window.removeEventListener("keyup", read, true);
    window.removeEventListener("wheel", read, true);
    window.removeEventListener("blur", off);
    frame.classList.remove(ZOOM_THROUGH);
  };
}
