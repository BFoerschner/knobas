/**
 * Typed sizes (spec #2719, #2732): each kind of size is one grid track, and a number out of its bounds draws at the
 * nearest bound, so no adapter's number can make a length the shell would not draw.
 */
import { expect, test } from "vitest";

import { arrangedTracks, NARROW, PANEL, track, trackList } from "./size";

test("each typed size is one grid track", () => {
  expect(track({ type: "pixels", px: 120 })).toBe("120px");
  expect(track({ type: "fraction", fr: 3 })).toBe("minmax(0, 3fr)");
  expect(track({ type: "between", least: 160, most: 220 })).toBe("minmax(160px, 220px)");
  expect(track({ type: "between", least: 160, most: null })).toBe("minmax(160px, 1fr)");
  expect(track({ type: "wrap", px: 240 })).toBe("minmax(240px, 1fr)");
  expect(track(null), "no size is one share of the room left").toBe("minmax(0, 1fr)");
});

test("a size out of its bounds draws at the nearest bound", () => {
  expect(track({ type: "pixels", px: 99_999 })).toBe("3840px");
  expect(track({ type: "pixels", px: -40 })).toBe("0px");
  expect(track({ type: "pixels", px: Number.NaN })).toBe("0px");
  expect(track({ type: "pixels", px: 12.6 })).toBe("13px");
  expect(track({ type: "fraction", fr: 0 })).toBe("minmax(0, 1fr)");
  expect(track({ type: "fraction", fr: 5000 })).toBe("minmax(0, 100fr)");
  expect(track({ type: "between", least: 300, most: 100 }), "a most under the least is the least").toBe("minmax(300px, 300px)");
  expect(track({ type: "wrap", px: 1e9 })).toBe("minmax(3840px, 1fr)");
});

test("a table's columns are their tracks in order", () => {
  expect(trackList([{ type: "pixels", px: 26 }, null, { type: "fraction", fr: 2 }])).toBe("26px minmax(0, 1fr) minmax(0, 2fr)");
});

test("an arrangement's tracks are its typed sizes on a wide window and one column on a narrow one (#2731)", () => {
  const sizes = [{ type: "fraction", fr: 2 } as const, { type: "pixels", px: 180 } as const, { type: "wrap", px: 160 } as const];
  expect(arrangedTracks(sizes, false)).toBe("minmax(0, 2fr) 180px minmax(160px, 1fr)");
  expect(arrangedTracks(sizes, true), "below the shell's width, one column: the blocks stack in reading order").toBe("minmax(0, 1fr)");
  expect(NARROW, "the width under which every sidebar of the shell stacks").toBe("(max-width: 900px)");
});

test("a side panel with no width takes the shell's own", () => {
  expect(track(PANEL)).toBe("minmax(200px, 280px)");
});
