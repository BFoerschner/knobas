/**
 * The *At a step* and *Changes* views of a *values by step* block over the fake (#2863): which view comes first, the pick
 * kept for the page, the picked column under the watch and the keys, and the name filter.
 */
import { afterEach, expect, test, vi } from "vitest";

import type { SourceView, ValueWrite } from "../../ipc/entity";
import { COUNTED, LONG, walkOn } from "./fake/views/adapter-page";
import { advanceWatch, atStep, changes, fakeClock, key, keyOn, NOON, openPage, press, reads, shown, text, until, usePageHarness, valueHistory, valuesGrid, valuesViews, YARD, type Handlers } from "./page-harness";

usePageHarness();
afterEach(() => {
  vi.restoreAllMocks();
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
});

/** A done *Load*, which keeps a start state, a done and a running *Discharge*, which keep none. */
const [LOAD, DISCHARGE, RUNNING] = ["feeder-89806315", "reefer-89806316", "reefer-89806319"] as const;
const DESK = "wasm-fixture:survey-desk";

async function openVariables(id: string, change?: (handlers: Handlers) => Handlers): Promise<void> {
  await openPage(`${YARD}/transfer/${id}?tab=variables`, change);
  await until(() => valuesViews().length === 3, "the values never drew");
}
const go = async (id: string): Promise<void> => {
  const left = shown()?.querySelector("h1");
  location.hash = `${YARD}/transfer/${id}?tab=variables`;
  await until(() => valuesViews().length === 3 && shown()?.querySelector("h1") !== left, "the next transfer never drew");
};
/** The fake with `view` picked on the page before. */
const picked = (view: string) => (handlers: Handlers): Handlers => ({ ...handlers, page_values_view: (args: Record<string, unknown>) => (args["page"] === DESK ? view : null) });

test("a short transfer opens in the grid and a long one at its focus, and a switch asks nobody", async () => {
  await openVariables(LONG);
  expect(valuesViews()).toEqual(["Grid", "At a step*", "Changes"]);
  expect(atStep.picked()).toBe("130");
  expect(atStep().steps.slice(0, 2)).toEqual(["Before entry 27", expect.stringMatching(/^6 \d+$/)]);
  reads.length = 0;
  // Each press draws at once: no wait between it and what is read here.
  valuesViews.show("Changes");
  expect(valuesViews()).toEqual(["Grid", "At a step", "Changes*"]);
  expect(changes().length).toBeGreaterThan(0);
  valuesViews.show("Grid");
  expect(valuesGrid().columns.at(-1)).toBe("130*");
  valuesViews.show("At a step");
  expect(atStep.picked()).toBe("130");
  expect(text(shown())).toContain("Showing entries 27 to 526 of 527.");
  expect(reads).toEqual([]);
});

test("a picked view is kept for the page: the next transfer opens in it, short or long", async () => {
  const kept: unknown[] = [];
  await openVariables(DISCHARGE, (handlers) => ({
    ...handlers,
    set_page_values_view: (args: Record<string, unknown>) => {
      kept.push([args["page"], args["view"]]);
      return handlers["set_page_values_view"]!(args);
    },
  }));
  expect(valuesViews()).toEqual(["Grid*", "At a step", "Changes"]);
  valuesViews.show("Changes");
  await go(LOAD);
  expect(valuesViews()).toEqual(["Grid", "At a step", "Changes*"]);
  await go(COUNTED);
  expect(valuesViews()).toEqual(["Grid", "At a step", "Changes*"]);
  expect(kept).toEqual([[DESK, "changes"]]);
});

test("the view that came first is picked too by a press on it, and a block that began empty opens as its first names fit it", async () => {
  let last = 0;
  await openSliding(() => {
    const view = sliding(last, last === 0 ? 1 : 12);
    const block = view.sections[0]!.blocks[1]!;
    if (last === 0 && block.type === "values_by_step") Object.assign(block, { columns: [], writes: [], before: undefined, focus: undefined, window: undefined });
    return view;
  }, "No values are recorded.");
  last = 500;
  await advanceWatch(2_000);
  await until(() => valuesViews().length === 3, "the first names never drew");
  expect(valuesViews()).toEqual(["Grid", "At a step*", "Changes"]);
  valuesViews.show("At a step");
  await go(DISCHARGE);
  expect(valuesViews()).toEqual(["Grid", "At a step*", "Changes"]);
});

