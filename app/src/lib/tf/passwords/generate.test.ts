import { expect, test } from "vitest";

import { below } from "./generate";

/** A fixed stream of 32-bit words, for tests that need to know what is drawn. */
function stream(values: number[]) {
  let at = 0;
  return (into: Uint32Array) => {
    into[0] = values[at++ % values.length]!;
    return into;
  };
}

test("below draws again past the last whole multiple, so no value is favoured", () => {
  // For n = 3 the whole multiples end at 2^32 - 1, which is past them and drawn again: 7 is taken, 7 % 3.
  const limit = Math.floor(2 ** 32 / 3) * 3;
  expect(limit).toBe(2 ** 32 - 1);
  expect(below(3, stream([limit, 7]))).toBe(1);
  // For n = 10 the last 6 values past 4294967290 are drawn again.
  expect(below(10, stream([4294967290, 4294967295, 13]))).toBe(3);
  expect(below(10, stream([0]))).toBe(0);
  expect(() => below(0)).toThrow(RangeError);
  // Over many real draws every value of a small range comes up.
  const seen = new Set(Array.from({ length: 400 }, () => below(5)));
  expect(seen.size).toBe(5);
});
