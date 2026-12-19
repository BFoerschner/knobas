/**
 * *Step by step* opens a step by itself where the address names none (#2978): the first row, or where the item failed
 * (its head's state in `err` or `warn`) the first row in `err` and a loop's first pass in `err`. It is knobas' opening,
 * not the reader's: the address stays as it was. Folded by the reader, it stays folded on the item through the watch
 * and a change of tabs.
 */
import { afterEach, expect, test, vi } from "vitest";

import type { SourceView, ValueColumn } from "../../ipc/entity";
import { passOnFailures, STOPPED_COUNT } from "./fake/views/adapter-page";
import { changes, key, openStepByStep, press, reads, shown, stepByStep, stepSwitches, until, usePageHarness, watchScrolls, YARD, type Handlers } from "./page-harness";

usePageHarness();
afterEach(() => {
  vi.restoreAllMocks();
  passOnFailures(false);
});

/** A done *Load*, five steps: *Pick*, *Lift*, *Lash* (a loop of one pass), *Seal* (a loop that found nothing) and *Sail*. */
const LOAD = "feeder-89806315";
/** A failed *Restow*: *Unlash*, *Lift*, *Lash*; with {@link passOnFailures} it fails at *Lift*, and *Lash* passes the error on. */
const FAILED = "rail-89806311";
/** The view state of the shown address. */
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");
const variables = (id: string) => `${YARD}/transfer/${id}?tab=variables`;
/** A tab of the transfer's head, by the value it sets. */
const tab = (value: string) => shown()?.querySelector<HTMLAnchorElement>(`.tf-tabs a[href*="tab=${value}"]`) ?? null;

/**
 * Every read of a transfer answered with its head's tone `tone` where given, and each column numbered in `columns`
 * changed by its function: a done *Load* drawn as one that failed, or with a caught error in it.
 */
function changed(columns: Record<string, (column: ValueColumn) => ValueColumn>, tone?: "err" | "warn") {
  const change = (view: unknown): unknown => {
    for (const block of (view as SourceView | null)?.sections.flatMap((section) => section.blocks) ?? []) {
      if (block.type === "page_head" && tone !== undefined) block.tone = tone;
      if (block.type === "values_by_step") block.columns = block.columns.map((column) => columns[column.number ?? ""]?.(column) ?? column);
    }
    return view;
  };
  return (handlers: Handlers): Handlers => ({
    ...handlers,
    page_view: async (args: Record<string, unknown>) => change(await handlers["page_view"]!(args)),
    page_held: async (args: Record<string, unknown>) => change(await handlers["page_held"]!(args)),
  });
}
const failing = (column: ValueColumn): ValueColumn => ({ ...column, tone: "err" });

test("an item opened with no step in the address shows its first row open, and the address stays as it was", async () => {
  await openStepByStep(LOAD);
  expect(stepByStep.open()).toBe("1");
  expect(stepByStep.unfolded()).toEqual(["1"]);
  expect(location.hash, "a copied link names no step").toBe(variables(LOAD));
  // Nothing written afterwards either: *Back* goes back.
  const length = history.length;
  await new Promise((done) => setTimeout(done, 50));
  expect(location.hash).toBe(variables(LOAD));
  expect(history.length).toBe(length);
});

test("an item that failed opens the first step in err, not the last, and brings it into view", async () => {
  const scrolled: Element[] = [];
  watchScrolls();
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      scrolled.push(this);
    },
  });
  // *Lash*, *Seal* and *Sail* in `err`: *Lash* failed, and the two after it caught the error and passed it on. Each read
  // says *Sail* anew, so the watch's next read draws the rows anew.
  let read = 0;
  const sail = (column: ValueColumn): ValueColumn => ({ ...failing(column), label: `Sail, read ${++read}` });
  await openStepByStep(LOAD, "", changed({ "3": failing, "4": failing, "5": sail }, "err"));
  expect(stepByStep.open()).toBe("3");
  expect(state().has("step")).toBe(false);
  expect(scrolled.some((row) => row === stepByStep.row("3")), "its row is brought into view").toBe(true);

  // A read of the watch draws the rows anew with the same row open: it scrolls nothing, so a reader who scrolled away stays.
  scrolled.length = 0;
  const before = reads.length;
  key("r");
  await until(() => reads.length > before, "R never read the transfer");
  await new Promise((done) => setTimeout(done, 30));
  await until(() => stepByStep.element()?.textContent?.includes(`Sail, read ${read}`) === true, "the read never drew the rows anew");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open()).toBe("3");
  expect(scrolled.filter((row) => row.tagName === "TR"), "the watch's read scrolls no row").toEqual([]);
});

