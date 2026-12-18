/**
 * The grid of a *values by step* block with far more columns than its box shows (#2868), over the fake: the transfer of
 * 527 trace entries, whose block holds 125 passes. Only the columns in view and some past them are drawn, and nothing a
 * reader does can tell: the widths, the count a screen reader says, the focus, a selection and a press are as before.
 *
 * jsdom lays nothing out, so the box is 900 px wide here, and its columns stand where `values-grid.ts` says.
 */
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";

import { LONG } from "./fake/views/adapter-page";
import { advanceWatch, fakeClock, openSliding, openVariables, press, said, shown, slidingValues, text, until, usePageHarness, valueDialog, valuesGrid, viewPicked, wrote } from "./page-harness";

usePageHarness();

/** The names' column, the one before the first and a pass', in px: the passes' labels are up to three characters. */
const [NAMES, BEFORE, PASS] = [230, 148, 104];
const BOX = 900;
let width: { mockRestore(): void };
beforeEach(() => {
  width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(BOX);
});
afterEach(() => {
  getSelection()?.removeAllRanges();
  width.mockRestore();
});

/** The passes drawn, as numbers: pass 6 is the first of the block's and 130 its last. */
const passes = () => valuesGrid().columns.map((words) => Number(words.replace("*", ""))).filter((n) => n > 0);
/** Scrolls the grid so that pass `n` is the first one beside the names, as a reader does. */
async function scrollTo(n: number): Promise<void> {
  valuesGrid.scroller().scrollLeft = BEFORE + (n - 6) * PASS;
  valuesGrid.scroller().dispatchEvent(new Event("scroll"));
  await until(() => passes().includes(n), `pass ${n} never drew`);
}
/** The passes a box of {@link BOX} px shows from pass `n` on. */
const inView = (n: number) => Array.from({ length: Math.ceil((BOX - NAMES) / PASS) }, (_, i) => n + i);
const open = () => openVariables(LONG, viewPicked("grid"));

test("a wide grid draws the columns in view and some past them, at its newest end and wherever it is scrolled", async () => {
  await open();
  expect(passes().at(-1)).toBe(130);
  expect(passes().length, "what the box shows").toBeGreaterThanOrEqual(7);
  expect(passes().length).toBeLessThan(40);
  await scrollTo(60);
  expect(passes()).toEqual(expect.arrayContaining(inView(60)));
  expect(passes().length).toBeLessThan(40);
  await scrollTo(6);
  expect(valuesGrid().columns.slice(0, 4)).toEqual(["Name", "Before entry 27", "6", "7"]);
  expect(passes().length).toBeLessThan(40);
});

test("the grid is as wide as with every column drawn, each row as long, and the names stand in every one", async () => {
  await open();
  await scrollTo(60);
  const grid = valuesGrid.element()!;
  const widths = [...grid.querySelectorAll("col")].map((col) => Number(col.getAttribute("width") ?? 0));
  expect(widths.reduce((sum, one) => sum + one, 0)).toBe(NAMES + BEFORE + 125 * PASS);
  // The names', the one before the first, 125 passes and the room left over.
  for (const row of grid.querySelectorAll<HTMLTableRowElement>("thead tr, tbody tr")) {
    expect([...row.cells].reduce((sum, cell) => sum + cell.colSpan, 0), text(row)).toBe(128);
    expect(row.cells[0]!.matches("th.tf-vbs-n, .tf-vbs-g > th")).toBe(true);
  }
});

test("a screen reader hears of every column, and each one drawn says which it is", async () => {
  await open();
  expect(valuesGrid.count()).toBe(127);
  await scrollTo(60);
  expect(valuesGrid.count()).toBe(127);
  expect(valuesGrid().columns.map((words, n) => [words, valuesGrid.places()[n]])).toEqual(expect.arrayContaining([["Name", 1], ["60", 57], ["66", 63]]));
  for (const cell of valuesGrid.element()!.querySelectorAll("tbody td:not([aria-hidden])")) expect(cell.getAttribute("aria-colindex"), cell.outerHTML).not.toBeNull();
  // The room of the columns left out is none of its words.
  expect(valuesGrid().columns).not.toContain("");
});

