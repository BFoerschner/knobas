/**
 * *Step by step* over the fake (spec #2939, #2942): a transfer's *Variables* as a table of folded steps, one open at a
 * time, the open step in the address, and what an open step shows. A parameter belongs to its column in the grid and
 * *At a step* too, which a block without `view` still offers.
 */
import { afterEach, expect, test, vi } from "vitest";

import type { SourceView } from "../../ipc/entity";
import type { Handlers } from "./page-harness";

import { COUNTED, LONG } from "./fake/views/adapter-page";
import { atStep, changes, openPage, openStepByStep, openVariables, press, reads, shown, stepByStep, text, until, unfixedViews, usePageHarness, valuesGrid, valuesViews, viewPicked, YARD } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load*, five steps, and a done *Discharge*, which lets a local name go as its next step begins. */
const [LOAD, DISCHARGE] = ["feeder-89806315", "reefer-89806316"] as const;
/** The view state of the shown address. */
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");

test("Variables draws its steps folded but the first, and a press anywhere on a row opens it and closes the open one, asking nobody", async () => {
  await openStepByStep(LOAD);
  expect(valuesViews(), "the block fixes its view: no switch").toEqual([]);
  const rows = stepByStep();
  expect(rows.map(([number, name]) => `${number} ${name}`)).toEqual(["1* Pick Yard pick", "2 Lift Crane move", "3 Lash ×1 Lashing, once for each lashing gang", "4 Seal ×0 Customs seal, once for each customs hold", "5 Sail Departure"]);
  expect(rows[0]![2]).toBe("+0 ms");
  expect(rows.every(([, , began, took]) => /^\+\d/.test(began!) && /^\d/.test(took!))).toBe(true);
  // knobas opens the first step by itself (#2978), and the address names none.
  expect(stepByStep.open()).toBe("1");
  expect(state().has("step")).toBe(false);
  expect(stepByStep.groups().map(({ heading }) => heading)).toEqual(["→ Passed in 1", "← Came back 0", "= Set in the transfer 2"]);
  expect([...(stepByStep.element()?.querySelectorAll("thead th") ?? [])].map(text).filter((words) => words !== "")).toEqual(["Number", "Step", "Began", "Took", "Of the run", "It called"]);

  reads.length = 0;
  await stepByStep.press("2", 2);
  expect(stepByStep.open()).toBe("2");
  const second = state().get("step");
  expect(second).toMatch(/^\d+$/);
  await stepByStep.press("3", 4);
  expect(stepByStep.open(), "the one that was open closes").toBe("3");
  expect(state().get("step")).not.toBe(second);
  await stepByStep.press("3", 1);
  expect(stepByStep.open(), "a press on the open one closes it").toBeNull();
  expect(state().has("step")).toBe(false);
  // The address is the page's to write: the source is asked nothing for a step.
  await new Promise((done) => setTimeout(done, 50));
  expect(reads).toEqual([]);
});

test("the open step is in the address: Back and a reload bring it back", async () => {
  await openStepByStep(LOAD);
  await stepByStep.press("2");
  const two = location.hash;
  await stepByStep.press("4");
  expect(stepByStep.open()).toBe("4");
  // Back is the address before: what the hash held then.
  location.hash = two;
  await until(() => stepByStep.open() === "2", "Back never opened the step again");
  // A reload, a new window or a copied address: the page drawn anew on the address alone.
  const copied = location.hash;
  location.hash = YARD;
  await until(() => stepByStep.element() === null, "the yard never drew");
  location.hash = copied;
  await until(() => stepByStep.open() === "2", "the copied address never opened its step");
});

