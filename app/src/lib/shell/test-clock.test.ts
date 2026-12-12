/**
 * The suite's clock is a fact, not an intention (#2921): every test starts with
 * `Date` at the instant `test-clock.ts` supplies, never the machine's, and this
 * is the test that fails if `test-setup.ts` stopped pinning it. Under
 * `KNOBAS_TEST_CLOCK` (`just test-midnight` passes `00:10`) the pin is that
 * instant instead.
 */
import { expect, test, vi } from "vitest";

import { SUITE_NOW, suiteClock } from "./test-clock";

test("every test starts at the suite's instant, and the clock keeps running", async () => {
  const before = Date.now();
  // The pin moves on by the real time the file has run (its imports, the tests
  // before), so a few seconds past the instant; never the machine's day.
  expect(before - suiteClock()).toBeGreaterThanOrEqual(0);
  expect(before - suiteClock()).toBeLessThan(120_000);
  expect(new Date().getTime()).toBeGreaterThanOrEqual(before);
  // Only `Date` is faked, and it advances with real time: a timer still fires,
  // and the clock has moved when it does (the fake advances every 20 ms).
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(Date.now()).toBeGreaterThan(before);
});

test("a test's own fake timers start from the suite's instant", () => {
  vi.useFakeTimers();
  const at = Date.now();
  // Its own timers are faked too: handed back before the hooks run, which wait on real ones.
  vi.useRealTimers();
  expect(at - suiteClock()).toBeLessThan(120_000);
  expect(at - suiteClock()).toBeGreaterThanOrEqual(0);
});

test("faking only the timeouts, or handing the timers back mid-test, keeps the suite's clock", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const timeoutsOnly = Date.now();
  vi.useRealTimers();
  const handedBack = Date.now();
  for (const at of [timeoutsOnly, handedBack, new Date().getTime()]) {
    expect(at - suiteClock()).toBeGreaterThanOrEqual(0);
    expect(at - suiteClock()).toBeLessThan(120_000);
  }
  expect(new Date()).toBeInstanceOf(Date);
  expect(Date().slice(0, 15)).toBe(new Date(handedBack).toDateString());
  expect(new Date(SUITE_NOW).getTime()).toBe(SUITE_NOW);
});

test.skipIf(process.env.KNOBAS_TEST_CLOCK)("the suite's instant is a Wednesday afternoon in Berlin, 12:15 UTC", () => {
  expect(suiteClock()).toBe(SUITE_NOW);
  expect(new Date(SUITE_NOW).toISOString()).toBe("2026-12-16T12:15:00.000Z");
});

test("KNOBAS_TEST_CLOCK names a time on the suite's day, or a whole local instant", () => {
  // On the suite's day, whatever day `Date` says: the setup reads it before any pin.
  vi.setSystemTime(new Date(2027, 5, 1, 9, 0));
  expect(new Date(suiteClock("00:10")).toISOString()).toBe("2026-12-15T23:10:00.000Z");
  // A DST change in the pinned zone: 03:30 on the morning the clocks went forward is UTC+2.
  expect(new Date(suiteClock("2026-03-29T03:30")).toISOString()).toBe("2026-03-29T01:30:00.000Z");
  expect(() => suiteClock("noon")).toThrow("KNOBAS_TEST_CLOCK=noon");
});
