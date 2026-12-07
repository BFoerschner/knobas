/**
 * The diff of an edit (#845): what the commit dialog shows before the write is
 * queued, drawn by `TfDiffView` as a source's diff is. Expected values are worked
 * by hand from prototype-6's `lineDiff` and `hunks` (three lines of context).
 */
import { expect, test } from "vitest";

import { lineDiff } from "./line-diff";

const lines = (file: ReturnType<typeof lineDiff>) =>
  file.hunks.map((hunk) => hunk.lines.map((line) => `${line.kind[0]}${line.old ?? "-"}/${line.new ?? "-"} ${line.text}`));

test("one changed line is one hunk with its context, numbered on both sides", () => {
  const file = lineDiff("src/a.rs", "a\nb\nc\nd\ne", "a\nb\nC\nd\ne");
  expect(file.path).toBe("src/a.rs");
  expect(file.change).toBe("modified");
  expect([file.additions, file.deletions]).toEqual([1, 1]);
  expect(lines(file)).toEqual([["c1/1 a", "c2/2 b", "d3/- c", "a-/3 C", "c4/4 d", "c5/5 e"]]);
});

test("each hunk's header counts its lines on both sides, as git prints it (#2267)", () => {
  const before = Array.from({ length: 20 }, (_, n) => `l${n + 1}`);
  const after = [...before];
  after[1] = "changed";
  after.splice(15, 0, "new");
  const file = lineDiff("a.txt", before.join("\n"), after.join("\n"));
  expect(file.hunks.map((hunk) => hunk.header)).toEqual(["@@ -1,5 +1,5 @@", "@@ -13,6 +13,7 @@"]);
  // Only added, at the top of an empty file: nothing of the old side, after its line 0.
  expect(lineDiff("b.txt", "", "x\ny").hunks[0]!.header).toBe("@@ -0,0 +1,2 @@");
});

test("past the table's bound the changed middle is removed whole, then added whole: still a true diff", () => {
  const before = Array.from({ length: 3_000 }, (_, n) => `a${n}`);
  const after = Array.from({ length: 3_000 }, (_, n) => (n % 2 === 0 ? `a${n}` : `b${n}`));
  const file = lineDiff("wide.txt", ["head", ...before, "tail"].join("\n"), ["head", ...after, "tail"].join("\n"));
  const kinds = file.hunks.flatMap((h) => h.lines.map((l) => l.kind));
  expect(kinds.filter((k) => k === "del")).toHaveLength(2_999);
  expect(kinds.filter((k) => k === "add")).toHaveLength(2_999);
  expect(kinds.indexOf("add")).toBeGreaterThan(kinds.lastIndexOf("del"));
  // And says so: the card names the coarse diff instead of passing it off as the least one.
  expect(file.coarse).toBe(true);
});
