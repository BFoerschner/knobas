/**
 * The adapter page over the fake backend (spec #2784, #2788): the fixture's page opened at an address draws its table,
 * and a pill narrows it through the address. The harness is `page-harness.ts`; the slice's later tests sit on it.
 */
import { expect, test } from "vitest";

import { advanceWatch, cells, drawnRows, fakeClock, headers, lines, openPage, pill, pills, press, reads, text, title, until, usePageHarness, NOON, YARD } from "./page-harness";

usePageHarness();

/** The Transfer column's first line, row by row: the transfer's key as the reader sees it. */
const transfers = () => drawnRows().map((row) => lines(cells(row)[1])[0]);

test("the yard opened at its address lists its transfers, and the watch reads again and counts a running one on", async () => {
  fakeClock();
  await openPage(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(Date.now(), "the clock held still while the page drew").toBe(NOON);
  expect(title()).toBe("Yard Failed");
  expect(headers()).toEqual(["", "Transfer", "Container", "Lane and flow", "Step", "At", "Bay", "Seal and gang", "Run", "Took", "Links", "Actions"]);
  expect(reads).toEqual(["a-yard "]);
  const took = () => cells(drawnRows()[0]!)[9];
  expect(lines(cells(drawnRows()[0]!)[1])).toEqual(["reefer-89806319", "Reefer lane"]);
  expect(text(cells(drawnRows()[0]!)[2])).toBe("QWRU 1234567");
  expect(text(cells(drawnRows()[0]!)[3]?.querySelector(".tf-cchip-name"))).toBe("Discharge");
  expect(text(took())).toBe("20s");

  await advanceWatch(65_000);
  await until(() => text(took()) === "1m 25s", "the running transfer's time never counted on");
  expect(reads, "the watch read the yard again every 5 s").toEqual(Array(14).fill("a-yard "));
});

test("a pill changes the address, and the narrowed table is drawn", async () => {
  await openPage(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(pills()).toEqual(["Running 3", "Waiting 4", "Failed 1", "Paused 1", "Done 30"]);

  press(pill("Failed"));
  await until(() => drawnRows().length === 1, "the failed pill never narrowed the table");
  expect(location.hash).toBe(`${YARD}?state=failed`);
  expect(reads.at(-1)).toBe("a-yard ?state=failed");
  expect(transfers()).toEqual(["rail-89806311"]);
  expect(pills().filter((one) => one.endsWith("*"))).toEqual(["Failed 1*"]);
});

test("a wait stuck under the fake clock holds the clock still, and fails in its own words before the test's time is up", { timeout: 2_000 }, async () => {
  fakeClock();
  const stuck = await until(() => false, "the table never drew").catch((e: unknown) => e as Error);
  expect(stuck?.message).toMatch(/^the table never drew\nwaits so far \(test started \d+ ms ago\):\n {2}1\. the table never drew: \d+ ms, \d+ polls \(TIMED OUT\)$/);
  expect(Date.now()).toBe(NOON);
});
