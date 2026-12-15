/** An instant said to the second (#2976): the ladder of `stampLabel`, its clock with seconds. */
import { expect, test } from "vitest";

import { secondLabel } from "./format";

const at = (...parts: [number, number, number, number, number, number]) => new Date(...parts).toISOString();
const NOW = new Date(2026, 11, 15, 12, 0, 0);

test("an instant said to the second keeps the day's words, and drops today's where bare", () => {
  expect(secondLabel(at(2026, 11, 15, 11, 30, 12), NOW, true)).toBe("11:30:12");
  expect(secondLabel(at(2026, 11, 15, 11, 30, 2), NOW)).toBe("today 11:30:02");
  expect(secondLabel(at(2026, 11, 14, 16, 5, 9), NOW, true)).toBe("yesterday 16:05:09");
  expect(secondLabel(at(2026, 11, 9, 14, 32, 40), NOW, true)).toBe("Wed 14:32:40");
  expect(secondLabel(at(2026, 10, 4, 14, 32, 40), NOW, true)).toBe("4 Nov 14:32:40");
  expect(secondLabel("not an instant", NOW)).toBe("");
});
