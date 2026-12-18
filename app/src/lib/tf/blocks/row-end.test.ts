/** A table's row end (#3015, #2900): how wide the actions' column is, what fits in it, and when it may change. */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, test } from "vitest";

import type { Size, TableRow, ViewAction } from "../../ipc/entity";
import { ACTIONS_LEAST, actionsMost, actionsNeed, BUTTON_PAD, CELL_PAD, CHIP_PAD, cutColumn, fitting, GAP, MORE_PX, settled, type Measure } from "./row-end";
import { leastPx, tableTrack } from "./size";

/** 10 px a letter in a button, 5 px in a chip. */
const MEASURE: Measure = { label: (text) => text.length * 10, chip: (text) => text.length * 5 };
const act = (label: string): ViewAction => ({ write_op: "source_action", label, fields: [], confirm: null, primary: false, danger: false, entity: null, values: {}, disabled: null, with_settings: false, line_comments: "none" });
const row = (key: string, ...labels: string[]): TableRow => ({ key, path: null, cells: [], actions: labels.map(act) });

describe("what the actions need", () => {
  test("the widest row's buttons side by side, over every row, with the cell's padding", () => {
    // *Skip*, *Recover*: 40 + 18 and 70 + 18, a gap of 6, and the cell's 20.
    expect(actionsNeed([row("a", "Skip…", "Recover"), row("b", "Skip…"), row("c")], MEASURE)).toBe(58 + 6 + 88 + 20);
  });
  test("an echo wider than the buttons, in the longer of its two states", () => {
    // *Go* is 38 px as a button and *Go queued* 45 + 14 as a chip.
    expect(actionsNeed([row("a", "Go")], MEASURE)).toBe(59 + 20);
  });
  test("nothing where no row has an action", () => {
    expect(actionsNeed([row("a"), { key: "b", path: null, cells: [] }], MEASURE)).toBe(0);
  });
});

describe("what the actions may take", () => {
  const sizes: (Size | null)[] = [{ type: "pixels", px: 26 }, { type: "between", least: 140, most: 210 }, { type: "wrap", px: 64 }, { type: "fraction", fr: 3 }, null];
  test("a column's least is its length, its `least`, its wrap width, or 96 px where it states none", () => {
    expect(sizes.map(leastPx)).toEqual([26, 140, 64, 96, 96]);
  });
  test("the table's width less the pick boxes, the links and each column's least", () => {
    expect(actionsMost(1000, sizes, { picks: true, links: true })).toBe(1000 - 32 - 102 - 422);
    expect(actionsMost(1000, sizes, { picks: false, links: false })).toBe(1000 - 422);
  });
  test("never less than the … button's room", () => {
    expect(actionsMost(380, sizes, { picks: true, links: true })).toBe(46);
  });
});

describe("a table's columns where they don't fit", () => {
  const sizes: (Size | null)[] = [{ type: "pixels", px: 100 }, { type: "fraction", fr: 2 }, null, { type: "between", least: 68, most: 90 }];
  test("a column that states no least keeps 96 px, and every other the track it has anywhere", () => {
    expect(sizes.map(tableTrack)).toEqual(["100px", "minmax(96px, 2fr)", "minmax(96px, 1fr)", "minmax(68px, 90px)"]);
  });
  test("the one cut is the first whose least ends past the room, and none where they all end inside it", () => {
    expect(cutColumn(sizes, 100 + 96 + 96 + 68)).toBeNull();
    expect(cutColumn(sizes, 100 + 96 + 96 + 67)).toBe(3);
    expect(cutColumn(sizes, 100 + 95)).toBe(1);
  });
});

describe("what stands as a button", () => {
  test("all of them where they fit to the pixel, with no room kept for …", () => {
    expect(fitting([80, 60, 50], 80 + 6 + 60 + 6 + 50)).toBe(3);
  });
  test("else the first that fit beside …", () => {
    expect(fitting([80, 60, 50], 80 + 6 + 60 + 6 + 49)).toBe(2);
    expect(fitting([80, 60, 50], 80 + 6 + 26)).toBe(1);
  });
  test("none where the first doesn't fit beside it, though a later one would", () => {
    expect(fitting([80, 10, 10], 80 + 6 + 25)).toBe(0);
  });
});

describe("what stands while an address stays drawn", () => {
  const one = { picks: false, links: false, actions: 80 };
  test("the first draw takes what its rows ask for, whoever is on the table", () => {
    expect(settled(null, one, true)).toEqual(one);
  });
  test("nothing goes and nothing narrows", () => {
    const all = { picks: true, links: true, actions: 120 };
    expect(settled(all, { picks: false, links: false, actions: 0 }, false)).toEqual(all);
  });
  test("what comes or widens waits while the reader is on the table", () => {
    const wider = { picks: true, links: true, actions: 200 };
    expect(settled(one, wider, true)).toEqual(one);
    expect(settled(one, wider, false)).toEqual(wider);
  });
});

test("the reckoning's lengths are the stylesheets': the cell's padding, a small button's, a chip's, the gap and the … button", () => {
  const sheet = (name: string) => readFileSync(resolve("src/lib/tf/css", name), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  const chrome = sheet("chrome.css");
  const tokens = sheet("tokens.css");
  const pad = (css: string, selector: RegExp) => Number(new RegExp(`${selector.source}\\s*\\{[^}]*padding:\\s*\\d+(?:px)?\\s+(\\d+)px`).exec(css)?.[1]);
  expect(2 * pad(sheet("blocks.css"), /\n\.tf-vt-cell/)).toBe(CELL_PAD);
  expect(2 * pad(chrome, /\n\.tf-btn\.tf-sm/) + 2).toBe(BUTTON_PAD);
  expect(2 * pad(chrome, /\n\.tf-chip/)).toBe(CHIP_PAD);
  expect(/--control-gap:\s*(\d+)px/.exec(tokens)?.[1]).toBe(String(GAP));
  expect(/--control-h-sm:\s*(\d+)px/.exec(tokens)?.[1]).toBe(String(MORE_PX));
  expect(/--t-sm:\s*(\d+)px/.exec(tokens)?.[1], "what `row-end-measure.ts` measures a button at").toBe("13");
  expect(/--t-xs:\s*(\d+)px/.exec(tokens)?.[1], "and a chip").toBe("12");
  expect(ACTIONS_LEAST).toBe(46);
});
