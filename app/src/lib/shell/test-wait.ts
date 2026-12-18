import { flushSync } from "svelte";
import { beforeEach, vi } from "vitest";

import { TEST_TIMEOUT_MS } from "./test-budget";

/** The real timers, taken when this file loads, before any test fakes the clock. */
const { setTimeout, clearTimeout } = globalThis;

/**
 * What a wait leaves of the test's time. The wait has to give up first, because vitest's own timeout doesn't say what
 * the test was waiting for. A second, so a test that catches the failure can still look at it.
 */
const RESERVE_MS = 1_000;

/** How long a wait lets the event loop run between two looks. */
const INTERVAL_MS = 5;

/** Every `until` wait of the running test, in order: label, how long it took, how many polls. */
let waits: { label: string; ms: number; polls: number; timedOut: boolean }[] = [];
let testStart = performance.now();
let testTimeout = TEST_TIMEOUT_MS;

beforeEach(({ task }) => {
  waits = [];
  testStart = performance.now();
  testTimeout = task.timeout;
});

/**
 * The one wait for the frontend tests (#1799): looks, with effects flushed, until `look` doesn't throw, and answers
 * what it answered. A wait that is stuck throws what its last look threw.
 *
 * It gives up {@link RESERVE_MS} before the running test's time is up. It has no shorter limit of its own, because on a
 * loaded machine that measures the neighbours: with 3 s, two full gates went red over waits that had got 20 polls in
 * 3,160 ms and passed when run alone. A wait that succeeds ends at that look, so only a stuck one takes this long.
 * The test's hooks count into its time here, though vitest times them apart. A hook that waits needs the test's timeout
 * as its own (`beforeEach(fn, TEST_TIMEOUT_MS)`), since vitest gives a hook less.
 *
 * The deadline is a timer set before the first look. When the event loop stalls past it, Node runs every expired timer
 * in one pass, in the order they were due: the app's timer that makes the look succeed, the deadline, then vitest's
 * timeout. So the deadline's last look sees the work done, and a stuck wait still fails before vitest speaks.
 *
 * Each look moves a faked clock on by `advance` first, as vitest's `waitFor` does; 0 runs only the timers already due.
 */
export async function waitFor<T>(look: () => T, { advance = INTERVAL_MS }: { advance?: number } = {}): Promise<T> {
  let late = false;
  let wake = () => {};
  const limit = testStart + testTimeout - RESERVE_MS - performance.now();
  const deadline = setTimeout(() => {
    late = true;
    wake();
  }, Math.max(0, limit));
  try {
    for (;;) {
      if (vi.isFakeTimers()) vi.advanceTimersByTime(advance);
      flushSync();
      try {
        return look();
      } catch (notYet) {
        if (late) throw notYet;
      }
      await new Promise<void>((resolve) => {
        wake = resolve;
        setTimeout(resolve, INTERVAL_MS);
      });
    }
  } finally {
    clearTimeout(deadline);
  }
}

function timeline(): string {
  const rows = waits.map((w, i) => `  ${i + 1}. ${w.label}: ${Math.round(w.ms)} ms, ${w.polls} polls${w.timedOut ? " (TIMED OUT)" : ""}`);
  return `waits so far (test started ${Math.round(performance.now() - testStart)} ms ago):\n${rows.join("\n")}`;
}

/**
 * {@link waitFor} a `condition`, labelled. A wait that is stuck throws `whatWasWaitedFor` followed by the timeline of
 * the test's waits so far (#1814), the last look's error as `cause`.
 */
export async function until(condition: () => boolean, whatWasWaitedFor: string, options?: { advance?: number }): Promise<void> {
  const start = performance.now();
  let polls = 0;
  const ended = (timedOut: boolean) => waits.push({ label: whatWasWaitedFor, ms: performance.now() - start, polls, timedOut });
  try {
    await waitFor(() => {
      polls += 1;
      if (!condition()) throw new Error(whatWasWaitedFor);
    }, options);
    ended(false);
  } catch (cause) {
    ended(true);
    throw new Error(`${whatWasWaitedFor}\n${timeline()}`, { cause });
  }
}
