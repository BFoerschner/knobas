/**
 * **The model dialog's drawing** (#2981): where the picture stands in the dialog's room and how large, and where the
 * card stands beside a mark. Pure, so the dialog (`TfModelDialog.svelte`) only measures and draws.
 *
 * - **Whole** ({@link whole}): as large as the room allows less its edge, centred. A vector grows up to twice its own
 *   size, so its words stay in proportion to the page's; a PNG, JPEG or GIF stands at its own size at most.
 * - **Opening** ({@link opening}): whole where that is readable, at least {@link READABLE} of its size. A larger one
 *   opens at its own size, the reader's step in the middle.
 * - **Held** ({@link held}): on each side, a drawing smaller than the room is centred, and a larger one moves only until
 *   its edge meets the room's, so it never leaves an empty room behind.
 * - **Zoom** ({@link zoomedAt}) keeps the drawing's point under the pointer where it is, from half the whole drawing's
 *   size (or half its own, if that is smaller) up to four times its own.
 */

export interface Size {
  width: number;
  height: number;
}
/** A box, in the drawing's pixels or the room's. */
export interface Box extends Size {
  x: number;
  y: number;
}
/** How the drawing stands in the room: drawn at `zoom` times its own size, its top left corner at `x`, `y`. */
export interface View {
  zoom: number;
  x: number;
  y: number;
}

/** The room kept free around the drawing, in pixels. */
export const EDGE = 24;
/** The least share of its own size a drawing is opened at whole; smaller, its words can't be read. */
export const READABLE = 0.5;
/** How much larger than its own size a vector is drawn whole, at most. */
const GROWS = 2;
/** How much larger than its own size any drawing is zoomed in, at most. */
const MOST = 4;
/** The room between a mark and its card, and between the card and the room's edge. */
const GAP = 8;

/** The zoom that shows the drawing whole: as large as the room less its edge allows, up to its cap. */
function fitting(room: Size, size: Size, grows: boolean): number {
  return Math.max(0, Math.min((room.width - 2 * EDGE) / size.width, (room.height - 2 * EDGE) / size.height, grows ? GROWS : 1));
}

/** One side of {@link held}: `at`, the drawing's start on it, for a drawing `drawn` long in a room `room` long. */
function side(at: number, drawn: number, room: number): number {
  if (drawn <= room - 2 * EDGE) return (room - drawn) / 2;
  return Math.min(EDGE, Math.max(room - EDGE - drawn, at));
}

/** `view` kept in the room: centred on a side where the drawing is smaller, else no further than its edge. */
export function held(view: View, room: Size, size: Size): View {
  return { zoom: view.zoom, x: side(view.x, size.width * view.zoom, room.width), y: side(view.y, size.height * view.zoom, room.height) };
}

/** The drawing whole and centred: `0` and the button. */
export function whole(room: Size, size: Size, grows: boolean): View {
  return held({ zoom: fitting(room, size, grows), x: 0, y: 0 }, room, size);
}

/** `view` with the drawing's point `[x, y]` in the middle of the room, at the zoom it has. */
function centredOn(view: View, x: number, y: number, room: Size, size: Size): View {
  return held({ zoom: view.zoom, x: room.width / 2 - x * view.zoom, y: room.height / 2 - y * view.zoom }, room, size);
}

/** How the dialog opens: whole if it can be read so, else at its own size on `on`, the reader's step, or its middle. */
export function opening(room: Size, size: Size, grows: boolean, on: Box | null): View {
  const all = whole(room, size, grows);
  if (all.zoom >= READABLE) return all;
  const at = on ?? { x: 0, y: 0, width: size.width, height: size.height };
  return centredOn({ zoom: 1, x: 0, y: 0 }, at.x + at.width / 2, at.y + at.height / 2, room, size);
}

/** `view` zoomed `by` times at `at`, a point in the room, which keeps the drawing's point under it. */
export function zoomedAt(view: View, by: number, at: { x: number; y: number }, room: Size, size: Size, grows: boolean): View {
  const fit = fitting(room, size, grows);
  const zoom = Math.min(MOST, Math.max(Math.min(fit, 1) / 2, view.zoom * by));
  const [x, y] = [(at.x - view.x) / view.zoom, (at.y - view.y) / view.zoom];
  return held({ zoom, x: at.x - x * zoom, y: at.y - y * zoom }, room, size);
}

/** `view` moved `dx`, `dy` in the room: a drag. */
export function movedBy(view: View, dx: number, dy: number, room: Size, size: Size): View {
  return held({ zoom: view.zoom, x: view.x + dx, y: view.y + dy }, room, size);
}

/** `box`, in the drawing's pixels, as it stands in the room at `view`. */
export function onRoom(view: View, box: Box): Box {
  return { x: view.x + box.x * view.zoom, y: view.y + box.y * view.zoom, width: box.width * view.zoom, height: box.height * view.zoom };
}

/** `view` with `box`, a mark in the drawing's pixels, in sight: left as it is where it is, else in the middle. */
export function shownOn(view: View, box: Box, room: Size, size: Size): View {
  const on = onRoom(view, box);
  const inside = on.x >= EDGE && on.y >= EDGE && on.x + on.width <= room.width - EDGE && on.y + on.height <= room.height - EDGE;
  return inside ? view : centredOn(view, box.x + box.width / 2, box.y + box.height / 2, room, size);
}

/**
 * Where a card of size `card` stands beside `mark`, both in the room's pixels: right of it, else left, else under, else
 * over it. Where none has room, right of it. Always inside the room, also beside a mark the drawing moved out of it.
 */
export function cardAt(mark: Box, card: Size, room: Size): { x: number; y: number } {
  const clamp = (at: number, long: number, of: number) => Math.max(GAP, Math.min(of - GAP - long, at));
  const inRoom = (x: number, y: number) => ({ x: clamp(x, card.width, room.width), y: clamp(y, card.height, room.height) });
  const right = mark.x + mark.width + GAP;
  if (right + card.width <= room.width - GAP) return inRoom(right, mark.y);
  const left = mark.x - GAP - card.width;
  if (left >= GAP) return inRoom(left, mark.y);
  const under = mark.y + mark.height + GAP;
  if (under + card.height <= room.height - GAP) return inRoom(mark.x, under);
  const over = mark.y - GAP - card.height;
  if (over >= GAP) return inRoom(mark.x, over);
  return inRoom(right, mark.y);
}
