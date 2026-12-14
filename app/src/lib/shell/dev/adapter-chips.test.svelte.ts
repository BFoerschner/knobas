/**
 * A page table's chip and span cells over the fake backend (spec #2939, #2941): the yard's *Lane and flow* chip in two
 * parts with its count, a press on it opening its address and a gone one leading nowhere; the *Run* column drawn on one
 * scale, a running span reaching to now and moving on, and a loop's span in pieces.
 */
import { expect, test } from "vitest";

import { advanceWatch, cells, drawnRows, fakeClock, headers, lines, openPage, press, rowOf, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** Where the yard's chip and span columns stand among the drawn cells. */
const chipOf = (key: string) => {
  const row = rowOf(key);
  return row === undefined ? null : (cells(row)[headers().indexOf("Lane and flow")]?.querySelector<HTMLElement>(".tf-cchip") ?? null);
};
const spanOf = (key: string) => {
  const row = rowOf(key);
  return row === undefined ? null : (cells(row)[headers().indexOf("Run")]?.querySelector<SVGElement>("svg") ?? null);
};
/** A span's bar as drawn: its left edge and its right one, in percent of the column's scale. */
const barOf = (key: string) => {
  const bar = spanOf(key)?.querySelector(".tf-vt-span-v");
  const x = Number(bar?.getAttribute("x"));
  return { left: x, right: x + Number(bar?.getAttribute("width")), running: bar?.classList.contains("tf-vt-span-run") === true };
};
const parts = (chip: Element | null) => [...(chip?.children ?? [])].map(text);

test("a chip reads its context, then its name and count, and a press opens its address while a gone one leads nowhere", async () => {
  await openPage(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(headers()).toContain("Lane and flow");

  const reefer = chipOf("reefer-89806319");
  expect(reefer?.tagName).toBe("A");
  expect(parts(reefer)).toEqual(["Reefer lane", "›", "Discharge"]);
  // The quiet context and the name are told apart by weight and a mark, not colour alone.
  expect(reefer?.querySelector(".tf-cchip-ctx")).not.toBeNull();
  expect(reefer?.querySelector(".tf-cchip-name")).not.toBeNull();
  // The count that walked its twelve passes: its flow's loop is said `×12`.
  const counted = chipOf("rail-89806299");
  expect(parts(counted)).toEqual(["Rail lane", "›", "Count", "×12"]);

  // A rail restow the yard no longer runs: its name kept, no context, and no link.
  const gone = chipOf("rail-89806317");
  expect(gone?.tagName).toBe("SPAN");
  expect(parts(gone)).toEqual(["no longer on the server", "›", "Restow"]);
  const before = location.hash;
  press(gone!);
  await Promise.resolve();
  expect(location.hash, "a gone chip leads nowhere, and the press is not the row's").toBe(before);

  press(reefer!);
  await until(() => location.hash === `${YARD}?scope=reefer`, `the chip never opened the lane: ${location.hash}`);
});

test("the span column draws every row on one scale, a running one reaching to now and moving on, and a loop in pieces", async () => {
  fakeClock();
  await openPage(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");

  const running = barOf("reefer-89806319");
  expect(running.running).toBe(true);
  expect(running.right).toBeCloseTo(100, 5);
  // The newest transfer that ended: it ended before now.
  const ended = drawnRows()
    .map((row) => lines(cells(row)[1])[0]!)
    .find((key) => spanOf(key) !== null && !barOf(key).running)!;
  const done = barOf(ended);
  expect(done.right).toBeLessThan(100);

  // The count that walked its twelve passes is drawn in twelve pieces.
  expect(spanOf("rail-89806299")?.querySelectorAll(".tf-vt-span-piece").length).toBe(12);

  // A minute on, the running span still reaches to now, and the ended one stands smaller on the longer scale.
  await advanceWatch(60_000);
  await until(() => barOf(ended).right < done.right - 0.5, "the ended span never shrank as the scale grew");
  expect(barOf("reefer-89806319").right).toBeCloseTo(100, 5);
  expect(text(spanOf("reefer-89806319")?.querySelector("title"))).toMatch(/to now, running$/);
});
