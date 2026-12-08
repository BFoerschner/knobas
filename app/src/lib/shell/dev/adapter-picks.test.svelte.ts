/**
 * Picking rows on the adapter page over the fake (spec #2784, #2799): a table whose rows carry a bulk-able action draws
 * a box on every row and one in its header. A box picks its row, the header's picks every drawn row, a shift-click picks
 * a range, `x` the focused row. `Esc` clears the picks before it does anything else, a filter changes clears them, a read
 * keeps them, and while one is picked new rows wait. Picks stay out of the address.
 */
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { joinYard } from "./fake/views/adapter-page";
import { advanceWatch, box, cells, drawnRows, fakeClock, headBox, headers, key, keyOn, lines, openPage, PAGE, pill, picked, press, rowOf, shiftPress, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The yard's first six transfers, newest first, as the fake answers them at noon. */
const FIRST = ["reefer-89806319", "feeder-89806318", "rail-89806317", "reefer-89806316", "feeder-89806315", "rail-89806314"];

/** The yard's columns, as `adapter-page.test.svelte.ts` reads them. */
const COLUMNS = ["", "Transfer", "Container", "Flow", "Step", "At", "Bay", "Manifest", "Started", "Took", "Actions"];

/** The Transfer column's first line, row by row. */
const transfers = () => drawnRows().map((row) => lines(cells(row)[1])[0]);

async function yard(change?: (handlers: Handlers) => Handlers) {
  fakeClock();
  await openPage(YARD, change);
  await until(() => drawnRows().length === 39, "the table never drew");
}

/** The fake's answer with no action marked bulk-able: a view as a component before 1.11.0 draws it. */
const noBulk = (handlers: Handlers): Handlers => stripping(() => true)(handlers);

/** The fake's answer with every `bulk` mark taken off while `strip()` says so, and each read counted in `reads`. */
const stripping =
  (strip: () => boolean, reads: { count: number } = { count: 0 }) =>
  (handlers: Handlers): Handlers => {
    const answer = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: async (args) => {
        reads.count += 1;
        const view = (await answer(args)) as SourceView | null;
        if (view === null || !strip()) return view;
        return JSON.parse(JSON.stringify(view, (name, value) => (name === "bulk" ? undefined : value))) as SourceView;
      },
    };
  };

test("a table whose rows carry a bulk-able action draws a box on every row and in its header, and one with none draws no column", async () => {
  await yard();
  expect(transfers().slice(0, 6)).toEqual(FIRST);
  expect(drawnRows().every((row) => box(row) !== null), "every row has a box, one with no action too").toBe(true);
  expect(headBox()).not.toBeNull();
  expect(picked()).toEqual([]);
  expect(headers()).toEqual(COLUMNS);
});

test("a table whose rows carry no bulk-able action draws no box", async () => {
  await yard(noBulk);
  expect(drawnRows().some((row) => box(row) !== null)).toBe(false);
  expect(headBox()).toBeNull();
  expect(headers(), "the other columns are as they were").toEqual(COLUMNS);
});

test("a box picks its row in the frame after the press, again unpicks it, and the address carries no pick", async () => {
  await yard();
  press(box(rowOf(FIRST[1]!))!);
  expect(picked()).toEqual([FIRST[1]]);
  expect(location.hash, "a pick opens no row and is not in the address").toBe(YARD);
  press(box(rowOf(FIRST[3]!))!);
  expect(picked()).toEqual([FIRST[1], FIRST[3]]);
  press(box(rowOf(FIRST[1]!))!);
  expect(picked()).toEqual([FIRST[3]]);
  expect(location.hash).toBe(YARD);
});

test("the header's box picks every drawn row, and pressed again clears them", async () => {
  await yard();
  press(box(rowOf(FIRST[2]!))!);
  expect(headBox()!.indeterminate, "some rows picked").toBe(true);
  press(headBox()!);
  expect(picked()).toEqual(transfers());
  expect(headBox()!.checked).toBe(true);
  press(headBox()!);
  expect(picked()).toEqual([]);
  expect(headBox()!.checked).toBe(false);
});

test("a shift-click picks the range from the box last pressed", async () => {
  await yard();
  press(box(rowOf(FIRST[1]!))!);
  shiftPress(box(rowOf(FIRST[4]!))!);
  expect(picked()).toEqual(FIRST.slice(1, 5));
  // Up the table too, from the same box.
  press(box(rowOf(FIRST[5]!))!);
  shiftPress(box(rowOf(FIRST[3]!))!);
  expect(picked()).toEqual(FIRST.slice(1, 6));
});

test("x picks the focused row, and again unpicks it", async () => {
  await yard();
  keyOn(rowOf(FIRST[2]!)!, "x");
  expect(picked()).toEqual([FIRST[2]]);
  expect(location.hash).toBe(YARD);
  keyOn(rowOf(FIRST[2]!)!, "x");
  expect(picked()).toEqual([]);
});

test("x on a row whose box has the focus picks that row", async () => {
  await yard();
  // A press on a box focuses it in Chrome; `x` then still picks the row it stands in.
  keyOn(box(rowOf(FIRST[4]!))!, "x");
  expect(picked()).toEqual([FIRST[4]]);
  keyOn(box(rowOf(FIRST[4]!))!, "x");
  expect(picked()).toEqual([]);
});

test("Esc clears the picks before anything else, and a second Esc does what it did before", async () => {
  await yard();
  press(box(rowOf(FIRST[0]!))!);
  press(box(rowOf(FIRST[1]!))!);
  key("Escape");
  expect(picked()).toEqual([]);
  expect(location.hash, "the first Esc only cleared the picks").toBe(YARD);
  key("Escape");
  expect(location.hash, "up to the page, as `Esc` on the yard goes").toBe(PAGE);
});

test("a filter change clears the picks, and a read that lands keeps them", async () => {
  const reads = { count: 0 };
  await yard(stripping(() => false, reads));
  press(box(rowOf(FIRST[0]!))!);
  press(box(rowOf(FIRST[2]!))!);
  const before = reads.count;
  await advanceWatch(10_000);
  await until(() => reads.count >= before + 2, "the watch never read twice");
  expect(picked(), "the watch read twice").toEqual([FIRST[0], FIRST[2]]);

  press(pill("Running"));
  await until(() => drawnRows().length === 3, "the running pill never narrowed the table");
  expect(picked()).toEqual([]);
  expect(location.hash, "the filter, and no pick").toBe(`${YARD}?state=running`);
});

test("while a row is picked new rows wait, and join once nothing is picked and the pointer is off the list", async () => {
  await yard();
  joinYard(1);
  press(box(rowOf(FIRST[3]!))!);
  await advanceWatch(5_000);
  await advanceWatch(5_000);
  expect(transfers().slice(0, 2), "the new rows wait while one is picked").toEqual(FIRST.slice(0, 2));
  expect(picked()).toEqual([FIRST[3]]);

  press(box(rowOf(FIRST[3]!))!);
  await until(() => transfers()[0] !== FIRST[0], "the waiting rows never joined once nothing was picked");
  expect(FIRST, "a new transfer leads").not.toContain(transfers()[0]);
});

test("a pick on a table that no longer draws boxes goes, and holds no new rows back", async () => {
  let strip = false;
  await yard(stripping(() => strip));
  joinYard(1);
  press(box(rowOf(FIRST[3]!))!);
  strip = true;
  await advanceWatch(5_000);
  await until(() => headBox() === null, "the boxes never went once no action was bulk-able");
  await advanceWatch(5_000);
  await until(() => !FIRST.includes(transfers()[0]!), "the new rows never joined once the pick went with its box");
});
