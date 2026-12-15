/** An instant said to the second (#2976) and fitted to a table column's width (#2936). */
import { describe, expect, test } from "vitest";

import { clockLabel, instantLabel, secondLabel } from "./format";

const at = (...parts: [number, number, number, number, number, number]) => new Date(...parts).toISOString();
// Tuesday, 15 December 2026, 12:00:00 local time.
const NOW = new Date(2026, 11, 15, 12, 0, 0);

test("an instant said to the second keeps the day's words, and drops today's where bare", () => {
  expect(secondLabel(at(2026, 11, 15, 11, 30, 12), NOW, true)).toBe("11:30:12");
  expect(secondLabel(at(2026, 11, 15, 11, 30, 2), NOW)).toBe("today 11:30:02");
  expect(secondLabel(at(2026, 11, 14, 16, 5, 9), NOW, true)).toBe("yesterday 16:05:09");
  expect(secondLabel(at(2026, 11, 9, 14, 32, 40), NOW, true)).toBe("Wed 14:32:40");
  expect(secondLabel(at(2026, 10, 4, 14, 32, 40), NOW, true)).toBe("4 Nov 14:32:40");
  expect(secondLabel("not an instant", NOW)).toBe("");
});

describe("instantLabel", () => {
  const today = at(2026, 11, 15, 11, 30, 12);
  const yesterday = at(2026, 11, 14, 20, 15, 9);
  const pastWeek = at(2026, 11, 9, 14, 32, 40);
  const olderSameYear = at(2026, 10, 4, 14, 32, 40);
  const olderOtherYear = at(2025, 8, 28, 16, 40, 5);

  test("unbounded width matches clockLabel / secondLabel bare, with the full stamp as title", () => {
    expect(instantLabel(today, NOW, null)).toEqual({ label: "11:30", title: "today 11:30" });
    expect(instantLabel(yesterday, NOW, null)).toEqual({ label: "yesterday 20:15", title: "yesterday 20:15" });
    expect(instantLabel(pastWeek, NOW, null)).toEqual({ label: "Wed 14:32", title: "Wed 14:32" });
    expect(instantLabel(olderSameYear, NOW, null)).toEqual({ label: "4 Nov", title: "4 Nov 14:32" });
    expect(instantLabel(olderOtherYear, NOW, null)).toEqual({ label: "28 Sep 2025", title: "28 Sep 2025 16:40" });

    expect(instantLabel(today, NOW, null, true)).toEqual({ label: "11:30:12", title: "today 11:30:12" });
    expect(instantLabel(yesterday, NOW, null, true)).toEqual({ label: "yesterday 20:15:09", title: "yesterday 20:15:09" });
    expect(instantLabel(olderOtherYear, NOW, null, true)).toEqual({ label: "28 Sep 2025 16:40:05", title: "28 Sep 2025 16:40:05" });
  });

  test("84 px minute column uses the weekday for yesterday and a two-digit year for another year, keeping full title", () => {
    expect(instantLabel(today, NOW, 84)).toEqual({ label: "11:30", title: "today 11:30" });
    expect(instantLabel(yesterday, NOW, 84)).toEqual({ label: "Mon 20:15", title: "yesterday 20:15" });
    expect(instantLabel(pastWeek, NOW, 84)).toEqual({ label: "Wed 14:32", title: "Wed 14:32" });
    expect(instantLabel(olderSameYear, NOW, 84)).toEqual({ label: "4 Nov", title: "4 Nov 14:32" });
    expect(instantLabel(olderOtherYear, NOW, 84)).toEqual({ label: "28 Sep '25", title: "28 Sep 2025 16:40" });
  });

  test("64 px minute column drops the time on earlier days so every date fits without clipping", () => {
    expect(instantLabel(today, NOW, 64)).toEqual({ label: "11:30", title: "today 11:30" });
    expect(instantLabel(yesterday, NOW, 64)).toEqual({ label: "14 Dec", title: "yesterday 20:15" });
    expect(instantLabel(pastWeek, NOW, 64)).toEqual({ label: "9 Dec", title: "Wed 14:32" });
    expect(instantLabel(olderSameYear, NOW, 64)).toEqual({ label: "4 Nov", title: "4 Nov 14:32" });
    expect(instantLabel(olderOtherYear, NOW, 64)).toEqual({ label: "28 Sep", title: "28 Sep 2025 16:40" });
  });

  test("100 px minute column keeps the four-digit year while still shortening yesterday", () => {
    expect(instantLabel(yesterday, NOW, 100)).toEqual({ label: "Mon 20:15", title: "yesterday 20:15" });
    expect(instantLabel(olderOtherYear, NOW, 100)).toEqual({ label: "28 Sep 2025", title: "28 Sep 2025 16:40" });
  });

  test("second-grain column steps down to fit narrower fixed widths, keeping seconds in the title", () => {
    expect(instantLabel(today, NOW, 84, true)).toEqual({ label: "11:30:12", title: "today 11:30:12" });
    expect(instantLabel(yesterday, NOW, 84, true)).toEqual({ label: "Mon 20:15", title: "yesterday 20:15:09" });
    expect(instantLabel(olderSameYear, NOW, 84, true)).toEqual({ label: "4 Nov", title: "4 Nov 14:32:40" });
    expect(instantLabel(olderOtherYear, NOW, 84, true)).toEqual({ label: "28 Sep '25", title: "28 Sep 2025 16:40:05" });

    expect(instantLabel(today, NOW, 64, true)).toEqual({ label: "11:30", title: "today 11:30:12" });
    expect(instantLabel(yesterday, NOW, 64, true)).toEqual({ label: "14 Dec", title: "yesterday 20:15:09" });

    expect(instantLabel(yesterday, NOW, 108, true)).toEqual({ label: "Mon 20:15:09", title: "yesterday 20:15:09" });
    expect(instantLabel(olderSameYear, NOW, 108, true)).toEqual({ label: "4 Nov 14:32", title: "4 Nov 14:32:40" });
    expect(instantLabel(olderSameYear, NOW, 124, true)).toEqual({ label: "4 Nov 14:32:40", title: "4 Nov 14:32:40" });
  });

  test("yesterday across a year boundary still shortens to its weekday", () => {
    const newYears = new Date(2027, 0, 1, 9, 0, 0);
    const dec31 = at(2026, 11, 31, 22, 10, 0);
    expect(instantLabel(dec31, newYears, 84)).toEqual({ label: "Thu 22:10", title: "yesterday 22:10" });
  });

  test("returns empty strings for an invalid instant and leaves clockLabel unchanged", () => {
    expect(instantLabel("not an instant", NOW, 84)).toEqual({ label: "", title: "" });
    expect(clockLabel(yesterday, NOW, true)).toBe("yesterday 20:15");
    expect(clockLabel(olderOtherYear, NOW, true)).toBe("28 Sep 2025");
  });
});
