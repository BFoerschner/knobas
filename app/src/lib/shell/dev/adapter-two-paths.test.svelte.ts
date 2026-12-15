/**
 * Two paths at once over the fake (#2964): {@link PAIRED} walks a *Discharge* whose *Lift* begins while its *Unlash* runs,
 * so each of the two is one column of two runs. *Step by step* draws a row a step, four and not six, and a pick of an
 * entry opens the step whose runs hold it, though another step began before that entry.
 */
import { afterEach, expect, test, vi } from "vitest";

import { PAIRED } from "./fake/views/adapter-page";
import { openStepByStep, stepByStep, stepCalled, usePageHarness } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

test("a step whose entries interleave with another's is one row, and a pick of its later run opens it", async () => {
  // Entries 1, 2 and 5 are Unlash's; 3, 4 and 6 are Lift's.
  await openStepByStep(PAIRED, "step=5");
  // The open row's number is marked `*`.
  expect(stepByStep().map(([number, name]) => `${number} ${name?.split(" ")[0]}`)).toEqual(["1 Berth", "2* Unlash", "3 Lift", "4 Stack"]);
  expect(stepByStep.open(), "entry 5 is Unlash's, though Lift began at 3").toBe("2");
  // What a step called is read from its own runs: Lift's heading lies between Unlash's, and calls Restow alone.
  expect(["1", "2", "3", "4"].map((number) => stepCalled(number).length)).toEqual([0, 0, 1, 0]);
});

test("a pick of the other step's later run opens that one", async () => {
  await openStepByStep(PAIRED, "step=6");
  expect(stepByStep.open()).toBe("3");
});