test("a kept view whose read fails is asked for again, and the block draws meanwhile", async () => {
  let reads = 0;
  await openVariables(DISCHARGE, (handlers) => ({
    ...handlers,
    page_values_view: () => {
      reads += 1;
      return reads < 3 ? Promise.reject({ code: "not_ready", message: "starting" }) : "changes";
    },
  }));
  expect(valuesViews(), "both reads failed: the view that fits").toEqual(["Grid*", "At a step", "Changes"]);
  expect(reads).toBe(2);
  await go(LOAD);
  await until(() => valuesViews()[2] === "Changes*", "the kept view was never asked for again");
  expect(reads).toBe(3);
});

test("the next start opens in the view the page kept", async () => {
  await openVariables(LONG, picked("grid"));
  expect(valuesViews()).toEqual(["Grid*", "At a step", "Changes"]);
});

test("a pick that could not be kept says so and goes back to the view it was", async () => {
  await openVariables(DISCHARGE, (handlers) => ({ ...handlers, set_page_values_view: () => Promise.reject({ code: "internal", message: "the disk is full" }) }));
  valuesViews.show("Changes");
  await until(() => valuesViews()[0] === "Grid*", "the switch never went back");
  expect(document.body.textContent).toContain("the disk is full");
});

test("at a step: its writes first with what each was before, then the rest with the step that last wrote it", async () => {
  await openVariables(LOAD);
  valuesViews.show("At a step");
  expect(atStep().steps).toEqual(["Start", "Pick 3", "Lift 4", "Lash 5", "Seal 3", "Sail 3*"].map((step) => expect.stringMatching(new RegExp(`^${step.replace(/ \d/, " \\d").replace("*", "\\*")}$`))));
  press(atStep.step("Lift"));
  expect(atStep.picked()).toBe("Lift");
  const { title, rows } = atStep();
  expect(title).toBe("Lift");
  const rest = rows.findIndex(([first]) => first!.startsWith("Its own"));
  expect(rows.slice(0, rest)).toEqual(
    expect.arrayContaining([["Changed here"], ["status", "lifting", "was picking"], ["bay", "B29", "new"], ["crane local to Lift", "STS-05", "new"], ["ordersOut", "ordersOut", "new"]]),
  );
  expect(rows.slice(0, rest)).toHaveLength(5);
  // No local name stands yet that Lift left alone, and what later steps write isn't there.
  expect(rows.slice(rest)).toEqual([
    ["Its own, left alone"],
    ["carrier", "Nordhafen Feeder", "Start"],
    ["container", "QWRU 1266243", "Start"],
    ["instructions", expect.stringContaining("Keep upright."), "Start"],
    ["statusIn", "statusIn", "since Pick"],
  ]);
  // Two writes of one name in one step are two rows, and a local name its step let go is gone.
  press(atStep.step("Sail"));
  expect(atStep().rows.filter(([name]) => name === "status")).toEqual([["status", "sailing", "was sealing"], ["status", "done", "was sailing"]]);
  press(atStep.step("Lash"));
  expect(atStep().rows).toContainEqual(["crane local to Lift", "gone", "was STS-05"]);
  press(atStep.step("Start"));
  expect(atStep().rows.map(([name]) => name)).not.toContain("Changed here");
  expect(atStep().rows).toContainEqual(["status", "booked", ""]);
});

test("the up and down keys move the picked step, stop at the ends and leave a field alone", async () => {
  await openVariables(LOAD, picked("at_step"));
  expect(atStep.picked()).toBe("Sail");
  key("ArrowUp");
  expect(atStep.picked()).toBe("Seal");
  for (let n = 0; n < 9; n += 1) key("ArrowUp");
  expect(atStep.picked()).toBe("Start");
  key("ArrowDown");
  expect(atStep.picked()).toBe("Pick");
  for (let n = 0; n < 9; n += 1) key("ArrowDown");
  expect(atStep.picked()).toBe("Sail");
  // From the list itself, the focus goes with the pick.
  keyOn(atStep.step("Sail"), "ArrowUp");
  await until(() => text(document.activeElement).startsWith("Seal"), "the focus stayed behind");
  // `↑` `↓` stay the list's, and the page keys go to the page, whose values they read on.
  keyOn(atStep.step("Seal"), "PageDown");
  expect(document.activeElement?.matches(".tf-scroller"), "PageDown scrolled the steps").toBe(true);
  expect(atStep.picked()).toBe("Seal");
  valuesViews.show("Changes");
  keyOn(changes.field(), "ArrowUp");
  valuesViews.show("At a step");
  expect(atStep.picked(), "kept while another view stood, and no key moved it there").toBe("Seal");
});

