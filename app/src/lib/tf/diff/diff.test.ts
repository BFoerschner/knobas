/**
 * The one diff component's pure half (#2266): the rows each layout draws, the
 * two sides it highlights, and which layout a window shows.
 */
import { expect, test } from "vitest";

import type { DiffFile, DiffLine } from "../../ipc/entity";
import { changedWords, hiddenBefore, sidesOf, splitRows } from "./diff";

const ctx = (old: number, nu: number, text: string): DiffLine => ({ kind: "context", old, new: nu, text });
const del = (old: number, text: string): DiffLine => ({ kind: "del", old, new: null, text });
const add = (nu: number, text: string): DiffLine => ({ kind: "add", old: null, new: nu, text });

const FILE: DiffFile = {
  path: "src/retry.rs",
  old_path: "src/old_retry.rs",
  change: "renamed",
  additions: 3,
  deletions: 2,
  hunks: [
    { header: "@@ -1,4 +1,5 @@", lines: [ctx(1, 1, "a"), del(2, "b"), del(3, "c"), add(2, "B"), add(3, "C"), add(4, "D"), ctx(4, 5, "e")] },
    { header: "@@ -20 +21 @@", lines: [ctx(20, 21, "x"), add(22, "y")] },
  ],
  truncated: false,
  threads: [],
};

/** A row as `old|new` line numbers, `⋯` for a gap. */
const shape = (row: ReturnType<typeof splitRows>[number]) =>
  row.kind === "gap" ? "⋯" : `${row.old?.line.old ?? "-"}|${row.new?.line.new ?? "-"}`;

test("split pairs a run of removed lines with the added run after it, padding the shorter side", () => {
  expect(splitRows(FILE).map(shape)).toEqual(["1|1", "2|2", "3|3", "-|4", "4|5", "⋯", "20|21", "-|22"]);
  const rows = splitRows(FILE);
  const second = rows[1]!;
  expect(second.kind === "pair" && [second.old?.at, second.new?.at]).toEqual([1, 3]);
});

test("each side's text runs through every hunk, so a highlighter carries state across them", () => {
  const sides = sidesOf(FILE);
  expect(sides.old).toEqual({ path: "src/old_retry.rs", text: "a\nb\nc\ne\nx" });
  expect(sides.new).toEqual({ path: "src/retry.rs", text: "a\nB\nC\nD\ne\nx\ny" });
  // Each drawn line's row in either side's text.
  expect(sides.index).toEqual([
    { old: 0, new: 0 },
    { old: 1, new: null },
    { old: 2, new: null },
    { old: null, new: 1 },
    { old: null, new: 2 },
    { old: null, new: 3 },
    { old: 3, new: 4 },
    { old: 4, new: 5 },
    { old: null, new: 6 },
  ]);
});

test("the lines hidden between two hunks are counted from their headers on both sides", () => {
  expect(hiddenBefore(FILE)).toEqual([null, { old: 5, new: 6, count: 15 }]);
  const first: DiffFile = { ...FILE, hunks: [{ header: "@@ -19,3 +19,4 @@ impl Retry", lines: [] }, ...FILE.hunks] };
  expect(hiddenBefore(first)[0]).toEqual({ old: 1, new: 1, count: 18 });
  // A hunk that only adds (`-5,0`) starts after old line 5.
  const insert: DiffFile = { ...FILE, hunks: [{ header: "@@ -5,0 +6,2 @@", lines: [] }] };
  expect(hiddenBefore(insert)[0]).toEqual({ old: 1, new: 1, count: 5 });
});

test("a removed line and the added line beside it are marked word by word", () => {
  const marks = changedWords(FILE);
  // b|B and c|C pair up; D has no partner; nothing in common marks nothing.
  expect([...marks.keys()]).toEqual([]);
  const pair: DiffFile = { ...FILE, hunks: [{ header: "@@ -1 +1 @@", lines: [del(1, "let a = u8;"), add(1, "let a = u9;")] }] };
  expect(Object.fromEntries(changedWords(pair))).toEqual({ 0: [[8, 10]], 1: [[8, 10]] });
});

