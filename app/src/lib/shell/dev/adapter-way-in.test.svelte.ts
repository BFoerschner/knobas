/**
 * A transfer's *Overview* as the way in (#2972) over the fake backend, as the fixture's 1.17.0 build draws it, laid out
 * as the mockup's: its keys as chips under the title on every tab; where it failed its problem, else a lead; the ways in
 * under it, the first the primary; and its blocks in boxed panels, the run, what started it and what it started, and
 * what the server logged, beside the model and the lane. No facts, messages or variables stand on it. The run's table: a press anywhere on a row opens *Trace* at its step, *Began* is said from the run's
 * start and *Took* to the millisecond, the failed step is drawn in the error's tone, a lift's two calls stand in one
 * cell, and what each step set. The lane's table opens each transfer's *Trace*, and `J` and `K` walk its rows there.
 */
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { cells, openPage, pill, pills, press, reads, shown, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** A failed rail transfer: its *Lift* called the lane's *Restow*. */
const FAILED = "rail-89806311";
const AT = `${YARD}/transfer/${FAILED}`;
/** A reefer transfer that is done, its flow with no loop. */
const DONE = "reefer-89806316";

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

test("a failed transfer's Overview: its keys under the title, its problem, the ways in, and its blocks in panels", async () => {
  await openPage(AT);
  await until(() => panel(/^With the same lane, /) !== undefined, "the panels never drew");

  expect(keys()).toEqual([expect.stringMatching(/^Container=\S/), expect.stringMatching(/^Bay=\d+$/)]);
  // Its problem says what a lead would: no lead, and the problem headed by the step that failed and how long it ran.
  expect(shown()!.querySelector(".tf-blead")).toBeNull();
  const problem = shown()!.querySelector(".tf-problem")!;
  expect(text(problem.querySelector(".tf-problem-h, h2, h3, strong") ?? problem)).toMatch(/Step \d+, \w+, failed after \d/);

  const ways = [...shown()!.querySelectorAll<HTMLAnchorElement>(".tf-blinks a")];
  // The step that failed, then the problem's own links, then the ways on.
  expect(ways.map(text)).toEqual(["Open the step that failed", "Message read: statusIn", "Answer: ordersOut", "Step through it", "What it changed"]);
  // The design system's buttons, the first the primary.
  expect(ways.map((way) => way.classList.contains("tf-primary"))).toEqual([true, false, false, false, false]);
  expect(ways.some((way) => way.classList.contains("tf-sm"))).toBe(false);
  expect(ways[0]!.getAttribute("href")).toMatch(/\?.*tab=trace/);
  expect(ways[4]!.getAttribute("href")).toMatch(/tab=changes/);
  // The problem, then the ways on.
  expect(problem.compareDocumentPosition(ways[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

  const headings = panels().map((one) => text(one.querySelector("h3")));
  // The main column, then the side column; nothing under them.
  expect(headings).toEqual([
    "The run, step by step",
    "What started it and what it started",
    "What the server logged for it",
    expect.stringMatching(/ flow$/),
    expect.stringMatching(/^With the same lane, /),
  ]);
  expect(text(panel("The run, step by step")!.querySelector(".tf-bpanel-sub"))).toBe("a row opens the step in the trace");
  const columns = shown()!.querySelector(".tf-blk > .tf-bcols")!.parentElement!;
  expect(columns.nextElementSibling, "a block under the columns").toBeNull();
  expect(shown()!.querySelector(".tf-facts-flow, .tf-filelist, .tf-lives")).toBeNull();

  // The call tree in its panel, the one tree on the page, this transfer's row marked.
  const calls = panel("What started it and what it started")!;
  expect(shown()!.querySelectorAll(".tf-ctree")).toHaveLength(1);
  expect(calls.querySelector(".tf-bpanel-box > .tf-ctree")).not.toBeNull();
  expect(calls.querySelector("[aria-current=page]")).not.toBeNull();

  // What the server logged: a timeline with no bar, each entry's step at the row's end, the count line as the foot.
  const log = panel("What the server logged for it")!;
  expect(log.querySelector(".tf-tl-bar")).toBeNull();
  const logged = [...log.querySelectorAll<HTMLElement>(".tf-tl-e")];
  expect(logged.length).toBeGreaterThan(1);
  expect(text(logged[0]!.querySelector(".tf-tl-at"))).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  expect(text(logged[0]!.querySelector(".tf-tl-label"))).toMatch(/^step 1, \w+/);
  expect(text(log.querySelector("header a.tf-bpanel-link"))).toBe("every entry");

  // The lane's table, none of whose columns has a label, draws no header row.
  expect(panel(/^With the same lane, /)!.querySelector(".tf-vt-head")!.classList.contains("tf-vt-headless")).toBe(true);

  // The model inline, the dialog's copy: its panel offers *Larger*, and its legend says what the marks mean.
  const model = panel(/ flow$/)!;
  expect(text(model.querySelector("header button.tf-open"))).toBe("Larger");
  expect(text(model.querySelector(".tf-model-legend"))).toContain("a step it reached, by its number");
});

test("a done transfer's Overview opens with its lead, and its ways in name its slowest step", async () => {
  await openPage(`${YARD}/transfer/${DONE}`);
  await until(() => panel(/^With the same lane, /) !== undefined, "the panels never drew");
  expect(text(shown()!.querySelector(".tf-blead"))).toMatch(/^\d+ steps, \d+ messages? written\. No step reported a problem\.$/);
  expect(shown()!.querySelector(".tf-problem")).toBeNull();
  const ways = [...shown()!.querySelectorAll<HTMLAnchorElement>(".tf-blinks a")].map(text);
  expect(ways[0]).toBe("Step through it");
  expect(ways[1]).toMatch(/^The slowest step: \w+, \d+ % of the time$/);
  expect(ways.slice(2)).toEqual(["Where it ended", "What it changed"]);
});

test("the run's table: a step's length to the millisecond from the run's start, the failed one in its tone, two calls in a cell", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel("The run, step by step")).length > 1, "the run's table never drew");
  const rows = rowsIn(panel("The run, step by step"));

  const began = rows.map((row) => text(cells(row)[2]));
  expect(began[0]).toBe("+0 ms");
  expect(began.every((said) => /^\+\d/.test(said))).toBe(true);
  // The clock time to the millisecond stands in its title.
  expect(cells(rows[1]!)[2]!.querySelector("time")!.getAttribute("title")).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  const took = rows.map((row) => text(cells(row)[3]));
  expect(took.every((said) => /^\d+ ms$|^\d+\.\d\d s$|^\d+ min( \d+ s)?$/.test(said)), took.join(", ")).toBe(true);

  const failed = rows.filter((row) => row.classList.contains("tf-vt-tone-err"));
  expect(failed).toHaveLength(1);
  // Its first words, its number, take the tone; its span too.
  expect(cells(failed[0]!)[0]!.classList.contains("tf-vt-lead")).toBe(true);
  expect(failed[0]!.querySelector(".tf-span-err")).not.toBeNull();
  // With no state column, the row says its word before its first words, to a screen reader.
  expect(text(cells(failed[0]!)[0]!.querySelector(".tf-sr"))).toBe("Error:");
  // A run's table, which says a column from a start, draws its names strong; no other column is.
  expect(rows.every((row) => cells(row)[1]!.classList.contains("tf-vt-strong"))).toBe(true);
  expect(rows.every((row) => cells(row).filter((cell) => cell.classList.contains("tf-vt-strong")).length === 1)).toBe(true);

  const two = rows.find((row) => row.querySelectorAll(".tf-vt-chips .tf-cchip").length === 2);
  expect(two, "a lift's two calls").toBeDefined();
  expect([...two!.querySelectorAll(".tf-vt-chips .tf-cchip-name")].map(text)).toEqual(["Restow", "CRANE_LIFT"]);
  // What each step set, by name.
  expect(text(cells(rows[0]!)[6])).toMatch(/^\w+(, \w+)*/);
});

test("a press anywhere on a step's row opens Trace at that step, in place, as a tab does", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel("The run, step by step")).length > 1, "the run's table never drew");
  const row = rowsIn(panel("The run, step by step"))[1]!;
  // On its span, not on a link.
  press(cells(row)[4]!);
  await until(() => /\?(.*&)?tab=trace/.test(location.hash) && /entry=\d+/.test(location.hash), `the row never opened Trace at its step: ${location.hash}`);
  expect(location.hash.startsWith(`${AT}?`)).toBe(true);
  await until(() => shown()?.querySelector(".tf-tl:not(.tf-tl-panelled)") != null, "Trace never drew");
  // The keys under the title, on this tab too.
  expect(keys()).toHaveLength(2);
});