test("at a step follows a running transfer's newest step until one is picked, and then stays on it", async () => {
  fakeClock();
  await openVariables(RUNNING, picked("at_step"));
  const first = atStep.picked();
  const before = atStep().steps.length;
  walkOn(1);
  await advanceWatch(2_000);
  await until(() => atStep().steps.length > before, "no step joined");
  expect(atStep.picked()).not.toBe(first);
  const newest = atStep.picked();
  press(atStep.step(newest));
  const list = atStep.step(first);
  walkOn(1);
  await advanceWatch(2_000);
  await until(() => atStep().steps.length > before + 1, "no second step joined");
  expect(atStep.picked()).toBe(newest);
  expect(atStep.step(first) === list, "the drawn steps stay").toBe(true);
  expect(valuesViews()).toEqual(["Grid", "At a step*", "Changes"]);
});

test("changes are every write in order, with its step, its time, what it was and what it is", async () => {
  await openVariables(DISCHARGE, picked("changes"));
  const rows = changes();
  const times = rows.map(([when]) => when);
  expect(times).toEqual([...times].sort());
  expect(rows[0]![0]).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  expect([...new Set(rows.map(([, step]) => step))]).toEqual(["Berth", "Unlash", "Lift", "Stack"]);
  expect(rows.filter(([, , name]) => name === "crane local to Lift").map((row) => row.slice(1))).toEqual([
    ["Lift", "crane local to Lift", "", "STS-04"],
    ["Stack", "crane local to Lift", "STS-04", "gone"],
  ]);
  expect(rows.filter(([, , name]) => name === "status").map((row) => row.slice(3)).at(-1)).toEqual(["stacking", "done"]);
});

test("the name filter narrows the changes to one name, and says how many it keeps", async () => {
  await openVariables(DISCHARGE, picked("changes"));
  const all = changes().length;
  expect(text(shown())).toContain(`${all} writes`);
  changes.filter("stat");
  expect(new Set(changes().map(([, , name]) => name))).toEqual(new Set(["status", "statusIn"]));
  changes.filter("status");
  expect(new Set(changes().map(([, , name]) => name))).toEqual(new Set(["status"]));
  expect(text(shown())).toContain(`${changes().length} of ${all} writes`);
  changes.filter("ladder");
  expect(text(shown())).toContain("No write to a name with “ladder” in it.");
  keyOn(changes.field(), "Escape");
  expect(changes()).toHaveLength(all);
});

test("a watch read lands under the name filter, and leaves its words and the view", async () => {
  fakeClock();
  await openVariables(RUNNING, picked("changes"));
  // Typed and not left: a block that held it back would draw none of the next writes.
  changes.filter("status");
  changes.field().setSelectionRange(2, 4);
  const before = changes().length;
  const first = changes.element()!.querySelector("tbody tr");
  walkOn(1);
  await advanceWatch(2_000);
  await until(() => changes().filter(([, , name]) => name === "status").length > before, "the read never landed");
  expect(changes.field().value).toBe("status");
  expect(document.activeElement).toBe(changes.field());
  expect([changes.field().selectionStart, changes.field().selectionEnd], "the caret stays").toEqual([2, 4]);
  expect(new Set(changes().map(([, , name]) => name))).toEqual(new Set(["status"]));
  expect(changes.element()!.querySelector("tbody tr") === first, "the drawn rows stay").toBe(true);
});

/** A running item's values over a window of `many` passes of two entries each, the newest `last`: each pass lets go of `box` and sets it anew. */
function sliding(last: number, many: number): SourceView {
  const passes = Array.from({ length: many }, (_, n) => last - many + 1 + n);
  const [first, end] = [passes[0]! * 2, last * 2 + 1];
  const value = (n: number) => ({ type: "text" as const, text: `box ${n}` });
  const write = (entry: number, rest: Partial<ValueWrite>): ValueWrite => ({ name: "box", local: "local to Scan", entry, at: new Date(NOON + entry * 1_000).toISOString(), ...rest });
  return {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "A long one", chip: "running", tone: "info", sub: null, facts: [], actions: [], pace: "2s" },
          {
            type: "values_by_step",
            columns: passes.map((n) => ({ label: String(n), tone: n === last ? "info" : "ok", first: n * 2, last: n * 2 + 1 })),
            writes: passes.flatMap((n) => [write(n * 2, { before: value(n - 1) }), write(n * 2 + 1, { after: value(n) })]),
            before: { label: `Before entry ${first}`, values: [{ name: "box", local: "local to Scan", value: value(passes[0]! - 1) }] },
            focus: end,
            window: { first, last: end, total: end + 1 },
          },
        ],
      },
    ],
  };
}
/** Opens {@link sliding} with each read answered by `view`. */
async function openSliding(view: () => SourceView, says?: string): Promise<void> {
  fakeClock();
  await openPage(`${YARD}/sliding`, (handlers) => ({
    ...handlers,
    page_view: (args: Record<string, unknown>) => ((args["address"] as { path: string }).path === "sliding" ? view() : handlers["page_view"]!(args)),
  }));
  await until(() => (says === undefined ? valuesViews().length === 3 : text(shown()).includes(says)), "the values never drew");
}