test("a press on a tab keeps the open step, and Variables opens on it again", async () => {
  await openStepByStep(LOAD);
  await stepByStep.press("3");
  const step = state().get("step");
  const tab = (value: string) => shown()?.querySelector<HTMLAnchorElement>(`.tf-tabs a[href*="tab=${value}"]`) ?? null;
  await until(() => tab("trace") !== null, "the tabs never drew");
  press(tab("trace")!);
  await until(() => state().get("tab") === "trace" && stepByStep.element() === null, "Trace never opened");
  expect(state().get("step"), "the tab keeps the step").toBe(step);
  await until(() => tab("variables") !== null, "Trace's tabs never drew");
  press(tab("variables")!);
  await until(() => stepByStep.open() === "3", `Variables never opened on the step: ${String(stepByStep.open())}`);
  expect(state().get("step")).toBe(step);
});

test("an open step shows what was passed in, what came back and what it set, with their expressions, and nothing as gone", async () => {
  await openStepByStep(LOAD);
  expect(stepByStep.open(), "the first, which knobas opened").toBe("1");
  expect(stepByStep.groups()).toEqual([
    { heading: "→ Passed in 1", values: [["unit", expect.any(String), "= $container"]] },
    { heading: "← Came back 0", values: [] },
    { heading: "= Set in the transfer 2", values: [["status", "picking"], ["statusIn", "statusIn m1"]] },
  ]);
  expect(text(stepByStep.element()?.querySelector(".tf-sbs-out"))).toContain("Nothing.");
  await stepByStep.press("2");
  const [passed, came, set] = stepByStep.groups();
  expect(passed!.heading).toBe("→ Passed in 1");
  expect(came).toEqual({ heading: "← Came back 1", values: [["outcome", "done"]] });
  expect(set!.values.map(([name]) => name)).toContain("status");
  // A value without an expression has nothing under it.
  expect(came!.values[0]).toHaveLength(2);

  // A *Discharge* lets `gang`, local to *Unlash*, go as *Lift* begins: *Lift* draws no such write, and nothing as gone.
  location.hash = `${YARD}/transfer/${DISCHARGE}?tab=variables`;
  await until(() => stepByStep()[1]?.[1] === "Unlash Lashing", "the Discharge never drew");
  await stepByStep.press("3");
  const names = stepByStep.groups().flatMap(({ values }) => values.map(([name]) => name));
  expect(names.filter((name) => name!.startsWith("gang"))).toEqual([]);
  expect(stepByStep.element()?.querySelector(".tf-vbs-gone")).toBeNull();
});

test("a step that set nothing in the transfer draws no Set group, and Came back still says Nothing. (#2976)", async () => {
  // *Pick*, step 1, with its writes to the transfer taken away: it passed `unit` in and nothing came back.
  const quiet = (handlers: Handlers): Handlers => {
    const drop = (view: unknown) => {
      for (const block of (view as SourceView | null)?.sections.flatMap((section) => section.blocks) ?? []) {
        if (block.type !== "values_by_step") continue;
        const pick = block.columns.find((column) => column.number === "1")!;
        block.writes = block.writes.filter((write) => write.side !== undefined || write.entry < pick.first || write.entry > pick.last);
      }
      return view;
    };
    return { ...handlers, page_view: async (args: Record<string, unknown>) => drop(await handlers["page_view"]!(args)), page_held: async (args: Record<string, unknown>) => drop(await handlers["page_held"]!(args)) };
  };
  await openStepByStep(LOAD, "", quiet);
  expect(stepByStep.open(), "the first, which knobas opened").toBe("1");
  expect(stepByStep.groups().map(({ heading }) => heading)).toEqual(["→ Passed in 1", "← Came back 0"]);
  expect(text(stepByStep.element()?.querySelector(".tf-sbs-out"))).toContain("Nothing.");
  await stepByStep.press("2");
  expect(stepByStep.groups().map(({ heading }) => heading), "a step that set something keeps its group").toEqual(["→ Passed in 1", "← Came back 1", "= Set in the transfer 4"]);
});

