/**
 * The counts on a page's nav entry (#2741): held by the page's section, nothing drawn at zero, and read one at a time,
 * a burst of asks while a read is out making one read more, not one each.
 */
import { afterEach, expect, test } from "vitest";

import type { PageCounts } from "../../ipc/sources";
import { askCounts, countsWords, forgetCounts, holdCounts, navCounts, useCountsRead } from "./counts.svelte";

afterEach(() => forgetCounts());

const page = (role: string, warn: number, err: number): PageCounts => ({
  role,
  counts: [
    { tone: "warn", count: warn },
    { tone: "err", count: err },
  ],
});

test("the counts are held by the page's section, and a page with none waiting or failed draws nothing", () => {
  holdCounts([page("wasm-fixture:survey-desk", 3, 1), page("orchestra:integration", 0, 0)]);
  expect(navCounts("wasm-fixture.survey-desk")).toEqual({ warn: 3, err: 1 });
  expect(navCounts("orchestra.integration")).toBeNull();
  expect(navCounts("tickets")).toBeNull();
  holdCounts([{ role: "wasm-fixture:survey-desk", counts: [{ tone: "err", count: 2 }] }]);
  expect(navCounts("wasm-fixture.survey-desk"), "a tone the page does not count is zero").toEqual({ warn: 0, err: 2 });
});

test("the words say each count above zero", () => {
  expect(countsWords({ warn: 2, err: 1 })).toBe("2 wait for you, 1 failed");
  expect(countsWords({ warn: 1, err: 0 })).toBe("1 waits for you");
  expect(countsWords({ warn: 0, err: 4 })).toBe("4 failed");
});

test("asks while a read is out make one read after it, and nothing is read before the shell hands the read", async () => {
  askCounts();
  let reads = 0;
  const pending: ((pages: PageCounts[]) => void)[] = [];
  useCountsRead(() => {
    reads += 1;
    return new Promise((done) => pending.push(done));
  });
  askCounts();
  askCounts();
  askCounts();
  expect(reads, "one read out at a time").toBe(1);
  pending.shift()!([page("wasm-fixture:survey-desk", 1, 0)]);
  await Promise.resolve();
  await new Promise((done) => setTimeout(done, 0));
  expect(reads, "the asks while it was out made one read more").toBe(2);
  expect(navCounts("wasm-fixture.survey-desk")).toEqual({ warn: 1, err: 0 });
  pending.shift()!([page("wasm-fixture:survey-desk", 1, 2)]);
  await new Promise((done) => setTimeout(done, 0));
  expect(reads, "and no more").toBe(2);
  expect(navCounts("wasm-fixture.survey-desk")).toEqual({ warn: 1, err: 2 });
});