test("a name gone and set anew in one step says both, and a picked step stays picked as its window slides past it", async () => {
  // Rows of 26 px in a side of 260, as a browser lays them out.
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(26);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(260);
  // jsdom has no `scrollIntoView`: the steps the page is asked to bring into view.
  const brought: string[] = [];
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      if (this.closest('[aria-label="Pick a step"]') !== null) brought.push(text(this.children[1]));
    },
  });
  let last = 500;
  await openSliding(() => sliding(last, 40));
  expect(atStep.picked()).toBe("500");
  expect(atStep().rows).toEqual([["Changed here"], ["box local to Scan", "gone", "was box 499"], ["box local to Scan", "box 500", "new"]]);
  // 41 rows, the last one in view.
  expect(atStep.side().scrollTop).toBe(41 * 26 + 8 - 260);
  press(atStep.step("470"));
  // The row of 470 is the eleventh: the side scrolls just as far as it takes.
  expect(atStep.side().scrollTop).toBe(10 * 26);
  expect(brought).toEqual(["470"]);
  last = 503;
  await advanceWatch(2_000);
  await until(() => atStep().steps.at(-1)!.startsWith("503"), "the next read never landed");
  expect(atStep.picked()).toBe("470");
  expect(atStep.side().scrollTop, "three steps went at its start").toBe(7 * 26);
  // Slid out: it's part of what stood before the window.
  last = 520;
  await advanceWatch(2_000);
  await until(() => atStep().steps.at(-1)!.startsWith("520"), "the read after never landed");
  expect(atStep.picked()).toBe("Before entry 962");
  expect(atStep().rows).toEqual([["Local"], ["box local to Scan", "box 480", ""]]);
  expect(brought, "no read moves the page").toEqual(["470"]);
});

test("a block with a start state alone draws it in each view, and one with nothing draws no view", async () => {
  let held = ["carrier"];
  await openSliding(() => {
    const view = sliding(0, 1);
    const values = held.map((name) => ({ name, value: { type: "text" as const, text: "set" } }));
    view.sections[0]!.blocks[1] = { type: "values_by_step", columns: [], writes: [], before: { label: "Start", values } };
    return view;
  });
  expect(valuesViews()[0]).toBe("Grid*");
  valuesViews.show("At a step");
  expect(atStep()).toEqual({ steps: ["Start*"], title: "Start", rows: [["Its own"], ["carrier", "set", ""]] });
  key("ArrowDown");
  expect(atStep.picked(), "there is no other").toBe("Start");
  press([...atStep.element()!.querySelectorAll("button")].find((b) => text(b) === "carrier")!);
  expect(valueHistory()).toEqual({ name: "carrier", writes: [["Start*", "set"]] });
  valuesViews.show("Changes");
  expect(text(shown())).toContain("Nothing was written yet.");
  held = [];
  await advanceWatch(2_000);
  await until(() => text(shown()).includes("No values are recorded."), "the empty read never landed");
  expect([valuesViews(), valueHistory()]).toEqual([[], null]);
});

test("changes keep their drawn rows as a window slides on", async () => {
  let last = 500;
  await openSliding(() => sliding(last, 12));
  valuesViews.show("Changes");
  const row = () => [...changes.element()!.querySelectorAll("tbody tr")].find((tr) => text(tr).includes("box 495") && text(tr).includes("gone"));
  expect(changes()).toHaveLength(24);
  const stood = row();
  expect(stood === undefined).toBe(false);
  last = 503;
  await advanceWatch(2_000);
  await until(() => changes().some(([, step]) => step === "503"), "the next read never landed");
  expect(changes()).toHaveLength(24);
  expect(row() === stood).toBe(true);
});
