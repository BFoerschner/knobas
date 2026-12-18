/**
 * A running sync seen from outside its settings (#3004), over the whole app: the status bar, the source's row in the
 * adapter page's rail, the page during a first sync, and the source's own settings page. A sync over within 400 ms draws
 * nothing, and what stood before a bar stands the same with it and after it.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import { endFakeSync, startFakeSync } from "./fake/sources";
import { advanceWatch, fakeClock, openPage, openYard, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

const footer = () => document.querySelector<HTMLElement>("footer.tf-status")!;
const footBar = () => footer().querySelector<HTMLElement>(":scope > .tf-prog [role=progressbar]");
const railRow = (id: string) => document.querySelector<HTMLElement>(`.tf-kept:not([hidden]) .tf-prl-row[data-key="${id}"]`)!;
const rowBar = (id: string) => railRow(id).querySelector<HTMLElement>(":scope > .tf-prog [role=progressbar]");
const bars = () => document.querySelectorAll(".tf-prog").length;

/** `el`'s markup without any bar in it: what a bar may not change. */
function without(el: Element): string {
  const copy = el.cloneNode(true) as Element;
  for (const bar of copy.querySelectorAll(".tf-prog")) bar.remove();
  return copy.innerHTML.replace(/<!--[\s\S]*?-->/g, "");
}

test("a sync over within 400 ms draws no bar anywhere", async () => {
  await openYard();
  startFakeSync("a-yard");
  await advanceWatch(350);
  expect(bars()).toBe(0);
  endFakeSync("a-yard");
  await advanceWatch(1_000);
  expect(bars()).toBe(0);
});

test("a longer sync draws its bar in the rail and the status bar, and nothing in the row changes as it comes or goes", async () => {
  await openYard();
  const row = without(railRow("a-yard"));
  startFakeSync("a-yard");
  await advanceWatch(400);

  for (const bar of [rowBar("a-yard"), footBar()]) {
    expect(bar?.getAttribute("aria-valuenow")).toBe("120");
    expect(bar?.getAttribute("aria-valuemax")).toBe("300");
  }
  expect(rowBar("a-yard")!.getAttribute("aria-label")).toBe("Syncing Harbour yard");
  expect(rowBar("b-quay")).toBeNull();
  expect(without(railRow("a-yard"))).toBe(row);
  // No words of their own in a row or the status bar: the track alone.
  expect(railRow("a-yard").querySelector(".tf-prog-n")).toBeNull();

  endFakeSync("a-yard");
  flushSync();
  expect(bars()).toBe(0);
  expect(without(railRow("a-yard"))).toBe(row);
});

test("two sources at once are one line and one bar for their sum, and a bar in each row", async () => {
  await openYard();
  startFakeSync("a-yard");
  startFakeSync("b-quay");
  await advanceWatch(400);

  expect(text(footer().querySelector(".tf-healthy > .tf-now"))).toMatch(/^2 syncing/);
  expect(footer().querySelectorAll(".tf-prog")).toHaveLength(1);
  expect(footBar()!.getAttribute("aria-valuenow")).toBe("240");
  expect(footBar()!.getAttribute("aria-valuemax")).toBe("600");
  expect(rowBar("a-yard")).not.toBeNull();
  expect(rowBar("b-quay")).not.toBeNull();

  endFakeSync("a-yard");
  flushSync();
  expect(rowBar("a-yard")).toBeNull();
  expect(footBar()!.getAttribute("aria-valuemax")).toBe("300");
});

test("the status bar's line keeps the words it had, unseen, under a sync's, so what follows it stays put", async () => {
  await openYard();
  const line = () => footer().querySelector<HTMLElement>(":scope > .tf-healthy")!;
  const before = text(line());
  startFakeSync("jira");
  flushSync();
  const room = line().cloneNode(true) as HTMLElement;
  expect(text(room.querySelector(".tf-now"))).toMatch(/^1 syncing/);
  room.querySelector(".tf-now")!.remove();
  expect(text(room)).toBe(before);
});

test("what a source's last sync left out stays on its page while the next one runs", async () => {
  fakeClock();
  await openPage("#/settings/source/jira");
  const said = () => text(document.querySelector(".tf-stg-said"));
  await until(() => said() !== "", "the line on what was left out never drew");
  const before = said();
  startFakeSync("jira");
  await advanceWatch(400);
  expect(document.querySelector(".tf-stg-subline > .tf-prog")).not.toBeNull();
  expect(said()).toBe(before);
});

test("a first sync is known to be long, so its bars draw at once", async () => {
  await openYard();
  startFakeSync("a-yard", true);
  flushSync();
  expect(rowBar("a-yard")).not.toBeNull();
  expect(footBar()).not.toBeNull();
});

test("a page with nothing to draw yet says how far its source's first sync is, last on the page, until its view draws", async () => {
  fakeClock();
  let answer: (() => void) | null = null;
  const held = new Promise<void>((resolve) => (answer = resolve));
  await openPage(YARD, (handlers) => ({
    ...handlers,
    page_held: () => null,
    page_view: async (args) => {
      await held;
      return handlers["page_view"]!(args);
    },
  }));
  startFakeSync("a-yard", true);
  await advanceWatch(399);
  const body = () => document.querySelector<HTMLElement>(".tf-kept:not([hidden]) .tf-full")!;
  expect(body().querySelector(".tf-prog")).toBeNull();
  await advanceWatch(1);
  expect(text(body().querySelector(".tf-prog-n"))).toBe("First sync of Harbour yard · 120 of 300 projects · 1,240 items · 1m 23s");
  expect(body().lastElementChild?.classList.contains("tf-prog")).toBe(true);

  answer!();
  await until(() => document.querySelector(".tf-kept:not([hidden]) .tf-vt") !== null, "the yard never drew");
  expect(body().querySelector(".tf-prog")).toBeNull();
  // The sync goes on, and the rail still says so.
  expect(rowBar("a-yard")).not.toBeNull();
});

test("a source's settings page draws the run in the header line's own cell, with its words", async () => {
  fakeClock();
  await openPage("#/settings/source/a-yard");
  const cell = () => document.querySelector<HTMLElement>(".tf-stg-h .tf-stg-subline");
  await until(() => cell() !== null, "the source's page never drew");
  const line = text(cell());
  startFakeSync("a-yard");
  await advanceWatch(400);

  expect(text(cell()!.querySelector(".tf-prog-n"))).toBe("120 of 300 projects · 1,240 items · 1m 23s");
  // The line stays in the cell, so its height holds.
  expect(cell()!.firstElementChild?.tagName).toBe("P");
  endFakeSync("a-yard");
  flushSync();
  expect(cell()!.querySelector(".tf-prog")).toBeNull();
  expect(text(cell())).toBe(line);
});
