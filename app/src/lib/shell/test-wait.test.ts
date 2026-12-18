/** The wait helper on an event loop that work holds up 160 ms at a time, as in the red gate that timed out after 20 polls in 3,160 ms. */
import { expect, onTestFinished, test } from "vitest";

import { until, waitFor } from "./test-wait";

/** Work in `steps` steps, each holding the event loop up for 160 ms: no timer, look or draw runs meanwhile. Answers whether it is done. */
function work(steps: number): () => boolean {
  let done = 0;
  let next: ReturnType<typeof setTimeout>;
  const step = () => {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 160);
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

test("a stuck assertion fails with what it last found", { timeout: 3_000 }, async () => {
  const done = work(8);
  await waitFor(() => expect(done()).toBe(true));
  const stuck = await waitFor(() => expect("reading").toBe("read")).catch((e: unknown) => e as Error);
  expect(stuck?.message).toContain("expected 'reading' to be 'read'");
});