test("a block without view keeps the grid, At a step and Changes, and a parameter holds only in its own column there", async () => {
  await openVariables(LOAD, undefined, unfixedViews);
  expect(valuesViews()).toEqual(["Grid*", "At a step", "Changes"]);
  const unit = valuesGrid().rows.find((row) => row.name === "unit");
  expect(unit?.line).toBe("passed in");
  const grid = valuesGrid.element()!;
  expect(text(grid.querySelector(".tf-vbs-params .tf-vbs-g"))).toMatch(/^Parameters/);
  const drawn = [...grid.querySelectorAll(".tf-vbs-params tr")].find((row) => text(row.querySelector("th")?.children[0]) === "unit")!;
  expect(drawn.querySelectorAll(".tf-vbs-line").length, "no line runs on after a parameter").toBe(0);
  expect(drawn.querySelectorAll(".tf-vbs-gone").length, "nor is it gone").toBe(0);
  // *Seal*, a loop that found nothing (#2946), is passed nothing.
  expect(unit!.cells.filter((cell) => cell !== "").length, "one value in each column of a step passed one").toBe(4);

  valuesViews.show("At a step");
  // *Lash*, a loop of one pass (#2946), is its pass's column here, as a loop's passes are.
  press(atStep.step("gang 1"));
  const listed = atStep().rows.map((row) => row[0]);
  // Lash's own unit is listed as written there; the one passed into Lift is no value Lash still holds.
  expect(listed.filter((name) => name?.startsWith("unit"))).toEqual(["unit passed in"]);
  expect(listed.filter((name) => name?.startsWith("outcome"))).toEqual(["outcome came back"]);
});

test("a pass's parameter holds in its pass alone: no line runs on to the step after the loop, and that step holds none", async () => {
  await openVariables(COUNTED, viewPicked("grid"), unfixedViews);
  const columns = valuesGrid().columns;
  expect(columns.at(1)).toBe("Open");
  expect(columns.at(-1)).toMatch(/^Close/);
  // `pass` is passed into each of the twelve bays, and into neither Open, the loop's own entry before them (#2947), nor
  // Close.
  expect(valuesGrid.row("pass")).toEqual(["", "", ...Array.from({ length: 12 }, (_, n) => String(n + 1)), ""]);
  valuesViews.show("At a step");
  press(atStep.step("Close"));
  expect(atStep().rows.map((row) => row[0]).filter((name) => name?.startsWith("pass"))).toEqual([]);
});

test("the window of a long record is said above the table", async () => {
  await openStepByStep(LONG);
  await until(() => text(shown()).includes("Showing entries"), "the window was never said");
  expect(text(stepByStep.element()?.querySelector(".tf-vbs-part"))).toMatch(/^Showing entries \d+ to \d+ of \d+\./);
});

/** The words after *Showing* and the links drawn after them, by their words. */
const part = () => {
  const said = shown()?.querySelector(".tf-vbs-part") ?? null;
  return { words: text(said), links: [...(said?.querySelectorAll("a") ?? [])] };
};
const link = (words: string): HTMLAnchorElement | undefined => part().links.find((a) => text(a) === words);

test.each(["variables", "changes"])("a long record on %s leads from its window to the 500 before and back to the newest (#2959)", async (tab) => {
  await openPage(`${YARD}/transfer/${LONG}?tab=${tab}`);
  await until(() => part().words.startsWith("Showing entries"), `${tab}: the window was never said`);
  expect(part().words, `${tab}: the newest window leads to the one before`).toMatch(/^Showing entries 27 to 526 of 527\. Read the 500 before$/);
  expect(link("Read the newest"), "nothing is after the last").toBeUndefined();

  reads.length = 0;
  press(link("Read the 500 before")!);
  await until(() => part().words.startsWith("Showing entries 0 to 499"), `${tab}: the 500 before never drew: ${part().words}`);
  expect(state().get("tab"), "the link keeps its tab").toBe(tab);
  expect(state().get("from")).toBe("0");
  expect(part().words).toBe("Showing entries 0 to 499 of 527. Read the newest");
  expect(reads.some((read) => read.includes("from=0")), "the window before is the source's to read").toBe(true);

  press(link("Read the newest")!);
  await until(() => part().words.startsWith("Showing entries 27 to 526"), `${tab}: the newest never drew again: ${part().words}`);
  expect(state().get("tab")).toBe(tab);
  expect(state().has("from")).toBe(false);
});