test("one whose head is in warn, waiting for recovery, failed too", async () => {
  await openStepByStep(LOAD, "", changed({ "2": failing }, "warn"));
  expect(stepByStep.open()).toBe("2");
});

test("the fixture's failure passed on: the step that failed opens, not the one after it that passed it on", async () => {
  passOnFailures(true);
  await openStepByStep(FAILED);
  expect(stepByStep().map(([number, name]) => `${number} ${name!.split(" ")[0]}`)).toEqual(["1 Unlash", "2* Lift", "3 Lash"]);
  expect(stepByStep.element()?.querySelectorAll("tr.tf-sbs-row.tf-sbs-err").length, "Lift and Lash are both in err").toBe(2);
});

test("one that failed in a loop's third pass opens the loop and that pass", async () => {
  await openStepByStep(STOPPED_COUNT);
  expect(stepByStep.passes()).toEqual(["B01", "B02", "B03"]);
  expect(stepByStep.open()).toBe("B03");
  expect(stepByStep.unfolded()).toEqual(["2", "B03"]);
  expect(state().has("step")).toBe(false);
});

test("an item that completed with a caught error in it opens its first row", async () => {
  const caught = (column: ValueColumn): ValueColumn => ({ ...column, lines: [{ tone: "err", text: "The crane stalled; the step caught it and went on." }] });
  await openStepByStep(LOAD, "", changed({ "2": caught }));
  expect(stepByStep.element()?.querySelector("tr.tf-sbs-row.tf-sbs-err"), "the caught error draws its step in err").not.toBeNull();
  expect(stepByStep.open()).toBe("1");
});

test("an item that failed with no row in err opens its first row", async () => {
  await openStepByStep(LOAD, "", changed({}, "err"));
  expect(stepByStep.open()).toBe("1");
});

test("an address with a step opens that step alone, not the one that failed", async () => {
  passOnFailures(true);
  await openStepByStep(FAILED, "step=0");
  expect(stepByStep.open()).toBe("1");
  expect(stepByStep.unfolded()).toEqual(["1"]);
});

test("folded by the reader, it stays folded through a read of the watch and a change of tabs, and opens again on the item's next visit", async () => {
  await openStepByStep(LOAD);
  await stepByStep.press("1");
  expect(stepByStep.open()).toBeNull();
  expect(location.hash, "folding knobas' opening writes nothing").toBe(variables(LOAD));

  const before = reads.length;
  key("r");
  await until(() => reads.length > before, "R never read the transfer");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "the watch's read opens nothing").toBeNull();

  await until(() => tab("trace") !== null, "the tabs never drew");
  press(tab("trace")!);
  await until(() => state().get("tab") === "trace" && stepByStep.element() === null, "Trace never opened");
  press(tab("variables")!);
  await until(() => stepByStep().length > 0, "Variables never drew again");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "a tab and back opens nothing").toBeNull();

  // A step the reader opened and folded again is folded too.
  await stepByStep.press("2");
  await stepByStep.press("2");
  expect(state().has("step")).toBe(false);
  expect(stepByStep.open()).toBeNull();

  // Another item, and back: the reader left the item, and knobas opens its first step again.
  location.hash = variables(FAILED);
  await until(() => stepByStep.open() === "2", "the failed transfer never opened its Lift");
  location.hash = variables(LOAD);
  await until(() => stepByStep.open() === "1", "the transfer never opened its first step again");
});

test("J and K walk on from the step knobas opened, and K stays on the first", async () => {
  passOnFailures(true);
  await openStepByStep(FAILED);
  expect(stepByStep.open()).toBe("2");
  key("j");
  await until(() => stepByStep.open() === "3", "J never went on from Lift");
  key("k");
  await until(() => stepByStep.open() === "2", "K never went back");
  key("k");
  await until(() => stepByStep.open() === "1", "K never reached the first");
  key("k");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "K stays on the first").toBe("1");
});

