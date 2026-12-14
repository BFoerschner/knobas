/**
 * What a loop keeps, and repeats drawn lighter, over the fake (spec #2939, #2947): the done count's *Count bays* keeps its
 * list of bays, the bay it stands at and its counter. Its writes stand in the loop's own box, on its row before its
 * passes and after them and on an open pass, and the panel lists them after the item's values, never among them. The
 * list is one row with its count of entries; *Changes* lists its entries one by one. A parameter that repeats the pass
 * before, or came back as passed in, is drawn lighter, and its group's heading counts them.
 */
import { afterEach, expect, test, vi } from "vitest";

import { COUNTED } from "./fake/views/adapter-page";
import { changes, openChanges, openStepByStep, press, stepByStep, stepPanel, stepPanelSections, until, usePageHarness } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** The bays of the count, `B01` to `B12`. */
const BAYS = Array.from({ length: 12 }, (_, n) => `B${String(n + 1).padStart(2, "0")}`);
/** The list as a box or the panel draws its entries: `[0] B01 [1] B02 …`. */
const entries = BAYS.map((bay, n) => `[${n}] ${bay}`).join(" ");
const BOX = "The loop's own, set by the engine";
/** The names a loop keeps, which never stand among the item's values. */
const KEPT = /^(bays|bay|index)\b/;
/** The rows of *Step by step*'s table drawn, each a step, a pass by its label, or what a loop wrote on its row as `own`. */
const drawn = stepByStep.drawn;

test("a loop's own box stands on its row before its passes and after them, and on an open pass; its names nowhere among the item's values", async () => {
  await openStepByStep(COUNTED);
  expect(stepByStep.kept(), "folded, no box is drawn").toEqual([]);
  await stepByStep.press("2");
  expect(drawn()).toEqual(["1", "2", "own", ...BAYS, "own", "3"]);
  expect(stepByStep.kept()).toEqual([
    { heading: `${BOX} 2`, values: [["bays", `12 entries ${entries}`], ["bay", "B01"]] },
    { heading: `${BOX} 1`, values: [["index", "12", "was 11"]] },
  ]);

  await stepByStep.press("B03");
  expect(drawn()).toEqual(["1", "2", "own", "B01", "B02", "B03", ...BAYS.slice(3), "own", "3"]);
  const [, pass] = stepByStep.kept();
  expect(pass).toEqual({ heading: `${BOX} 2`, values: [["index", "2", "was 1"], ["bay", "B03", "was B02"]] });
  // The pass's box stands among its groups, under the open pass, between the loop's own before and after its passes.
  expect(stepByStep.boxes()).toEqual(["loop", "pass", "loop"]);
  const set = stepByStep.groups().find(({ heading }) => heading.startsWith("= Set in"))!;
  expect(set.values.map(([name]) => name)).toEqual(["counted", "reader local to Scan", "expected local to Compare"]);
  for (const { values } of stepByStep.groups()) expect(values.map(([name]) => name).filter((name) => KEPT.test(name!))).toEqual([]);
  expect(stepPanel()!.values.map(([name]) => name).filter((name) => KEPT.test(name!))).toEqual([]);
});

test("what the loop wrote at its own entries stands on its row, in no pass, as the panel says it", async () => {
  await openStepByStep(COUNTED);
  await stepByStep.press("2");
  const own = () => stepByStep.groups(true).map(({ heading, values }) => `${heading}: ${values.map(([name]) => name).join(", ")}`);
  // Only the groups that hold something, before its passes and after them, each with its box.
  expect(own()).toEqual(["= Set in the transfer 2: status, ordersOut", "= Set in the transfer 1: expected local to Compare"]);
  await stepByStep.press("B01");
  expect(stepByStep.groups().flatMap(({ values }) => values.map(([name]) => name))).not.toContain("status");
  expect(stepPanel()!.values.find(([name]) => name === "status")).toEqual(["status", "since 2 Count bays", "counting"]);
});