test("a component that hands no window links says its window alone (#2959)", async () => {
  const bare = (view: unknown): unknown => {
    for (const section of (view as SourceView | null)?.sections ?? [])
      for (const block of section.blocks)
        if (block.type === "values_by_step") {
          delete block.earlier;
          delete block.later;
        }
    return view;
  };
  await openStepByStep(LONG, "", (handlers: Handlers) => ({
    ...handlers,
    page_view: async (args: Record<string, unknown>) => bare(await handlers["page_view"]!(args)),
    page_held: async (args: Record<string, unknown>) => bare(await handlers["page_held"]!(args)),
  }));
  await until(() => text(shown()).includes("Showing entries"), "the window was never said");
  expect(text(stepByStep.element()?.querySelector(".tf-vbs-part"))).toBe("Showing entries 27 to 526 of 527.");
  expect(stepByStep.element()?.querySelectorAll(".tf-vbs-part a")).toHaveLength(0);
});

test("a block whose view is changes draws Changes, with no switch and no steps", async () => {
  const fixed = (view: unknown): unknown => {
    for (const section of (view as SourceView | null)?.sections ?? []) for (const block of section.blocks) if (block.type === "values_by_step") block.view = "changes";
    return view;
  };
  await openPage(`${YARD}/transfer/${LOAD}?tab=variables`, (handlers: Handlers) => ({
    ...handlers,
    page_view: async (args: Record<string, unknown>) => fixed(await handlers["page_view"]!(args)),
    page_held: async (args: Record<string, unknown>) => fixed(await handlers["page_held"]!(args)),
  }));
  await until(() => changes().length > 0, "Changes never drew");
  expect(valuesViews(), "the block fixes its view: no switch").toEqual([]);
  expect(stepByStep.element()).toBeNull();
});

test("Began and Took say hundredths of a second, so steps within one second are told apart, and a running step's Took whole seconds (#2992)", async () => {
  // The run began 16.9 s ago, and its last step, 2.5 s in, still runs.
  const began = Date.now() - 16_900;
  const at = (ms: number) => new Date(began + ms).toISOString();
  const spans: readonly (readonly [number, number | null])[] = [[0, 582], [582, 11_912], [14_030, 14_400], [14_400, 14_400], [14_400, null]];
  const timed = (view: unknown): unknown => {
    for (const block of (view as SourceView | null)?.sections.flatMap((section) => section.blocks) ?? []) {
      if (block.type !== "values_by_step") continue;
      block.columns = block.columns.map((column, n) => {
        const [from, to] = spans[n]!;
        const { ended: _, passes: __, ...rest } = column;
        return { ...rest, began: at(from), ...(to === null ? {} : { ended: at(to) }) };
      });
    }
    return view;
  };
  await openStepByStep(LOAD, "", (handlers) => ({
    ...handlers,
    page_view: async (args: Record<string, unknown>) => timed(await handlers["page_view"]!(args)),
    page_held: async (args: Record<string, unknown>) => timed(await handlers["page_held"]!(args)),
  }));
  const said = stepByStep().map(([, , ...times]) => times);
  expect(said.slice(0, 4)).toEqual([["+0 ms", "582 ms"], ["+582 ms", "11.33 s"], ["+14.03 s", "370 ms"], ["+14.40 s", "0 ms"]]);
  expect(said[4]![0]).toBe("+14.40 s");
  expect(said[4]![1], "whole seconds while it runs").toMatch(/^\d+ s$/);
});