test("a row of the lane's table opens its transfer's Trace, and J and K walk the lane's rows there", async () => {
  await openPage(AT);
  await until(() => rowsIn(panel(/^With the same lane, /)).length > 1, "the lane's table never drew");
  const [first, second] = rowsIn(panel(/^With the same lane, /)).map((row) => text(cells(row)[2]!.querySelector(".tf-cchip-name")));
  press(cells(rowsIn(panel(/^With the same lane, /))[0]!)[0]!);
  await until(() => location.hash === `${YARD}/transfer/${first}?tab=trace`, `the row never opened its Trace: ${location.hash}`);
  await until(() => shown()?.querySelector(".tf-tl:not(.tf-tl-panelled)") != null, "Trace never drew");
  key("j");
  await until(() => location.hash === `${YARD}/transfer/${second}?tab=trace`, `J never walked to the next row: ${location.hash}`);
  key("k");
  await until(() => location.hash === `${YARD}/transfer/${first}?tab=trace`, `K never walked back: ${location.hash}`);
});

test("a picker in a panel's stack is pressed as any filter is: the address changes and the view is read for it (#3014)", async () => {
  await openPage(AT, (handlers) => {
    const orig = handlers["page_view"]!;
    const view = (pressed: boolean): SourceView => ({
      actions: [],
      sections: [
        {
          id: "page",
          title: "Yard",
          count: null,
          deferred: false,
          blocks: [
            { type: "page_head", crumbs: [], title: "A lane", chip: null, tone: null, sub: null, facts: [], actions: [] },
            {
              type: "panel",
              heading: "With the same ORDER_NUMBER",
              block: {
                type: "stack",
                blocks: [
                  { type: "filters", pills: [{ label: "This scenario", key: "state", value: "failed", count: null, tone: null }], search: null, range: null, note: null },
                  { type: "text", text: pressed ? "Of this scenario" : "Of every scenario", markdown: false },
                ],
              },
            },
          ],
        },
      ],
    });
    return {
      ...handlers,
      page_view: (args: Record<string, unknown>) => {
        const address = args["address"] as { path: string; state: Record<string, string[]> };
        return address.path === `transfer/${FAILED}` ? view(address.state["state"]?.[0] === "failed") : orig(args);
      },
    };
  });
  await until(() => pills().length === 1, "the picker never drew");
  expect(text(panel("With the same ORDER_NUMBER"))).toContain("Of every scenario");
  reads.length = 0;
  press(pill("This scenario"));
  await until(() => text(panel("With the same ORDER_NUMBER")).includes("Of this scenario"), "the pill's answer never drew");
  expect(location.hash).toBe(`${AT}?state=failed`);
  expect(reads[0]).toBe(`a-yard transfer/${FAILED}?state=failed`);
  expect(pills()).toEqual(["This scenario*"]);
});
