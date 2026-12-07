/**
 * The shared readings. Every one of these is a number two surfaces render, so
 * the value of testing them is that the status bar and the `.dbbar` cannot
 * disagree about the same database.
 */
import { expect, test } from "vitest";

import { countdown, runDuration } from "./diagnostics";

const NOW = new Date("2026-08-25T12:00:00Z");

test("the countdown to the next sync ticks down and never goes negative", () => {
  expect(countdown("2026-08-25T12:04:20Z", NOW)).toBe("4:20");
  expect(countdown("2026-08-25T12:00:05Z", NOW)).toBe("0:05");
  // A scheduler a few seconds behind its own tick is ordinary; "-0:04" is a
  // fact about two clocks rather than about the sync.
  expect(countdown("2026-08-25T11:59:56Z", NOW)).toBe("due");
  expect(countdown("2026-08-25T12:00:00Z", NOW)).toBe("due");
});

test("a run still in flight has no duration, rather than a duration of zero", () => {
  // `finished_at === null`. A `0` here makes a running sync indistinguishable
  // from an instant success, which is the exact row a reader is staring at
  // when they wonder whether it is stuck.
  expect(runDuration("2026-08-25T11:59:00Z", null)).toBeNull();
});
