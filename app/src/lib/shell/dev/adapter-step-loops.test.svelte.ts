/**
 * A loop's passes under its step over the fake (spec #2939, #2946): a loop is one row that says how often it ran, its
 * bar in a piece a pass. Opened, it lists its passes as rows that fold the same way, one open at a time, each in the
 * address after its loop (`9/27`). `J` and `K` walk into an open loop's passes and back out. A loop that ran once opens
 * straight to its pass, one that found nothing to *Nothing.*, and a loop the window cuts says its passes' labels alone.
 */
import { afterEach, expect, test, vi } from "vitest";

import { COUNTED, LONG } from "./fake/views/adapter-page";
import { atStep, key, openStepByStep, openVariables, press, reads, shown, stepByStep, text, until, unfixedViews, usePageHarness, valuesGrid, valuesViews, viewPicked, YARD } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load*: its *Lash* is a loop that ran once, its *Seal* one that found nothing. */
const LOAD = "feeder-89806315";
/** The view state of the shown address. */
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");
/** The words of the drawn row named `name` (a step's number, a pass's label): its number, name, *Began* and *Took*. */
const rowWords = (name: string): string[] => {
  const rows = [...(stepByStep.element()?.querySelectorAll<HTMLElement>("tr.tf-sbs-row") ?? [])];
  return stepByStep()[rows.indexOf(stepByStep.row(name))]!;
};
/** The pieces of the bar on the row named `name`. */
const pieces = (name: string): number => stepByStep.row(name).querySelectorAll(".tf-sbs-span > i").length;

/** Presses `name` and waits until `open` is the open row (a step's number, a pass's label). */
async function walk(name: string, open: string | null): Promise<void> {
  key(name);
  await until(() => stepByStep.open() === open, `${name} never opened ${String(open)}: ${String(stepByStep.open())} is open`);
}

test("a loop is one row that says how often it ran, its bar in a piece a pass, and opened it lists its passes", async () => {
  await openStepByStep(COUNTED);
  expect(stepByStep().map(([number, name]) => `${number} ${name}`)).toEqual(["1* Open Start", "2 Count bays ×12 Subflow, once for each bay of the lane", "3 Close End"]);
  expect(pieces("2"), "a piece a pass").toBe(12);
  expect(pieces("1")).toBe(1);
  expect(stepByStep.passes(), "folded, no pass is listed").toEqual([]);

  reads.length = 0;
  await stepByStep.press("2");
  expect(stepByStep.passes()).toEqual(["B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08", "B09", "B10", "B11", "B12"]);
  expect(rowWords("B06")[1]).toBe("pass 6 of 12 B06");
  expect(rowWords("B06")[2], "a pass says when it began").toMatch(/^\+\d/);
  expect(stepByStep.groups(), "a loop of passes lists them, and opens none").toEqual([]);
  const loop = state().get("step")!;
  expect(loop).toMatch(/^\d+$/);

  // A pass opens to the same three groups as a step, and is in the address after its loop.
  await stepByStep.press("B03");
  expect(stepByStep.open()).toBe("B03");
  expect(state().get("step")).toMatch(new RegExp(`^${loop}/\\d+$`));
  const [passed] = stepByStep.groups();
  // The container passed in is the pass before's, drawn lighter (#2947).
  expect(passed).toEqual({ heading: "→ Passed in 2, 1 as in the pass before", values: [["unit", expect.any(String), "= $container"], ["pass", "3", "= position()"]] });
  // One pass is open at a time.
  await stepByStep.press("B05");
  expect(stepByStep.open()).toBe("B05");
  expect(stepByStep.element()?.querySelectorAll(".tf-sbs-open").length).toBe(1);
  expect(stepByStep.groups()[0]!.values[1]).toEqual(["pass", "5", "= position()"]);
  // A press on the open pass closes it to its loop, which still lists its passes.
  await stepByStep.press("B05", 1);
  expect(stepByStep.open()).toBe("2");
  expect(state().get("step")).toBe(loop);
  expect(stepByStep.passes()).toHaveLength(12);
  await new Promise((done) => setTimeout(done, 50));
  expect(reads, "the source is asked nothing").toEqual([]);
});

test("J and K walk into an open loop's passes and back out before going on to the next step", async () => {
  await openStepByStep(COUNTED);
  expect(stepByStep.open(), "knobas opened the first (#2978)").toBe("1");
  await walk("j", "2");
  await walk("j", "B01");
  await walk("k", "2");
  await walk("j", "B01");
  await walk("j", "B02");
  for (const n of [3, 4, 5, 6, 7, 8, 9, 10, 11, 12]) await walk("j", `B${String(n).padStart(2, "0")}`);
  await walk("j", "3");
  expect(stepByStep.passes(), "the loop closed").toEqual([]);
  await walk("k", "2");
  await walk("k", "1");
});

