import { expect, test } from "vitest";

import { wordMarks } from "./words";

const cut = (text: string, ranges: readonly [number, number][]) => ranges.map(([from, to]) => text.slice(from, to));

test("a one-character change marks that character's word on both sides", () => {
  const [old, nu] = wordMarks("    attempts: u8,", "    attempts: u9,");
  expect(cut("    attempts: u8,", old)).toEqual(["u8"]);
  expect(cut("    attempts: u9,", nu)).toEqual(["u9"]);
});

test("lines with nothing in common, and very long lines, are not marked word by word", () => {
  expect(wordMarks("alpha beta", "gamma delta")).toEqual([[], []]);
  const long = "x ".repeat(600);
  expect(wordMarks(`${long}a`, `${long}b`)).toEqual([[], []]);
});
