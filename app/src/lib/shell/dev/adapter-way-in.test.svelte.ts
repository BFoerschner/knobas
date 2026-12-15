/**
 * A transfer's *Overview* as the way in (#2972) over the fake backend, as the fixture's 1.17.0 build draws it: its keys
 * as chips under the title on every tab, a lead and the ways in under it, the first the primary, and its blocks in
 * panels, each under its heading. The run's table: a press anywhere on a row opens *Trace* at its step, *Began* is said
 * from the run's start and *Took* to the millisecond, the failed step is drawn in the error's tone, and a lift's two
 * calls stand in one cell. The lane's table opens each transfer's *Trace*, and `J` and `K` walk its rows there. The
 * variables are each name's life.
 */
import { expect, test } from "vitest";

import { cells, lines, openPage, press, shown, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** A failed rail transfer: its *Lift* called the lane's *Restow*. */
const FAILED = "rail-89806311";
const AT = `${YARD}/transfer/${FAILED}`;

const panels = (): HTMLElement[] => [...(shown()?.querySelectorAll<HTMLElement>(".tf-bpanel") ?? [])];
const panel = (heading: string | RegExp): HTMLElement | undefined =>
  panels().find((one) => {
    const said = text(one.querySelector("h3"));
    return typeof heading === "string" ? said === heading : heading.test(said);
  });
const rowsIn = (where: HTMLElement | undefined): HTMLElement[] => [...(where?.querySelectorAll<HTMLElement>(".tf-vt-body > [role=row]") ?? [])];
const keys = (): string[] => [...(shown()?.querySelectorAll(".tf-hkeys li") ?? [])].map((chip) => [...chip.querySelectorAll(".tf-cchip > :not(.tf-sr)")].map(text).join("="));

function key(name: string): void {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
}

test("a transfer's Overview: its keys under the title, a lead, the ways in, and its blocks in panels", async () => {
  await openPage(AT);
  await until(() => panel("Facts") !== undefined, "the panels never drew");

  expect(keys()).toEqual([expect.stringMatching(/^Container=\S/), expect.stringMatching(/^Bay=\d+$/)]);
  expect(text(shown()!.querySelector(".tf-blead"))).toMatch(/^\d+ steps, \d+ messages? written\. Step \d+, \w+, reported an error\.$/);

  const ways = [...shown()!.querySelectorAll<HTMLAnchorElement>(".tf-blinks a")];
  expect(ways.map(text)).toEqual(["Step through it", "Where it ended", "What it changed"]);
  expect(ways.map((way) => way.classList.contains("tf-primary"))).toEqual([true, false, false]);
  expect(ways[0]!.getAttribute("href")).toMatch(/\?.*tab=trace/);
  expect(ways[2]!.getAttribute("href")).toMatch(/tab=changes/);
  // The lead, then its problem, then the ways on.
  const problem = shown()!.querySelector(".tf-problem")!;
  expect(problem.compareDocumentPosition(ways[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

  const headings = panels().map((one) => text(one.querySelector("h3")));
  expect(headings[0]).toBe("The run, step by step");
  expect(headings.slice(-3)).toEqual(["Variables, from start to end", "Messages", "Facts"]);
  expect(text(panel("The run, step by step")!.querySelector(".tf-bpanel-sub"))).toBe("a row opens the step in the trace");

  // The messages' panel: its link at its right end.
  const all = panel("Messages")!.querySelector<HTMLAnchorElement>("header a.tf-open")!;
  expect(text(all)).toMatch(/^all \d+, side by side$/);
  expect(all.getAttribute("href")).toMatch(/tab=messages/);
  // The variables' panel: a quiet line beside its heading, a link at its right end, and a foot.
  const variables = panel("Variables, from start to end")!;
  expect(text(variables.querySelector(".tf-bpanel-sub"))).toBe("each with the step that wrote it");
  expect(text(variables.querySelector("header a.tf-open"))).toBe("every write");
  expect(text(variables.querySelector(".tf-bpanel-foot"))).toBe("From what the transfer started with to the last entry read.");

  // The model inline, the dialog's copy: its panel offers *Larger*, and its legend says what the marks mean.
  const model = panel(/ flow$/)!;
  expect(text(model.querySelector("header button.tf-open"))).toBe("Larger");
  expect(text(model.querySelector(".tf-model-legend"))).toContain("a step it reached, by its number");

  // The facts flow in their panel; the variables are each name's life.
  expect(panel("Facts")!.querySelectorAll(".tf-facts-flow dt").length).toBeGreaterThan(3);
  expect(panel("Variables, from start to end")!.querySelectorAll(".tf-lives > .tf-life").length).toBeGreaterThan(0);
});

test("the run's table: a step's length to the millisecond from the run's start, the failed one in its tone, two calls in a cell", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel("The run, step by step")).length > 1, "the run's table never drew");
  const rows = rowsIn(panel("The run, step by step"));

  const began = rows.map((row) => text(cells(row)[3]));
  expect(began[0]).toBe("+0 ms");
  expect(began.every((said) => /^\+\d/.test(said))).toBe(true);
  // The clock time to the millisecond stands in its title.
  expect(cells(rows[1]!)[3]!.querySelector("time")!.getAttribute("title")).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  const took = rows.map((row) => text(cells(row)[4]));
  expect(took.every((said) => /^\d+(\.\d)? (ms|s)$|^\d+ min( \d+ s)?$/.test(said)), took.join(", ")).toBe(true);

  const failed = rows.filter((row) => row.classList.contains("tf-vt-tone-err"));
  expect(failed).toHaveLength(1);
  // Its first words, its number, take the tone; its span too.
  expect(cells(failed[0]!)[1]!.classList.contains("tf-vt-lead")).toBe(true);
  expect(failed[0]!.querySelector(".tf-vt-span-err")).not.toBeNull();

  const two = rows.find((row) => row.querySelectorAll(".tf-vt-chips .tf-cchip").length === 2);
  expect(two, "a lift's two calls").toBeDefined();
  expect([...two!.querySelectorAll(".tf-vt-chips .tf-cchip-name")].map(text)).toEqual(["Restow", "CRANE_LIFT"]);
});

test("a press anywhere on a step's row opens Trace at that step, in place, as a tab does", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel("The run, step by step")).length > 1, "the run's table never drew");
  const row = rowsIn(panel("The run, step by step"))[1]!;
  // On its span, not on a link.
  press(cells(row)[5]!);
  await until(() => /\?(.*&)?tab=trace/.test(location.hash) && /entry=\d+/.test(location.hash), `the row never opened Trace at its step: ${location.hash}`);
  expect(location.hash.startsWith(`${AT}?`)).toBe(true);
  await until(() => shown()?.querySelector(".tf-tl") != null, "Trace never drew");
  // The keys under the title, on this tab too.
  expect(keys()).toHaveLength(2);
});

test("a row of the lane's table opens its transfer's Trace, and J and K walk the lane's rows there", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel(/^With the same lane, /)).length > 1, "the lane's table never drew");
  const [first, second] = rowsIn(panel(/^With the same lane, /)).map((row) => lines(cells(row)[1])[0]!);
  press(cells(rowsIn(panel(/^With the same lane, /))[0]!)[1]!);
  await until(() => location.hash === `${YARD}/transfer/${first}?tab=trace`, `the row never opened its Trace: ${location.hash}`);
  await until(() => shown()?.querySelector(".tf-tl") != null, "Trace never drew");
  key("j");
  await until(() => location.hash === `${YARD}/transfer/${second}?tab=trace`, `J never walked to the next row: ${location.hash}`);
  key("k");
  await until(() => location.hash === `${YARD}/transfer/${first}?tab=trace`, `K never walked back: ${location.hash}`);
});
