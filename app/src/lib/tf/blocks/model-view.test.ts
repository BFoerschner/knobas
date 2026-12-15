/**
 * The model dialog's drawing (#2981): drawn whole and centred, a small one up to twice its size, a large one at a
 * readable size on the reader's step; zoomed at a point, moved, a mark brought into view, and the card beside a mark.
 * Each expected number is worked by hand from the dialog's room of 1,800 × 1,500 px less its 24 px edge.
 */
import { expect, test } from "vitest";

import { cardAt, movedBy, onRoom, opening, shownOn, whole, zoomedAt } from "./model-view";

const room = { width: 1800, height: 1500 };

test("a drawing of 400 × 500 is drawn whole at twice its size, the most it grows, and centred", () => {
  // Room for 1,752 × 1,452: 4.38 times its width, 2.9 times its height, so the cap of 2 holds.
  expect(whole(room, { width: 400, height: 500 }, true)).toEqual({ zoom: 2, x: 500, y: 250 });
});

test("a picture that is no vector stands at its own size at most", () => {
  expect(whole(room, { width: 400, height: 500 }, false)).toEqual({ zoom: 1, x: 700, y: 500 });
});

test("a drawing larger than the room is drawn whole at the share of it that fits, its width here", () => {
  // 1,752 / 1,500 = 1.168 and 1,452 / 1,200 = 1.21: its width meets the room first.
  const view = whole(room, { width: 1500, height: 1200 }, true);
  expect(view.zoom).toBeCloseTo(1.168, 3);
  expect(view.x).toBeCloseTo(24, 6);
  expect(view.y).toBeCloseTo((1500 - 1200 * 1.168) / 2, 6);
});

test("a drawing of 4,000 × 3,000 opens at its own size with the reader's step in the middle", () => {
  // Whole it would be 0.438 of its size: too small to read, so it opens at 1, the step's box centred.
  const step = { x: 3000, y: 2000, width: 200, height: 100 };
  expect(opening(room, { width: 4000, height: 3000 }, true, step)).toEqual({ zoom: 1, x: 900 - 3100, y: 750 - 2050 });
});

test("opening at a readable size with no step open, it stands in the middle of the drawing", () => {
  expect(opening(room, { width: 4000, height: 3000 }, true, null)).toEqual({ zoom: 1, x: 900 - 2000, y: 750 - 1500 });
});

test("a step at the drawing's edge stops where the drawing ends, so nothing beyond it is drawn", () => {
  const corner = { x: 0, y: 0, width: 100, height: 100 };
  expect(opening(room, { width: 4000, height: 3000 }, true, corner)).toEqual({ zoom: 1, x: 24, y: 24 });
});

test("a drawing that is readable whole opens whole, the step left where it is", () => {
  expect(opening(room, { width: 400, height: 500 }, true, { x: 0, y: 0, width: 10, height: 10 })).toEqual({ zoom: 2, x: 500, y: 250 });
});

test("zooming at a point keeps what is under it there", () => {
  const size = { width: 4000, height: 3000 };
  const from = { zoom: 1, x: -1000, y: -500 };
  const at = { x: 600, y: 400 };
  const to = zoomedAt(from, 1.5, at, room, size, true);
  expect(to.zoom).toBe(1.5);
  // The drawing's point under the pointer, (1,600, 900), is still under it.
  expect((at.x - to.x) / to.zoom).toBeCloseTo(1600, 6);
  expect((at.y - to.y) / to.zoom).toBeCloseTo(900, 6);
});

test("zooming out stops at half the whole drawing's size, and in at four times its own", () => {
  const size = { width: 4000, height: 3000 };
  const fit = whole(room, size, true).zoom;
  let view = whole(room, size, true);
  for (let n = 0; n < 40; n++) view = zoomedAt(view, 0.8, { x: 900, y: 750 }, room, size, true);
  expect(view.zoom).toBeCloseTo(fit / 2, 6);
  for (let n = 0; n < 80; n++) view = zoomedAt(view, 1.25, { x: 900, y: 750 }, room, size, true);
  expect(view.zoom).toBe(4);
});

test("a drawing smaller than the room stays centred however it is moved", () => {
  const size = { width: 400, height: 500 };
  expect(movedBy(whole(room, size, true), 300, -200, room, size)).toEqual({ zoom: 2, x: 500, y: 250 });
});

test("a drawing larger than the room moves until its edge meets the room's", () => {
  const size = { width: 4000, height: 3000 };
  const from = { zoom: 1, x: -1000, y: -500 };
  expect(movedBy(from, 300, -200, room, size)).toEqual({ zoom: 1, x: -700, y: -700 });
  expect(movedBy(from, 5000, -5000, room, size)).toEqual({ zoom: 1, x: 24, y: 1500 - 24 - 3000 });
});

test("a mark out of sight is brought into the middle, one in sight is left where it stands", () => {
  const size = { width: 4000, height: 3000 };
  const from = { zoom: 1, x: -1000, y: -500 };
  const seen = { x: 1200, y: 700, width: 100, height: 50 };
  expect(shownOn(from, seen, room, size)).toEqual(from);
  const away = { x: 3000, y: 2200, width: 100, height: 50 };
  expect(shownOn(from, away, room, size)).toEqual({ zoom: 1, x: 900 - 3050, y: 750 - 2225 });
  // At the drawing's far corner, as near the middle as its edge lets it.
  expect(shownOn(from, { x: 3900, y: 2950, width: 100, height: 50 }, room, size)).toEqual({ zoom: 1, x: 1800 - 24 - 4000, y: 1500 - 24 - 3000 });
});

test("a mark's box on the room is its box in the drawing, zoomed and moved", () => {
  expect(onRoom({ zoom: 2, x: 10, y: -20 }, { x: 5, y: 6, width: 7, height: 8 })).toEqual({ x: 20, y: -8, width: 14, height: 16 });
});

test("the card stands right of its mark, else left, else under or over it, inside the room and never on the mark", () => {
  const card = { width: 320, height: 200 };
  const small = { width: 1000, height: 800 };
  expect(cardAt({ x: 100, y: 300, width: 80, height: 40 }, card, small), "right").toEqual({ x: 188, y: 300 });
  expect(cardAt({ x: 800, y: 300, width: 80, height: 40 }, card, small), "left").toEqual({ x: 472, y: 300 });
  // Low in the room: lifted to stay in it, still beside the mark.
  expect(cardAt({ x: 100, y: 760, width: 80, height: 30 }, card, small), "lifted").toEqual({ x: 188, y: 592 });
  // A mark as wide as the room: under it.
  expect(cardAt({ x: 0, y: 100, width: 1000, height: 40 }, card, small), "under").toEqual({ x: 8, y: 148 });
  // As wide, and low: over it.
  expect(cardAt({ x: 0, y: 700, width: 1000, height: 40 }, card, small), "over").toEqual({ x: 8, y: 492 });
});

test("the card of a mark the drawing moved out of the room stays inside the room", () => {
  const card = { width: 320, height: 200 };
  const small = { width: 1000, height: 800 };
  // A mark the keys picked, dragged off the room's right edge: left of it would run past the room's.
  expect(cardAt({ x: 1100, y: 300, width: 80, height: 40 }, card, small), "off the right").toEqual({ x: 672, y: 300 });
  // Off its top, with no room beside it: under it would start above the room.
  expect(cardAt({ x: 0, y: -400, width: 1000, height: 40 }, card, small), "off the top").toEqual({ x: 8, y: 8 });
});
