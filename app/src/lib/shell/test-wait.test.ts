/** The wait helper on an event loop that work holds up 160 ms at a time, as in the red gate that timed out after 20 polls in 3,160 ms. */
import { expect, onTestFinished, test } from "vitest";

import { until, waitFor } from "./test-wait";

/** Holds the event loop up for `ms`: no timer, look or draw runs meanwhile. */
const stall = (ms: number) => void Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

/** Work in `steps` steps, each a {@link stall} of 160 ms. Answers whether it is done. */
function work(steps: number): () => boolean {
  let done = 0;
  let next: ReturnType<typeof setTimeout>;
  const step = () => {
    stall(160);
    done += 1;
    if (done < steps) next = setTimeout(step, 0);
  };
  next = setTimeout(step, 0);
  onTestFinished(() => clearTimeout(next));
  return () => done >= steps;
}

test("what 3.5 s of work on a held-up loop brings is waited for", async () => {
  await until(work(22), "the rest never joined");
});

test("a stuck wait fails in its own words and timeline before the test's time is up, whatever the waits before it took", { timeout: 4_000 }, async () => {
  await until(work(8), "the table never drew");
  const stuck = await until(work(Infinity), "the rest never joined").catch((e: unknown) => e as Error);
  expect(stuck?.message).toMatch(
    /^the rest never joined\nwaits so far \(test started \d+ ms ago\):\n {2}1\. the table never drew: \d+ ms, \d+ polls\n {2}2\. the rest never joined: \d+ ms, \d+ polls \(TIMED OUT\)$/,
  );
});

test("a stuck assertion fails with what it last found, though its first look took more than the second kept back", { timeout: 3_000 }, async () => {
  let looks = 0;
  const stuck = await waitFor(() => {
    looks += 1;
    if (looks === 1) stall(1_200);
    expect("reading").toBe("read");
  }).catch((e: unknown) => e as Error);
  expect(stuck?.message).toContain("expected 'reading' to be 'read'");
});
