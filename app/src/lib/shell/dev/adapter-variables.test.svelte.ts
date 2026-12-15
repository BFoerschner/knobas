/**
 * A *values by step* block over the fake (#2862): a transfer's *Variables* tab draws a row a name and a column a step, a
 * value where a step set or changed it and a line while it holds. A pass of a loop is one column, a windowed one says
 * what it covers, and under the watch columns and writes join without moving what is drawn.
 */
import { expect, test, vi } from "vitest";

import { COUNTED, LONG, STOPPED_COUNT, walkOn } from "./fake/views/adapter-page";
import { advanceWatch, atStep, fakeClock, key, openPage, openSliding, openVariables, pickedViews, press, reads, said, shown, slidingValues, text, timeline, until, usePageHarness, valueDialog, valuesGrid, valuesViews, viewPicked, withValues, wrote, YARD } from "./page-harness";

usePageHarness();

/** A done *Load*, which keeps a start state, a done and a running *Discharge*, which keep none. */
const [LOAD, DISCHARGE, RUNNING] = ["feeder-89806315", "reefer-89806316", "reefer-89806319"] as const;

/** The same of another transfer, from the one shown. */
async function nextVariables(key: string): Promise<void> {
  const left = valuesGrid.element();
  location.hash = `${YARD}/transfer/${key}?tab=variables`;
  await until(() => valuesGrid.element() !== null && valuesGrid.element() !== left, "the next grid never drew");
}

test("a transfer's variables are a row a name, its own first, and a column a step, a value where a step set it and a line while it holds", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  const { columns, rows } = valuesGrid();
  expect(columns).toEqual(["Name", "Start", "Pick", "Lift", "Lash", "Seal", "Sail*"]);
  expect(rows.map(({ name, line }) => [name, line])).toEqual([
    ["bay", ""], ["carrier", ""], ["container", ""], ["desadvOut", ""], ["instructions", ""], ["invoiceOut", ""], ["ordersOut", ""], ["status", ""], ["statusIn", ""],
    ["crane", "local to Lift"], ["rods", "local to Lash"],
  ]);
  expect(valuesGrid.row("carrier")).toEqual(["Nordhafen Feeder", "holds", "holds", "holds", "holds", "holds"]);
  // Sail is walked and the transfer done at it: two writes in one column, the last one drawn.
  expect(valuesGrid.row("status")).toEqual(["booked", "picking", "lifting", "lashing", "sealing", "done 2×"]);
  expect(valuesGrid.row("statusIn")).toEqual(["", "statusIn m1", "holds", "holds", "holds", "statusIn · written again m5"]);
});

test("a local name is gone with its step: its line ends in a mark, and a flow with no start state has no Start column", async () => {
  await openVariables(DISCHARGE, viewPicked("grid"));
  expect(valuesGrid().columns).toEqual(["Name", "Berth", "Unlash", "Lift", "Stack*"]);
  expect(valuesGrid.row("crane")).toEqual(["", "", "STS-04", "gone"]);
  expect(valuesGrid.cell("crane", "Stack").title).toBe("Gone here. It was STS-04.");
  const dashed = [...valuesGrid.element()!.querySelectorAll("tbody.tf-vbs-local th[scope=row] button")].map(text);
  expect(dashed, "the rows drawn dashed").toEqual(["crane", "gang"]);
});

test("a loop has a column a pass, and the pass it stopped in is marked in its tone", async () => {
  await openVariables(STOPPED_COUNT, viewPicked("grid"));
  expect(valuesGrid().columns).toEqual(["Name", "Open", "B01", "B02", "B03*"]);
  const drawn = [...valuesGrid.element()!.querySelectorAll("thead th")].slice(1).map((th) => [...th.classList].find((name) => /-(ok|err|warn|info|muted)$/.test(name))?.replace(/^.*-/, ""));
  expect(drawn).toEqual(["ok", "ok", "ok", "err"]);
  const focus = [...valuesGrid.scroller().querySelectorAll(".tf-vbs-on, .tf-vbs-band")];
  expect(focus.map((node) => node.classList.contains("tf-vbs-err")), "its header, and the column under it").toEqual([true, true]);
  // Set at Scan and gone at Compare, in each pass; the one of Compare goes in the next pass, which sets its own.
  expect(valuesGrid.row("reader").map((cell) => cell.replace(/^RDR-\d/, "RDR"))).toEqual(["", "RDR gone", "RDR gone", "RDR gone"]);
  expect(valuesGrid.row("expected").map((cell) => cell.replace(/\d+$/, "N"))).toEqual(["", "N", "gone N", "gone N"]);

  await nextVariables(COUNTED);
  expect(valuesGrid().columns).toEqual(["Name", "Open", ...Array.from({ length: 12 }, (_, n) => `B${String(n + 1).padStart(2, "0")}`), "Close*"]);
});

