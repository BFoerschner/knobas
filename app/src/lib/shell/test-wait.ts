import { flushSync } from "svelte";
import { beforeEach, vi } from "vitest";

import { TEST_TIMEOUT_MS } from "./test-budget";

/**
 * What a wait leaves of the test's time. The wait has to give up first, because vitest's own timeout doesn't say what
 * the test was waiting for. A second, so a test that catches the failure can still look at it.
 */
const RESERVE_MS = 1_000;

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
 * How long a wait that starts now may take: the rest of the running test's time, less {@link RESERVE_MS}. There is no
 * shorter limit of its own, because on a loaded machine that measures the neighbours: with 3 s, two full gates went red
 * over waits that had got 20 polls in 3,160 ms and passed when run alone. A wait that succeeds ends at that look, so
 * only a stuck one takes this long. The waits of a test share its time, so one after a slow one still gives up before
 * vitest does. A hook that waits needs the test's timeout as its own (`beforeEach(fn, TEST_TIMEOUT_MS)`), since
 * vitest gives a hook less.
 */
export const waitLimit = (): number => Math.max(0, testStart + testTimeout - RESERVE_MS - performance.now());

/**
 * The one wait for the frontend tests (#1799). Vitest's `waitFor` polls on an interval and
 * keeps a separate deadline timer whose handler only rejects. When the event loop
 * stalls past the deadline, every expired timer runs in one pass: the poll (still
 * false), the app's own timer that makes the condition true, then the deadline,
 * which rejects with the work already done. This `waitFor` is vitest's with one
 * more look when the deadline fires: it flushes effects, calls the callback again,
 * and fails only if that call fails too. It gives up after {@link waitLimit}.
 * `until` is the labelled form of it.
 */
export async function waitFor<T>(callback: () => T | Promise<T>, { interval = 50 }: { interval?: number } = {}): Promise<T> {
  try {
    return await vi.waitFor(callback, { timeout: waitLimit(), interval });
  } catch (deadline) {
    flushSync();
    try {
      return await callback();
    } catch {
      throw deadline;
    }
  }
}

function timeline(): string {
  const rows = waits.map((w, i) => `  ${i + 1}. ${w.label}: ${Math.round(w.ms)} ms, ${w.polls} polls${w.timedOut ? " (TIMED OUT)" : ""}`);
  return `waits so far (test started ${Math.round(performance.now() - testStart)} ms ago):\n${rows.join("\n")}`;
}

/**
 * Wait for `condition`, running `flushSync` before each look so an effect can run
 * between attempts. A timeout throws `whatWasWaitedFor` followed by the timeline of
 * the test's waits so far (#1814), the original error as `cause`. `poll` is how to look again and when to stop.
 */
export async function until(
  condition: () => boolean,
  whatWasWaitedFor: string,
  poll: (look: () => void) => Promise<void> = (look) => waitFor(look, { interval: 5 }),
): Promise<void> {
  const start = performance.now();
  let polls = 0;
  const ended = (timedOut: boolean) => waits.push({ label: whatWasWaitedFor, ms: performance.now() - start, polls, timedOut });
  try {
    await poll(() => {
      polls += 1;
      flushSync();
      if (!condition()) throw new Error(whatWasWaitedFor);
    });
    ended(false);
  } catch (cause) {
    ended(true);
    throw new Error(`${whatWasWaitedFor}\n${timeline()}`, { cause });
  }
}
