/**
 * A list narrowed as the reader types (#2974): the text the ranking reads of a row, the marks it hands back by cell,
 * the order a read keeps between letters, and the foot's words.
 */
import { expect, test } from "vitest";

import type { TableColumn, TableRow } from "../../ipc/entity";
import { aboutCount, askedLine, cellParts, heldRank, marksByPart, matchLine, pairsFirst, searchedParts, searchedText, serverLine } from "./narrow";

const column = (label: string, kind: TableColumn["kind"], searched = true): TableColumn => ({ label, kind, width: null, searched });

const COLUMNS = [column("", "state", false), column("Key", "key"), column("Bay", "number", false), column("Lane", "chip"), column("Keys", "pairs")];
const ROW: TableRow = {
  key: "rail-1",
  path: null,
  cells: [
    { type: "state", word: "running", tone: "info" },
    { type: "key", key: "rail-1", second: "Rail lane" },
    { type: "number", number: 4 },
    { type: "chip", context: "Rail lane", name: "Restow", count: null, path: null },
    { type: "pairs", pairs: [{ name: "seal", value: "SL-12" }, { name: "gang", value: "" }] },
  ],
};

test("a row's text is its searched cells' parts joined by a line break, each part where it stands", () => {
  expect(searchedText(COLUMNS, ROW)).toBe("rail-1\nRail lane\nRail lane\nRestow\nSL-12\n");
  expect(searchedParts(COLUMNS, ROW).map(({ column: c, at, from }) => [c, at, from])).toEqual([
    [1, 0, 0],
    [1, 1, 7],
    [3, 0, 17],
    [3, 1, 27],
    [4, 0, 34],
    [4, 1, 40],
  ]);
});

test("a gone chip's context is not read: it is drawn as no longer on the server", () => {
  expect(cellParts({ type: "chip", context: "Rail lane", name: "Restow", count: null, path: null, gone: true })).toEqual(["", "Restow"]);
  expect(cellParts({ type: "number", number: 4 })).toEqual([]);
});

test("the ranking's marks land in the parts they fall in, moved to each part's start", () => {
  const marks = marksByPart(searchedParts(COLUMNS, ROW), [0, 4, 34, 36]);
  expect([...marks]).toEqual([
    ["1:0", [0, 4]],
    ["4:0", [0, 2]],
  ]);
  expect(marksByPart(searchedParts(COLUMNS, ROW), []).size).toBe(0);
});

test("a cell's matched pairs come first, each kept in its own order", () => {
  const pairs = ["a", "b", "c", "d"];
  expect(pairsFirst(pairs, (at) => at === 1 || at === 3).map(({ pair }) => pair)).toEqual(["b", "d", "a", "c"]);
  expect(pairsFirst(pairs, () => false).map(({ pair }) => pair)).toEqual(pairs);
});

test("between letters a read keeps the rows drawn in their order, and a row that joins stands where it ranks", () => {
  const id = (row: string) => row;
  expect(heldRank(["c", "a", "b"], id, null)).toEqual(["c", "a", "b"]);
  // `a` and `b` were drawn in that order; `n` joined and ranks first.
  expect(heldRank(["n", "b", "a"], id, ["a", "b"])).toEqual(["n", "a", "b"]);
  expect(heldRank(["b", "n", "a"], id, ["a", "b"])).toEqual(["a", "n", "b"]);
});

test("the foot says how many of the rows held match, the newest while older can be read", () => {
  expect(matchLine(7, 50, true)).toBe("7 of the newest 50 match.");
  expect(matchLine(1, 50, true)).toBe("1 of the newest 50 matches.");
  expect(matchLine(0, 50, true)).toBe("None of the newest 50 match.");
  expect(matchLine(7, 50, false)).toBe("7 of 50 match.");
  expect(matchLine(1_200, 3_000, false)).toBe("1,200 of 3,000 match.");
  expect(askedLine(7, 12, false)).toBe("7 of its 12 match.");
  expect(askedLine(7, 12, true)).toBe("7 of its newest 12 match.");
  expect(askedLine(1, 12, false)).toBe("1 of its 12 matches.");
  expect(askedLine(0, 12, true)).toBe("None of its newest 12 match.");
});

test("what the server holds: exact to 999, then about, to two figures; nothing where it holds no more", () => {
  expect(aboutCount(999)).toBe("999");
  expect(aboutCount(1_000)).toBe("about 1,000");
  expect(aboutCount(1_249)).toBe("about 1,200");
  expect(aboutCount(3_051)).toBe("about 3,100");
  expect(aboutCount(48_712)).toBe("about 49,000");
  expect(serverLine(3_000, 50)).toBe("The server holds about 3,000.");
  expect(serverLine(160, 89)).toBe("The server holds 160.");
  expect(serverLine(50, 50)).toBeNull();
  expect(serverLine(undefined, 50)).toBeNull();
});