test("opened from another step the block opens there, and the column it stopped in keeps its tone", async () => {
  await openPage(`${YARD}/transfer/${STOPPED_COUNT}?entry=3&tab=trace`, (handlers) => ({ ...pickedViews(handlers), page_values_view: () => null }));
  await until(() => timeline().length > 0, "the trace never drew");
  press([...shown()!.querySelectorAll("a")].find((a) => text(a) === "Variables")!);
  await until(() => valuesGrid().columns.length > 0, "the grid never drew");
  expect(location.hash, "the step picked on Trace stays in the address").toContain("entry=3");
  // Entry 3 is in the first pass, and the count stopped in the third.
  expect(valuesGrid().columns).toEqual(["Name", "Open", "B01", "B02", "B03*"]);
  expect(valuesGrid.scroller().querySelector(".tf-vbs-band")!.classList.contains("tf-vbs-err")).toBe(true);
  valuesViews.show("At a step");
  expect(atStep.picked()).toBe("B01");
  expect(atStep.stands()).toBe("B03");
});

test("over an earlier part of a trace no column is where the transfer stopped", async () => {
  await openPage(`${YARD}/transfer/${LONG}?from=0&tab=variables`, (handlers) => viewPicked("grid")(pickedViews(handlers)));
  await until(() => valuesGrid().columns.length > 0, "the grid never drew");
  expect(text(shown())).toContain("Showing entries 0 to 499 of 527.");
  expect(valuesGrid().columns.filter((column) => column.endsWith("*"))).toEqual([]);
  expect(valuesGrid.scroller().querySelector(".tf-vbs-band")).toBeNull();
  valuesViews.show("At a step");
  expect([atStep.picked() !== "", atStep.stands()]).toEqual([true, ""]);
});

test("a value the adapter cut says so, and one longer than a line stands on one, whole on hover", async () => {
  await openVariables(STOPPED_COUNT, viewPicked("grid"));
  const list = valuesGrid.cell("packingList", "Open");
  expect(text(list)).toMatch(/^00001;.* cut$/);
  expect(text(list).length, "a cell draws a line of it").toBeLessThan(300);
  expect(list.title).toContain("(cut by the source)");
  await nextVariables(LOAD);
  expect(valuesGrid.cell("instructions", "Start").title).toContain("customs inspection booked at the gate.");
});

test("a windowed block says which entries it covers, and begins with what was held before them", async () => {
  await openVariables(LONG, viewPicked("grid"));
  const { columns } = valuesGrid();
  expect(columns).toHaveLength(127);
  expect(columns.slice(0, 3)).toEqual(["Name", "Before entry 27", "6"]);
  expect(columns.at(-1)).toBe("130*");
  expect(text(shown())).toContain("Showing entries 27 to 526 of 527.");
  expect(valuesGrid.row("container")[0]).toMatch(/^[A-Z]{4} \d+$/);
  // Let go at Place and set anew at Weigh, in one pass.
  const gross = valuesGrid.cell("gross", "130");
  expect(text(gross)).toMatch(/^gone \d+ kg$/);
  expect(gross.classList.contains("tf-vbs-chg"), "a new value is no change").toBe(false);
  await nextVariables(LOAD);
  expect(text(shown())).not.toContain("Showing entries");
});

test("a message opens in the value dialog with the way to its address, and a step's header the trace at its entry", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  const messages = `${YARD}/transfer/${LOAD}?message=${LOAD}-m1&tab=messages`;
  press(valuesGrid.cell("statusIn", "Pick").querySelector("button.tf-chip")!);
  expect(valueDialog()?.title).toBe("statusIn m1");
  expect(valueDialog.element()!.querySelector("a.tf-btn")?.getAttribute("href")).toBe(messages);
  key("Escape");
  press([...valuesGrid.element()!.querySelectorAll("thead a")].find((a) => text(a) === "Lift")!);
  await until(() => location.hash === `${YARD}/transfer/${LOAD}?entry=1&tab=trace`, "the header opened nothing");
});