test("a value set far out of view runs on as its line through the columns drawn", async () => {
  await open();
  await scrollTo(60);
  // Set before the window, so a line over every column of it.
  expect(text(valuesGrid.cell("container", "60"))).toBe("holds");
  expect(valuesGrid.cell("container", "66")).toBe(valuesGrid.cell("container", "60"));
  expect(valuesGrid.cell("container", "60").title).toMatch(/^Still /);
});

test("a column's link keeps the focus as the grid scrolls away from it, so the arrows go on scrolling", async () => {
  await open();
  await scrollTo(60);
  const link = [...valuesGrid.element()!.querySelectorAll<HTMLAnchorElement>("thead a")].find((a) => text(a) === "62")!;
  link.focus();
  await scrollTo(120);
  expect(document.activeElement).toBe(link);
  expect(passes()).toContain(62);
  expect(passes(), "the ones between are not drawn for it").not.toContain(90);
  expect(valuesGrid.places()[valuesGrid().columns.indexOf("62")]).toBe(59);
  link.blur();
  await scrollTo(60);
  await scrollTo(120);
  expect(passes()).not.toContain(62);
});

/** `Tab` (`⇧Tab` with `back`) pressed where the focus is: the page's half, before the browser moves it. */
const tab = (back = false) => document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: back, bubbles: true, cancelable: true }));
const links = () => [...valuesGrid.element()!.querySelectorAll<HTMLAnchorElement>("thead a")];

test("Tab from a column scrolled far away goes to the one beside it, not to the next one drawn", async () => {
  await open();
  await scrollTo(60);
  const link = links().find((a) => text(a) === "62")!;
  link.focus();
  await scrollTo(120);
  tab();
  expect(text(links()[links().indexOf(link) + 1])).toBe("63");
  tab(true);
  expect(text(links()[links().indexOf(link) - 1])).toBe("61");
});

test("⇧Tab from what comes after the grid finds its last stop, and the columns go again once the focus is elsewhere", async () => {
  await open();
  await scrollTo(6);
  const after = document.createElement("button");
  shown()!.append(after);
  after.focus();
  tab(true);
  expect(text(links().at(-1))).toBe("130");
  // The browser goes to the last stop, and a press elsewhere takes the focus out.
  links().at(-1)!.focus();
  await scrollTo(60);
  expect(passes()).toHaveLength(125);
  after.focus();
  await scrollTo(120);
  expect(passes().length).toBeLessThan(40);
});

test("Tab elsewhere on the page draws nothing more", async () => {
  await open();
  shown()!.querySelector<HTMLElement>("nav.tf-tabs a")!.focus();
  tab();
  expect(passes().length).toBeLessThan(40);
});

test("every column's link is reached by walking on from the one before, the scroll following the focus", async () => {
  await open();
  await scrollTo(6);
  const walked: string[] = [];
  valuesGrid.scroller().focus();
  for (let at: HTMLAnchorElement | undefined = links()[0]; at !== undefined; at = links()[links().indexOf(at) + 1]) {
    at.focus();
    walked.push(text(at));
    // The browser scrolls what `Tab` focuses into view.
    valuesGrid.scroller().scrollLeft = BEFORE + (Math.min(Number(text(at)), 124) - 6) * PASS;
    valuesGrid.scroller().dispatchEvent(new Event("scroll"));
    tab();
  }
  expect(walked).toEqual(Array.from({ length: 125 }, (_, n) => String(n + 6)));
});

test("words marked in a cell stay marked and drawn as the grid scrolls away, so they can still be copied", async () => {
  await open();
  await scrollTo(60);
  const value = valuesGrid.cell("box", "61").querySelector(".tf-vbs-v")!;
  getSelection()!.selectAllChildren(value);
  await scrollTo(120);
  expect(getSelection()!.toString()).toBe("61");
  expect(value.isConnected).toBe(true);
});

test("a selection over several rows holds every column, drawn or not before it, as a copy takes them", async () => {
  await open();
  await scrollTo(60);
  getSelection()!.selectAllChildren(valuesGrid.element()!);
  document.dispatchEvent(new Event("selectionchange"));
  await until(() => passes().length === 125, "the columns between were never drawn");
  getSelection()!.removeAllRanges();
  document.dispatchEvent(new Event("selectionchange"));
  await until(() => passes().length < 40, "the columns stayed drawn");
});

