/**
 * A *Steps* block over the fake (#2792): a transfer's head draws the steps its trace reached, the last toned as it
 * stands and each with its tip, above the head's tabs; a step that names a view state goes there and reads, and one that
 * names none is not pressable. A loop is one segment with a tick for each of its passes (#2865).
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { COUNTED, LONG, STOPPED_COUNT } from "./fake/views/adapter-page";
import { openPage, press, reads, shown, steps, text, timeline, title, until, usePageHarness, YARD } from "./page-harness";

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

test("the step the address stands on is marked under its segment, a loop by its pass too, and moves as the address does (#2976)", async () => {
  const view: SourceView = {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Somewhere",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "Somewhere", chip: null, tone: null, sub: null, facts: [], actions: [] },
          {
            type: "steps",
            steps: [
              { name: "Load", tone: "ok", tip: "Load, done", state: { tab: ["trace"], entry: ["0"] } },
              { name: "Weigh", tone: "ok", tip: "Weigh, done", loop: "once for each box", state: { tab: ["trace"], entry: ["1"] }, passes: [
                { label: "B01", tone: "ok", state: { tab: ["trace"], entry: ["2"] } },
                { label: "B02", tone: "ok", state: { tab: ["trace"], entry: ["3"] } },
              ] },
              { name: "Seal", tone: "ok", tip: "Seal, done", loop: "once for each hold", state: { tab: ["trace"], entry: ["4"] } },
            ],
          },
        ],
      },
    ],
  };
  const current = () => [...(shown()?.querySelectorAll('.tf-stepsbar [aria-current="step"]') ?? [])].map((one) => one.getAttribute("aria-label"));
  await openPage(`${YARD}/somewhere?tab=trace&entry=0`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => steps().length === 3, "the steps never drew");
  expect(steps.names()).toEqual(["Load", "Weigh ×2", "Seal ×0"]);
  expect(steps()[2]!.tip, "a loop's line after its tip").toBe("Seal, done · once for each hold");
  expect(current()).toEqual(["Load, done"]);
  expect(shown()?.querySelectorAll(".tf-sbcur").length, "one line under it").toBe(1);
  location.hash = `${YARD}/somewhere?tab=trace&entry=3`;
  await until(() => current().length > 0 && current()[0] !== "Load, done", "the mark never moved");
  expect(current(), "the loop, and its pass").toEqual(["Weigh, done · once for each box", "B02"]);
  location.hash = `${YARD}/somewhere?tab=messages&entry=3`;
  await until(() => current().length === 0, "a step that leads to another tab stays unmarked");
  expect(shown()?.querySelector(".tf-stepsbar")?.classList.contains("tf-sbmarks"), "the room stays").toBe(true);
});

// -- A loop's passes (#2865).

const bays = (n: number) => Array.from({ length: n }, (_, i) => `B${String(i + 1).padStart(2, "0")}`);

test("a loop is one segment named with how many passes ran, a tick for each, and a tick opens Trace at its pass's first entry", async () => {
  await openPage(`${YARD}/transfer/${COUNTED}`);
  await until(() => steps().length > 0, "the steps never drew");
  expect(steps.names()).toEqual(["Open", "Locate to Compare ×12", "Close"]);
  expect(steps.drawn()).toEqual(["ok", "ok", "ok"]);
  const passes = steps.passes(1);
  expect(passes.map((pass) => pass.says)).toEqual(bays(12).map((bay, i) => `${bay}: pass ${i + 1}`));
  expect(new Set(passes.map((pass) => pass.drawn))).toEqual(new Set(["ok"]));
  // A link made as HTML's draws nothing inside an SVG.
  const bar = steps.segment(1).closest('[aria-label="Steps"]')!;
  expect([steps.segment(1), steps.pass(1, 0)].map((el) => el.namespaceURI === bar.namespaceURI)).toEqual([true, true]);
  expect([steps.passes(0), steps.passes(2)], "a step without passes has no ticks").toEqual([[], []]);

  press(steps.pass(1, 2));
  // Open's heading (0), then three headings a pass: the third pass begins at entry 7.
  await until(() => timeline.marked().length === 1, "the pass's entry was never marked");
  expect(location.hash).toBe(`${YARD}/transfer/${COUNTED}?entry=7&tab=trace`);
  expect(timeline.marked()).toEqual([["Locate", "Step 2 of 5, pass 3"]]);
});

test("a loop that stopped is drawn in its last pass's tone, and that pass's tick alone is in it", async () => {
  await openPage(`${YARD}/transfer/${STOPPED_COUNT}`);
  await until(() => steps().length > 0, "the steps never drew");
  expect(steps.names()).toEqual(["Open", "Locate to Compare ×3"]);
  expect(steps.drawn()).toEqual(["ok", "err"]);
  expect(steps.passes(1).map((pass) => pass.drawn)).toEqual(["ok", "ok", "err"]);
  expect(steps.passes(1)[2]!.says).toBe("B03: pass 3. Compare failed. The bay holds one container more than its plan.");
});

test("a loop of 130 passes is one segment of the window it is drawn from", async () => {
  await openPage(`${YARD}/transfer/${LONG}`);
  await until(() => steps().length > 0, "the steps never drew");
  expect(steps.names()).toEqual(["Place to Weigh ×125 shown"]);
  expect(steps.passes(0)).toHaveLength(125);
  // A tally's box is only its number: its tick is left unnamed, and knobas says it (#2962).
  expect(steps.passes(0)[0]!.says).toBe("pass 6");
  expect(steps.passes(0).at(-1)!.drawn).toBe("err");
});

test("a pass that names no view state draws a tick no press reaches, and says its label alone where it has no tip", async () => {
  const pass = { label: "B01", tone: "ok" as const };
  const view: SourceView = {
    actions: [],
    sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [{ type: "steps", steps: [{ name: "Weigh", tone: "ok", tip: "Weigh, done", state: { tab: ["trace"] }, passes: [pass] }] }] }],
  };
  await openPage(`${YARD}/somewhere`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => steps().length === 1, "the steps never drew");
  expect(steps.names()).toEqual(["Weigh ×1"]);
  expect(steps()).toEqual([{ tip: "Weigh, done", pressable: true }]);
  expect(steps.passes(0)).toEqual([{ says: "B01", drawn: "ok", opens: null }]);
});

test("a loop's ticks are one stop of Tab, its last pass', and the arrow keys walk them", async () => {
  await openPage(`${YARD}/transfer/${LONG}`);
  await until(() => steps().length > 0, "the steps never drew");
  const stops = () => [...steps.pass(0, 0).parentElement!.querySelectorAll("a")].flatMap((tick, p) => (tick.getAttribute("tabindex") === "0" ? [p] : []));
  expect(stops()).toEqual([124]);
  (steps.pass(0, 124) as unknown as SVGAElement).focus();
  const key = (name: string, more: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...more });
    document.activeElement!.dispatchEvent(event);
    flushSync();
    return event.defaultPrevented;
  };
  const at = () => document.activeElement?.getAttribute("aria-label");
  expect([key("ArrowLeft"), at(), stops()]).toEqual([true, "pass 129", [123]]);
  expect([key("Home"), at(), stops()]).toEqual([true, "pass 6", [0]]);
  expect([key("ArrowLeft"), at()], "it stops at the first").toEqual([true, "pass 6"]);
  expect([key("ArrowRight"), at()]).toEqual([true, "pass 7"]);
  // *At a step* takes these, and knobas' own back takes an arrow with a modifier.
  expect([key("ArrowDown"), key("ArrowUp"), key("ArrowLeft", { altKey: true }), at()]).toEqual([false, false, false, "pass 7"]);
  expect([key("End"), stops()]).toEqual([true, [124]]);
});