test("with Every step open nothing changes, and with Only problems the rule holds among the rows shown", async () => {
  const warned = (column: ValueColumn): ValueColumn => ({ ...column, lines: [{ tone: "warn", text: "The seal was late." }] });
  await openStepByStep(LOAD, "", changed({ "4": warned }));
  stepSwitches.press("Every step open");
  await until(() => stepByStep.unfolded().length === 5, "Every step open opened not every step");
  expect(stepByStep.open(), "no row is the open one, as before").toBeNull();
  stepSwitches.press("Every step open");
  await until(() => stepByStep.unfolded().length === 1, "Every step open never closed");
  expect(stepByStep.open()).toBe("1");

  stepSwitches.press("Only problems");
  await until(() => stepByStep().length === 1, "Only problems kept every row");
  expect(stepByStep.open(), "the first of the rows shown").toBe("4");
  stepSwitches.press("Only problems");
  await until(() => stepByStep().length === 5, "Only problems never let go");
});

test("Changes stays folded", async () => {
  await openStepByStep(LOAD);
  location.hash = `${YARD}/transfer/${LOAD}?tab=changes`;
  await until(() => changes().length > 0, "the changes never drew");
  expect(changes.open()).toEqual([]);
  expect(changes.picked()).toBeNull();
});

/**
 * Every read of a transfer answered with its *Steps* bar leading to its own *Step by step* tab, as *Changes* hands its
 * own: step `n` opens the column `n` there, a loop's pass the pass.
 */
const barOnVariables = (handlers: Handlers): Handlers => {
  const change = (view: unknown): unknown => {
    const blocks = (view as SourceView | null)?.sections.flatMap((section) => section.blocks) ?? [];
    const columns = blocks.flatMap((block) => (block.type === "values_by_step" ? block.columns : []));
    const at = (step: string) => ({ tab: ["variables"], step: [step] });
    for (const block of blocks) {
      if (block.type !== "steps" || columns.length === 0) continue;
      block.steps = columns.map((column) => ({
        name: column.label ?? "",
        tone: column.tone ?? "ok",
        tip: column.label ?? "",
        state: at(String(column.first)),
        ...(column.passes === undefined ? {} : { passes: column.passes.map((pass) => ({ label: pass.label ?? "", tone: pass.tone ?? "ok", state: at(`${column.first}/${pass.first}`) })) }),
      }));
    }
    return view;
  };
  return {
    ...handlers,
    page_view: async (args: Record<string, unknown>) => change(await handlers["page_view"]!(args)),
    page_held: async (args: Record<string, unknown>) => change(await handlers["page_held"]!(args)),
  };
};
/** What the bar marks: the steps and passes it says are open, and how many segments have the line under them. */
const marked = () => [...(shown()?.querySelectorAll('.tf-stepsbar [aria-current="step"]') ?? [])].map((one) => one.getAttribute("aria-label"));
const underlined = () => shown()?.querySelectorAll(".tf-sbcur").length;

test("the Steps bar marks the step knobas opened, moves with the reader's, and marks none once every row is folded (#3006)", async () => {
  await openStepByStep(LOAD, "", barOnVariables);
  expect(stepByStep.open()).toBe("1");
  await until(() => marked().length > 0, "the bar never marked the step knobas opened");
  expect(marked()).toEqual(["Pick"]);
  expect(underlined()).toBe(1);
  expect(location.hash, "the address still names no step").toBe(variables(LOAD));

  await stepByStep.press("2");
  await until(() => marked()[0] === "Lift", "the mark never moved to the step the reader opened");
  expect(marked(), "the address's step alone").toEqual(["Lift"]);

  await stepByStep.press("2");
  expect(stepByStep.open(), "folded").toBeNull();
  await until(() => marked().length === 0, "a folded table left a step marked");
  expect(underlined()).toBe(0);
});

test("the Steps bar marks the loop and the pass knobas opened in a transfer that failed there (#3006)", async () => {
  await openStepByStep(STOPPED_COUNT, "", barOnVariables);
  expect(stepByStep.open()).toBe("B03");
  await until(() => marked().length > 0, "the bar never marked the pass knobas opened");
  expect(marked()).toEqual([expect.stringContaining("Count"), "B03"]);
  expect(underlined()).toBe(1);
});
