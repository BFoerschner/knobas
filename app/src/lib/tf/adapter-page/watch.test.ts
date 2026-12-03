/**
 * The watch's own rules (`watch.svelte.ts`, #2742–#2744, ADR-0067), on a fake clock, with a read the test lands by hand.
 * The whole app over the fake witnesses the rest (`shell/dev/adapter-watch.test.svelte.ts`).
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { forgetWatch, heldInFlight, liveWords, PageWatch, type Landed, type ReadHow } from "./watch.svelte";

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
  forgetWatch();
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

test("after a write the page is read every 2 s for 20 s, as a person's, then at its pace again (#2748)", async () => {
  watch.show(true);
  watch.start();
  await land();
  watch.follow();
  for (let n = 0; n < 9; n++) {
    await vi.advanceTimersByTimeAsync(2_000);
    await land();
  }
  // A person's reads (ADR-0042, condition 2): they show the write took, so they go in front, not behind.
  expect(asked.filter((how) => how === "follow"), "at 2, 4 … 18 s").toHaveLength(9);
  expect(asked.filter((how) => how === "tick"), "none behind while it follows").toHaveLength(0);
  await vi.advanceTimersByTimeAsync(4_900);
  expect(asked.filter((how) => how === "tick"), "the 20 s are out: the next is one pace after the last").toHaveLength(0);
  await vi.advanceTimersByTimeAsync(200);
  expect(asked.filter((how) => how === "tick"), "then the watch's own, behind").toHaveLength(1);
  expect(asked.filter((how) => how === "follow")).toHaveLength(9);
});

test("a follow reads while paused, as a press does, then the page stays paused (#2748)", async () => {
  watch.show(true);
  watch.start();
  await land();
  watch.toggle();
  watch.follow();
  for (let n = 0; n < 9; n++) {
    await vi.advanceTimersByTimeAsync(2_000);
    await land();
  }
  expect(asked.filter((how) => how === "follow"), "the reader's own write shows it took").toHaveLength(9);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(asked.filter((how) => how === "tick"), "then paused, as the reader left it").toHaveLength(0);
});

test("a tick is skipped while the read before it is still out; its landing sets the next (#2744)", async () => {
  watch.show(true);
  watch.start();
  await land();
  await vi.advanceTimersByTimeAsync(4_000);
  watch.press();
  // A new pace, a write, `L` twice: none arms a tick beside the press still out.
  watch.setPace("2s");
  watch.follow();
  watch.toggle();
  watch.toggle();
  await vi.advanceTimersByTimeAsync(30_000);
  expect(asked, "nothing more while the press is out").toEqual(["first", "press"]);
  await land();
  await vi.advanceTimersByTimeAsync(1_900);
  expect(asked).toEqual(["first", "press"]);
  await vi.advanceTimersByTimeAsync(200);
  expect(asked, "one pace after the press landed").toEqual(["first", "press", "tick"]);
});

test("a press that lands before the tick it overtook still sets the next read, when the tick lands gone", async () => {
  watch.show(true);
  watch.start();
  await land();
  await vi.advanceTimersByTimeAsync(5_000);
  watch.press();
  expect(asked).toEqual(["first", "tick", "press"]);
  // The press, a person's, answers first; the tick, behind it in the background lane, then lands nowhere.
  landing.splice(1, 1)[0]!("answered");
  await vi.advanceTimersByTimeAsync(0);
  await land("gone");
  await vi.advanceTimersByTimeAsync(5_100);
  expect(asked, "the watch goes on one pace after the press").toEqual(["first", "tick", "press", "tick"]);
});

test("a failed read doubles the wait up to a minute, and the first answer restores the pace (#2744)", async () => {
  watch.show(true);
  watch.start();
  await land("failed");
  expect(watch.wait()).toBe(10_000);
  for (const wait of [20_000, 40_000, 60_000, 60_000]) {
    await vi.advanceTimersByTimeAsync(watch.wait()!);
    await land("failed");
    expect(watch.wait()).toBe(wait);
  }
  await vi.advanceTimersByTimeAsync(60_000);
  await land("answered");
  expect(watch.fails).toBe(0);
  expect(watch.wait()).toBe(5_000);
});

test("a source's page reads are held to four in flight; a fifth waits for one to land, and another source's do not (#2744)", async () => {
  const going: (() => void)[] = [];
  const started: string[] = [];
  const read = (source: string, n: number) =>
    heldInFlight(source, () => {
      started.push(`${source}${n}`);
      return new Promise<void>((resolve) => going.push(resolve));
    });
  for (let n = 1; n <= 6; n++) void read("a", n);
  void read("b", 1);
  await Promise.resolve();
  expect(started).toEqual(["a1", "a2", "a3", "a4", "b1"]);
  going.shift()!();
  await vi.advanceTimersByTimeAsync(0);
  expect(started, "in the order asked").toEqual(["a1", "a2", "a3", "a4", "b1", "a5"]);
  going.shift()!();
  await vi.advanceTimersByTimeAsync(0);
  expect(started.at(-1)).toBe("a6");
});


test("L pauses a watch whose source does not answer, and the control says Paused, and that the source did not answer", async () => {
  watch.show(true);
  watch.start();
  await land("failed");
  expect(liveWords(watch, "Harbour yard", Date.now()).word).toBe("No answer");
  watch.toggle();
  const words = liveWords(watch, "Harbour yard", Date.now());
  expect(words.word).toBe("Paused");
  expect(words.title).toBe("Harbour yard did not answer the last read. Not reading by itself. Press L to go on, R to read once.");
});
