/**
 * The week timesheet's arithmetic (issue #283).
 *
 * Pure, and in a module of its own for the reason `day.test.ts` gives: the two
 * rules with real content — **which seven intervals a week is** and **which of
 * its columns are drawn** — are worth driving without a mounted component.
 *
 * Fixtures build instants with the local `Date` constructor, the discipline
 * `day.test.ts` records: a week is a local thing and these tests run in
 * whatever timezone the machine is set to.
 */
import { expect, test } from "vitest";

import { minutesOf, mondayOf, weekWindows } from "./week";

test("a week begins on the Monday of the day it is asked about", () => {
  // Every day of one week resolves to the same Monday, Sunday included --
  // which is the one `getDay() - 1` gets wrong, by seven days.
  for (const day of ["2026-08-24", "2026-08-25", "2026-08-28", "2026-08-29", "2026-08-30"]) {
    expect(mondayOf(day)).toBe("2026-08-24");
  }
  // ...and the Monday after it is its own week, not the previous one's.
  expect(mondayOf("2026-08-31")).toBe("2026-08-31");
  // Across a month boundary, which `Date` rolls and arithmetic on the day
  // number does not.
  expect(mondayOf("2026-09-01")).toBe("2026-08-31");
});

test("a week is seven consecutive local midnights, not seven equal spans", () => {
  const windows = weekWindows("2026-08-27");

  expect(windows.map((window) => window.day)).toEqual([
    "2026-08-24",
    "2026-08-25",
    "2026-08-26",
    "2026-08-27",
    "2026-08-28",
    "2026-08-29",
    "2026-08-30",
  ]);
  // Each window ends exactly where the next begins: a gap would be time no
  // column claims, and an overlap would be a block counted into two columns —
  // which the backend refuses outright.
  for (let index = 0; index < 6; index += 1) {
    expect(windows[index]!.to).toBe(windows[index + 1]!.from);
  }
  // Each is that day's own midnight rather than "the first plus 24n hours",
  // which is what makes the week containing a daylight-saving change right.
  expect(new Date(windows[0]!.from)).toEqual(new Date(2026, 7, 24, 0, 0, 0, 0));
  expect(new Date(windows[6]!.to)).toEqual(new Date(2026, 7, 31, 0, 0, 0, 0));
});

test("minutes are floored, because a timesheet may never invent time", () => {
  expect(minutesOf(0)).toBe(0);
  expect(minutesOf(59)).toBe(0);
  expect(minutesOf(60)).toBe(1);
  // 90 minutes and 59 seconds is 90 minutes, not 91: rounding up would be a
  // policy the reader's Jira may not have.
  expect(minutesOf(90 * 60 + 59)).toBe(90);
});