test("a press on a cell opens the dialog at the write that stands in it, wherever the grid is scrolled", async () => {
  await open();
  await scrollTo(60);
  press(valuesGrid.cell("box", "61"));
  const dialog = valueDialog()!;
  expect(dialog.title).toBe("box");
  expect(dialog.writes.find(([step]) => step!.endsWith("*"))?.[0]).toBe("61*");
});

test("a window that slides on under the watch draws the columns in view, and none is drawn blank", async () => {
  fakeClock();
  let n = 0;
  const sliding = (last: number) => slidingValues(last, 125, 1, (at) => [wrote("box", at, { after: said(`box ${at}`) })]);
  await openSliding(() => sliding(500 + 30 * n++), viewPicked("grid"));
  await until(() => passes().at(-1) === 500, "the grid never drew");
  valuesGrid.scroller().scrollLeft = BEFORE + 60 * PASS;
  valuesGrid.scroller().dispatchEvent(new Event("scroll"));
  // The window's first pass is 376, so 436 stands beside the names.
  await until(() => passes().includes(436) && !passes().includes(500), "the scroll drew nothing");
  await advanceWatch(2_000);
  await until(() => valuesGrid.scroller().scrollLeft === BEFORE + 30 * PASS, "the read never landed");
  expect(passes()).toEqual(expect.arrayContaining(inView(436)));
  expect(passes().length).toBeLessThan(40);
});

test("a window that slides on leaves the focus in the grid, though its place goes out of view", async () => {
  fakeClock();
  let n = 0;
  const sliding = (last: number) => slidingValues(last, 125, 1, (at) => [wrote("box", at, { after: { type: "file", file: { key: `m-${at}`, path: "Order/out" }, opens: { label: `m${at}`, path: "transfer/7", state: {} } } })]);
  await openSliding(() => sliding(500 + 30 * n++), viewPicked("grid"));
  await until(() => passes().at(-1) === 500, "the grid never drew");
  valuesGrid.scroller().scrollLeft = BEFORE + 60 * PASS;
  valuesGrid.scroller().dispatchEvent(new Event("scroll"));
  await until(() => passes().includes(436) && !passes().includes(500), "the scroll drew nothing");
  const chip = valuesGrid.cell("box", "438").querySelector<HTMLElement>("button.tf-chip")!;
  // jsdom tells a focus as a change of the selection too, a timer later, which a browser doesn't where no words are marked.
  const quiet = (event: Event) => event.stopImmediatePropagation();
  window.addEventListener("selectionchange", quiet, true);
  onTestFinished(() => window.removeEventListener("selectionchange", quiet, true));
  chip.focus();
  await advanceWatch(2_000);
  await until(() => valuesGrid.scroller().scrollLeft === BEFORE + 30 * PASS, "the read never landed");
  expect(valuesGrid.element()!.contains(document.activeElement)).toBe(true);
});

test("a grid made wider draws the columns that came into view", async () => {
  let resized: (() => void) | undefined;
  vi.stubGlobal("ResizeObserver", class {
    constructor(private readonly said: () => void) {}
    observe(el: Element) {
      if (el.matches(".tf-vbs-wrap")) resized = this.said;
    }
    unobserve() {}
    disconnect() {}
  });
  try {
    await open();
    await scrollTo(60);
    const before = passes().length;
    width.mockRestore();
    width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(2 * BOX);
    resized!();
    await until(() => passes().length > before, "nothing more was drawn");
    expect(passes()).toEqual(expect.arrayContaining(inView(60).concat(inView(67))));
  } finally {
    vi.unstubAllGlobals();
  }
});

test("a grid whose columns all fit draws each of them", async () => {
  width.mockRestore();
  width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(20_000);
  vi.stubGlobal("innerWidth", 20_000);
  try {
    await open();
    expect(passes()).toHaveLength(125);
  } finally {
    vi.unstubAllGlobals();
  }
});