test("under the watch a running transfer's grid gains columns and writes, and what is drawn stays where it is", async () => {
  fakeClock();
  await openVariables(RUNNING, viewPicked("grid"));
  const before = valuesGrid().columns.map((name) => name.replace("*", ""));
  const status = valuesGrid.cell("status", "Berth");
  valuesGrid.scroller().scrollLeft = 40;
  walkOn(1);
  reads.length = 0;
  await advanceWatch(2_000);
  await until(() => valuesGrid().columns.length > before.length, "no column joined");
  expect(reads).toHaveLength(1);
  const after = valuesGrid().columns;
  expect(after.slice(0, before.length)).toEqual(before);
  expect(after.at(-1), "the column it stands in").toMatch(/\*$/);
  expect(valuesGrid.cell("status", "Berth") === status, "the drawn cells stay").toBe(true);
  expect(valuesGrid.row("status").at(-1), "its write joined").not.toBe("holds");
  expect(valuesGrid.scroller().scrollLeft).toBe(40);
});

/** A running item's values over a window of `many` passes of one entry each, the newest `last`. */
const sliding = (last: number, many = 40) => slidingValues(last, many, 1, (n) => [wrote("box", n, { after: said(`box ${n}`) })]);

test("a wide grid opens with its focus in view, and as its window slides on the columns in view stay where they are", async () => {
  // jsdom lays nothing out: the box is as wide as the page gives it on a small window.
  const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(900);
  try {
    fakeClock();
    let n = 0;
    // Each read finds the window three passes on.
    await openSliding(() => sliding(500 + 3 * n++), viewPicked("grid"));
    await until(() => valuesGrid().columns.at(-1) === "500*", "the grid never drew");
    const opened = valuesGrid.scroller().scrollLeft;
    // The names' 230 px, the column before's 148 and 40 of 104, less the 900 the box shows.
    expect(opened).toBe(230 + 148 + 40 * 104 - 900);
    await advanceWatch(2_000);
    await until(() => valuesGrid().columns.at(-1) === "503*", "the next read never landed");
    expect(valuesGrid.scroller().scrollLeft, "three columns went at its start").toBe(opened - 3 * 104);
  } finally {
    width.mockRestore();
  }
});

test("a grid at its end that loses a column keeps the others where they are", async () => {
  const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(900);
  // A browser holds a scroll to the end of what is drawn, which jsdom doesn't.
  let left = 0;
  const end = () => [...valuesGrid.scroller().querySelectorAll("col")].reduce((sum, col) => sum + Number(col.getAttribute("width") ?? 0), 0) - 900;
  const scroll = vi.spyOn(Element.prototype, "scrollLeft", "get").mockImplementation(() => (left = Math.min(left, end())));
  const scrolled = vi.spyOn(Element.prototype, "scrollLeft", "set").mockImplementation((to) => void (left = to));
  try {
    fakeClock();
    let many = 40;
    await openSliding(() => sliding(500, many--), viewPicked("grid"));
    await until(() => valuesGrid().columns.length === 42, "the grid never drew");
    const opened = left;
    expect(opened).toBe(end());
    await advanceWatch(2_000);
    await until(() => valuesGrid().columns.length === 41, "the next read never landed");
    expect(left).toBe(opened - 104);
    expect(left).toBe(end());
  } finally {
    for (const spy of [width, scroll, scrolled]) spy.mockRestore();
  }
});

test("a window in which no name held a value says it is a window", async () => {
  await openSliding(() => withValues(sliding(526, 500), { writes: [], before: undefined }));
  await until(() => text(shown()).includes("No values are recorded."), "it never said so");
  expect(text(shown())).toContain("Showing entries 27 to 526 of 527.");
});

test("values that stood before anything happened are drawn, and a block that holds none says so", async () => {
  const started = (names: string[]) => ({ label: "Start", values: names.map((name) => ({ name, value: said("set") })) });
  fakeClock();
  let read = 0;
  await openSliding(() => withValues(sliding(0, 1), { columns: [], writes: [], focus: undefined, window: undefined, before: started(read++ === 0 ? [] : ["carrier"]) }));
  await until(() => text(shown()).includes("No values are recorded."), "it never said so");
  expect(valuesGrid.element()).toBeNull();
  await advanceWatch(2_000);
  await until(() => valuesGrid.element() !== null, "the start state never drew");
  expect(valuesGrid()).toEqual({ columns: ["Name", "Start"], rows: [{ name: "carrier", line: "", cells: ["set"] }] });
});
