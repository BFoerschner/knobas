/**
 * The watch's own rules (`watch.svelte.ts`, #2742–#2744, ADR-0067), on a fake clock, with a read the test lands by hand.
 * The whole app over the fake witnesses the rest (`shell/dev/adapter-watch.test.svelte.ts`).
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { PageWatch, type Landed, type ReadHow } from "./watch.svelte";

let asked: ReadHow[] = [];
let landing: ((landed: Landed) => void)[] = [];
let watch: PageWatch;

beforeEach(() => {
  vi.useFakeTimers({ now: new Date("2026-12-01T12:00:00Z") });
  asked = [];
  landing = [];
  watch = new PageWatch({ read: (how) => (asked.push(how), new Promise<Landed>((resolve) => landing.push(resolve))) });
  watch.setPace("5s");
});

afterEach(() => {
  watch.stop();
  vi.useRealTimers();
});

/** Land the oldest read out as `landed`, and let what it starts run. */
async function land(landed: Landed = "answered") {
  landing.shift()!(landed);
  await vi.advanceTimersByTimeAsync(0);
}

test("what joins the page's reads goes with each of them, the rail's open sources (#2742)", async () => {
  const rail: ReadHow[] = [];
  const off = watch.join((how) => rail.push(how));
  watch.show(true);
  watch.start();
  await land();
  await vi.advanceTimersByTimeAsync(5_000);
  watch.press();
  expect(asked).toEqual(["first", "tick", "press"]);
  expect(rail).toEqual(["first", "tick", "press"]);
  off();
  await land();
  await land();
  await vi.advanceTimersByTimeAsync(5_000);
  expect(rail, "taken off, it goes with none").toHaveLength(3);
});

test("after a write the page is read every 2 s for 20 s, then at its pace again (#2748's hook)", async () => {
  watch.show(true);
  watch.start();
  await land();
  watch.follow();
  for (let n = 0; n < 9; n++) {
    await vi.advanceTimersByTimeAsync(2_000);
    await land();
  }
  expect(asked.filter((how) => how === "tick"), "at 2, 4 … 18 s").toHaveLength(9);
  await vi.advanceTimersByTimeAsync(4_900);
  expect(asked.filter((how) => how === "tick"), "the 20 s are out: the next is one pace after the last").toHaveLength(9);
  await vi.advanceTimersByTimeAsync(200);
  expect(asked.filter((how) => how === "tick")).toHaveLength(10);
});
