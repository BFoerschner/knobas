/**
 * A *Steps* block over the fake (#2792): a transfer's head draws the steps its trace reached, the last toned as it
 * stands and each with its tip, above the head's tabs; a step that names a view state goes there and reads, and one that
 * names none is not pressable.
 */
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { openPage, press, reads, shown, steps, text, title, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** The yard's only failed transfer, a *Restow* (Unlash, Lift, Lash) that failed at *Lift*. */
const FAILED = "rail-89806311";
/** Its address. */
const AT = `${YARD}/transfer/${FAILED}`;

/** The tab the address holds open. */
const openTab = () => text(shown()?.querySelector('nav:has(a[href$="tab=trace"]) [aria-current=page]'));

test("a failed transfer's head draws its steps, the failed one last with what failed in its tip, above its tabs", async () => {
  await openPage(AT);
  await until(() => steps().length > 0, "the steps never drew");
  expect(title()).toContain("Restow");
  expect(steps()).toEqual([
    { tip: "Unlash, step 1 of 3", pressable: true },
    { tip: "Lift, step 2 of 3. Lift failed. The crane did not answer within 30 s.", pressable: true },
  ]);
  expect(steps.drawn(), "the steps before passed, the last drawn failed").toEqual(["ok", "err"]);
  // No tail of steps to come: *Lash* was never reached.
  expect(text(shown()?.querySelector('[aria-label="Steps"]'))).not.toContain("Lash");
  const bar = shown()!.querySelector('[aria-label="Steps"]')!;
  const tabs = shown()!.querySelector('nav a[href$="tab=trace"]')!.closest("nav")!;
  expect(bar.compareDocumentPosition(tabs) & Node.DOCUMENT_POSITION_FOLLOWING, "the bar stands above the tabs").toBeTruthy();
  expect(openTab()).toBe("Overview");
});

test("a press on a step goes to the view state it names and reads it: the Trace tab, at that step's entry", async () => {
  await openPage(AT);
  await until(() => steps().length === 2, "the steps never drew");
  reads.length = 0;
  press(steps.segment(1));
  await until(() => openTab() === "Trace", "the Trace tab never opened");
  // The trace's entries: Unlash's heading (0), Lift's heading (1), then the failure.
  expect(location.hash).toBe(`${AT}?entry=1&tab=trace`);
  expect(reads).toContain(`a-yard transfer/${FAILED}?entry=1&tab=trace`);
});

test("a step that names no view state draws no press", async () => {
  const view: SourceView = {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "Somewhere", chip: null, tone: null, sub: null, facts: [], actions: [] },
          {
            type: "steps",
            steps: [
              { name: "Load", tone: "ok", tip: "Load, done", state: { tab: ["trace"] } },
              { name: "Weigh", tone: "warn", tip: "Weigh, waiting" },
            ],
          },
        ],
      },
    ],
  };
  await openPage(`${YARD}/somewhere`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => steps().length === 2, "the steps never drew");
  expect(steps()).toEqual([
    { tip: "Load, done", pressable: true },
    { tip: "Weigh, waiting", pressable: false },
  ]);
  expect(steps.drawn()).toEqual(["ok", "warn"]);
});