test("a loop that ran once opens straight to its pass, and one that found nothing draws what it wrote on its row, as Changes lists it", async () => {
  await openStepByStep(LOAD);
  await stepByStep.press("3");
  expect(stepByStep.passes(), "no pass row").toEqual([]);
  expect(state().get("step"), "the loop's entry alone").toMatch(/^\d+$/);
  const [passed, came] = stepByStep.groups();
  expect(passed!.heading).toBe("→ Passed in 1");
  expect(came).toEqual({ heading: "← Came back 1", values: [["outcome", "done"]] });

  // *Seal* ran no pass: every entry of it is its own, so what it wrote stands on its row (#2947), as *Changes* lists
  // `status` and `desadvOut` under it, and no group under it says *Nothing.* beside them.
  await stepByStep.press("4");
  expect(stepByStep.passes()).toEqual([]);
  expect(stepByStep.drawn()).toEqual(["1", "2", "3", "4", "own", "5"]);
  expect(stepByStep.groups(true)).toEqual([{ heading: "= Set in the transfer 2", values: [["status", "sealing"], ["desadvOut", "desadvOut m4"]] }]);
  expect(stepByStep.groups()).toEqual([]);
  // `J` goes on past both: neither has a pass row.
  await walk("k", "3");
  await walk("j", "4");
  await walk("j", "5");
});

test("pass N of M stands where the loop is whole, and the label alone under the loop the window cuts", async () => {
  await openStepByStep(COUNTED);
  await stepByStep.press("2");
  expect(rowWords("B12")[1]).toBe("pass 12 of 12 B12");

  location.hash = `${YARD}/transfer/${LONG}?tab=variables`;
  await until(() => text(shown()).includes("Showing entries"), "the long transfer never drew");
  const [loop] = stepByStep();
  expect(loop![1], "a cut loop ran at least as often as it shows").toMatch(/^Weigh boxes ×\d+\+ Subflow, once for each box on the wagon$/);
  await stepByStep.press(loop![0]!);
  const labels = stepByStep.passes();
  expect(labels.length).toBeGreaterThan(100);
  expect(rowWords(labels.at(-1)!)[1], "the label alone").toBe(labels.at(-1));
  // A tally's box is only its number: the pass is left unnamed, and said by the number the adapter hands (#2962).
  expect(labels.at(-1)).toBe("pass 130");
});

test("a copied address of a pass opens that pass in another window of the record, as once the transfer has grown", async () => {
  await openStepByStep(LONG);
  const [loop] = stepByStep();
  await stepByStep.press(loop![0]!);
  const label = stepByStep.passes()[3]!;
  await stepByStep.press(label);
  const step = state().get("step")!;
  expect(step).toMatch(/^\d+\/\d+$/);
  // The window that holds the pass begins before the loop the newest one cut: the loop's entry there is another.
  location.hash = `${YARD}/transfer/${LONG}?from=0&step=${encodeURIComponent(step)}&tab=variables`;
  const part = () => text(shown()?.querySelector(".tf-vbs-part"));
  await until(() => part() === "Showing entries 0 to 499 of 527. Read the newest", `the window that holds the pass never drew: ${part()}`);
  expect(stepByStep.open(), "the copied pass is open there").toBe(label);
  expect(state().get("step")).toBe(step);
  expect(stepByStep.row(label).classList.contains("tf-sbs-on")).toBe(true);
});

test("the grid and At a step draw a loop's nested passes as columns, as they draw flat ones", async () => {
  await openVariables(COUNTED, viewPicked("grid"), unfixedViews);
  expect(valuesViews()).toEqual(["Grid*", "At a step", "Changes"]);
  const columns = valuesGrid().columns;
  // The loop's own entry before its passes (#2947) is a column of its own ahead of them.
  expect(columns.slice(1, 4)).toEqual(["Open", "Count bays", "B01"]);
  expect(columns.filter((column) => /^B\d\d/.test(column))).toHaveLength(12);
  valuesViews.show("At a step");
  press(atStep.step("B07"));
  expect(atStep().rows.map((row) => row[0]).filter((name) => name?.startsWith("pass"))).toEqual(["pass came back", "pass passed in"]);
});
