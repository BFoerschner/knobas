/**
 * A page table's chip and span cells over the fake backend (spec #2939, #2941): the yard's *Lane and flow* chip in two
 * parts with its count, a press on it opening its address and a gone one leading nowhere; the *Run* column drawn on one
 * scale, a running span reaching to now and moving on, and a loop's span in pieces.
 */
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { advanceWatch, cells, drawnRows, fakeClock, headers, lines, openPage, press, rowOf, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** Where the yard's chip and span columns stand among the drawn cells. */
const chipOf = (key: string) => {
  const row = rowOf(key);
  return row === undefined ? null : (cells(row)[headers().indexOf("Lane and flow")]?.querySelector<HTMLElement>(".tf-cchip") ?? null);
};
const spanOf = (key: string) => {
  const row = rowOf(key);
  return row === undefined ? null : (cells(row)[headers().indexOf("Run")]?.querySelector<HTMLElement>(".tf-span[role=img]") ?? null);
};
/** What a span says to a reader, on hover and to a screen reader: when it ran, or that it runs, and in how many passes. */
const spanSays = (key: string): string => spanOf(key)?.getAttribute("aria-label") ?? "";
/**
 * A span's bar as drawn: its left edge and its right one, in percent of the column's scale, a loop's from its first piece
 * to its last. They are read as the stylesheet is handed them: the bar says them in no word, and no stylesheet is drawn
 * under test to measure it by.
 */
const barOf = (key: string) => {
  const pieces = [...(spanOf(key)?.querySelectorAll<HTMLElement>("i") ?? [])];
  const edge = (piece: HTMLElement | undefined, name: string) => Number.parseFloat(piece?.style.getPropertyValue(name) ?? "");
  const last = pieces.at(-1);
  return { left: edge(pieces[0], "--tf-span-left"), right: edge(last, "--tf-span-left") + edge(last, "--tf-span-width"), running: / to now, running(, |$)/.test(spanSays(key)) };
};
const parts = (chip: Element | null) => [...(chip?.children ?? [])].map(text);

test("a chip reads its context, then its name and count, and a press opens its address while a gone one leads nowhere", async () => {
  await openPage(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(headers()).toContain("Lane and flow");

  const reefer = chipOf("reefer-89806319");
  expect(reefer?.tagName).toBe("A");
  expect(parts(reefer)).toEqual(["Reefer lane", "›", "Discharge"]);
  // The quiet context and the name are told apart by a rule and their weight, not colour alone (both the stylesheet's);
  // the mark between them is said to a screen reader alone (#2976).
  expect(reefer!.children[1]!.className).toBe("tf-sr");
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
  // A row with no tone of its own: the running bar is in the tone of a step that runs, the ended one in the quiet ink.
  expect(spanOf("reefer-89806319")!.classList.contains("tf-span-info")).toBe(true);
  // The newest transfer that ended: it ended before now.
  const ended = drawnRows()
    .map((row) => lines(cells(row)[1])[0]!)
    .find((key) => spanOf(key) !== null && !barOf(key).running)!;
  const done = barOf(ended);
  expect(done.right).toBeLessThan(100);

  // The count that walked its twelve passes is drawn in twelve pieces.
  expect(spanSays("rail-89806299")).toMatch(/, 12 passes$/);
  expect(spanOf("rail-89806299")!.querySelectorAll("i")).toHaveLength(12);
  expect(spanOf(ended)!.querySelectorAll("i"), "one with no loop is one bar").toHaveLength(1);
  expect(spanOf(ended)!.className).toBe("tf-span");

  // A minute on, the running span still reaches to now, and the ended one stands smaller on the longer scale.
  await advanceWatch(60_000);
  await until(() => barOf(ended).right < done.right - 0.5, "the ended span never shrank as the scale grew");
  expect(barOf("reefer-89806319").right).toBeCloseTo(100, 5);
  expect(spanOf("reefer-89806319")?.getAttribute("title")).toMatch(/to now, running$/);
});

test("an instant column whose grain is second says each time to the second, and one without says the minute (#2976)", async () => {
  // Earlier today on the tests' pinned clock (`test-clock.ts`), so neither cell names a day.
  const when = new Date(Date.now() - 1_000);
  when.setHours(9, 5, 7, 250);
  const at = when.toISOString();
  const view: SourceView = {
    actions: [],
    sections: [{ id: "page", title: "Log", count: null, deferred: false, blocks: [
      { type: "page_head", crumbs: [], title: "Log", chip: null, tone: null, sub: null, facts: [], actions: [] },
      { type: "table", empty: "Nothing logged.", no_match: null,
        columns: [{ label: "Logged", kind: "instant", width: null, grain: "second" }, { label: "Read", kind: "instant", width: null }],
        rows: [{ key: "1", path: null, actions: [], cells: [{ type: "instant", at }, { type: "instant", at }] }] },
    ] }],
  };
  await openPage(`${YARD}/log`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => drawnRows().length === 1, "the log never drew");
  expect(cells(drawnRows()[0]!).map(text)).toEqual(["09:05:07", "09:05"]);
});

test("an instant column fits yesterday and older days to its declared width and puts the full instant in title (#2936)", async () => {
  // Pin to Wednesday 2026-12-16 13:15 local time, so yesterday is Tue 15 Dec.
  fakeClock(new Date(2026, 11, 16, 13, 15, 0).getTime());
  const localIso = (year: number, month: number, day: number, hour: number, min: number, sec = 0) =>
    new Date(year, month, day, hour, min, sec).toISOString();
  const yesterday = localIso(2026, 11, 15, 20, 15, 9);
  const olderYear = localIso(2025, 8, 28, 16, 40, 5);
  const view: SourceView = {
    actions: [],
    sections: [{ id: "page", title: "History", count: null, deferred: false, blocks: [
      { type: "page_head", crumbs: [], title: "History", chip: null, tone: null, sub: null, facts: [], actions: [] },
      { type: "table", empty: "Nothing.", no_match: null,
        columns: [
          { label: "Started", kind: "instant", width: { type: "pixels", px: 84 } },
          { label: "Saved", kind: "instant", width: { type: "pixels", px: 64 } },
          { label: "Logged", kind: "instant", width: { type: "pixels", px: 84 }, grain: "second" },
          { label: "Wide", kind: "instant", width: null },
        ],
        rows: [
          { key: "yest", path: null, actions: [], cells: [{ type: "instant", at: yesterday }, { type: "instant", at: yesterday }, { type: "instant", at: yesterday }, { type: "instant", at: yesterday }] },
          { key: "old", path: null, actions: [], cells: [{ type: "instant", at: olderYear }, { type: "instant", at: olderYear }, { type: "instant", at: olderYear }, { type: "instant", at: olderYear }] },
        ] },
    ] }],
  };
  await openPage(`${YARD}/history`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => drawnRows().length === 2, "the history table never drew");

  const [yestRow, oldRow] = drawnRows();
  expect(cells(yestRow!).map(text)).toEqual(["Tue 20:15", "15 Dec", "Tue 20:15", "yesterday 20:15"]);
  expect(cells(yestRow!).map((c) => c.querySelector("time")?.getAttribute("title"))).toEqual([
    "yesterday 20:15",
    "yesterday 20:15",
    "yesterday 20:15:09",
    "yesterday 20:15",
  ]);
  expect(cells(oldRow!).map(text)).toEqual(["28 Sep '25", "28 Sep", "28 Sep '25", "28 Sep 2025"]);
  expect(cells(oldRow!).map((c) => c.querySelector("time")?.getAttribute("title"))).toEqual([
    "28 Sep 2025 16:40",
    "28 Sep 2025 16:40",
    "28 Sep 2025 16:40:05",
    "28 Sep 2025 16:40",
  ]);
});