test("the panel's loop section follows the open pass, with set here on what it changed", async () => {
  await openStepByStep(COUNTED);
  expect(stepPanel()!.loop, "no loop open, no section").toBeNull();
  await stepByStep.press("2");
  const loop = () => stepPanel()!.loop!.map((row) => row.join(" | "));
  // The loop itself open: everything it kept is set there, as it left it.
  expect(loop()).toEqual(["bay | set here | B12 | not set before", `bays | 12 entries, set here | ${entries}`, "index | set here | 12 | not set before"]);
  await stepByStep.press("B03");
  expect(stepPanel()!.heading).toBe("Values of the transfer as step 2, Count bays, pass B03, left them");
  expect(loop()).toEqual(["bay | set here | B03 | was B02", `bays | 12 entries, since 2 Count bays | ${entries}`, "index | set here | 2 | was 1"]);
  await stepByStep.press("B05");
  expect(loop()).toEqual(["bay | set here | B05 | was B04", `bays | 12 entries, since 2 Count bays | ${entries}`, "index | set here | 4 | was 3"]);
  // The section follows the item's values.
  expect(stepPanelSections()).toEqual(["Values of the transfer", "The loop's own, kept by the engine"]);
});

test("the list is one row with its count in the panel and the box", async () => {
  await openStepByStep(COUNTED);
  await stepByStep.press("2");
  expect(stepByStep.kept()[0]!.values.filter(([name]) => name === "bays")).toEqual([["bays", `12 entries ${entries}`]]);
  expect(stepPanel()!.loop!.filter(([name]) => name === "bays")).toHaveLength(1);
  expect(stepPanel()!.loop!.some(([name]) => name!.startsWith("bays["))).toBe(false);
});

test("Changes lists the list's entries one by one, each by its full name", async () => {
  await openChanges(COUNTED);
  await changes.press("2");
  const listed = changes.writes().flatMap(([, , name, value]) => (name!.startsWith("bays") ? [`${name} ${value}`] : []));
  expect(listed).toEqual(BAYS.map((bay, n) => `bays[${n}] ${bay}`));
});

test("Changes lists what the loop keeps under Everything alone, and never names nor counts it as set (ruling of 2026-12-14)", async () => {
  await openChanges(COUNTED);
  press(changes.switch("Every step open"));
  await until(() => changes.open().includes("B12"), "every step never opened");
  const kept = () => changes.writes().filter(([, , name]) => KEPT.test(name!)).length;
  // Of the loop's 101 writes set, 37 are what it keeps, by their full names; its row counts the other 64.
  expect(kept()).toBe(37);
  expect(changes()[1]![4]).toMatch(/ → 24 ← 24 = 64$/);
  expect(changes()[1]![4]).not.toMatch(/bays|\bbay\b|index/);
  press(changes.switch("The transfer's values"));
  expect(kept(), "they are the loop's, not the transfer's").toBe(0);
  expect(changes()[1]![4]).toMatch(/, statusIn = 64$/);
});

test("a parameter that repeats the pass before, and one that came back as it went in, is drawn lighter, and the heading counts them", async () => {
  await openStepByStep(COUNTED);
  await stepByStep.press("2");
  await stepByStep.press("B01");
  // The first pass has none before it: only its place, handed back as it was passed in, repeats.
  expect(stepByStep.again()).toEqual(["pass (As it was passed in)"]);
  expect(stepByStep.groups().map(({ heading }) => heading).slice(0, 2)).toEqual(["→ Passed in 2", "← Came back 2, 1 as passed in"]);

  await stepByStep.press("B03");
  // The container is passed in as into the pass before, and the bay counted as it was.
  expect(stepByStep.again()).toEqual(["unit (As in the pass before)", "outcome (As in the pass before)", "pass (As it was passed in)"]);
  expect(stepByStep.groups().map(({ heading }) => heading)).toEqual(["→ Passed in 2, 1 as in the pass before", "← Came back 2, 1 as passed in, 1 as in the pass before", "= Set in the transfer 3"]);
  // What the item was set to stays as drawn: only parameters repeat.
  const set = stepByStep.groups().find(({ heading }) => heading.startsWith("= Set in"))!.values.map(([name]) => name);
  expect(set.length).toBeGreaterThan(0);
  expect(stepByStep.again().map((said) => said.replace(/ \(.*\)$/, "")).filter((name) => set.includes(name))).toEqual([]);
  // A step outside a loop has no pass before: nothing it was passed in repeats there.
  await stepByStep.press("3");
  expect(stepByStep.again()).toEqual([]);
});
