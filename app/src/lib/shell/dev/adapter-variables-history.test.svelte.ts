/**
 * A name's history in a *values by step* block over the fake (#2864): a press on it in any view opens every write of it
 * beside the view, from the block's own data, and `Esc`, a second press and nothing a read brings close it.
 */
import { afterEach, expect, test, vi } from "vitest";

import { LONG, STOPPED_COUNT, walkOn } from "./fake/views/adapter-page";
import { advanceWatch, atStep, button, changes, fakeClock, key, openSliding, openVariables, press, reads, said, shown, slidingValues, text, unfixedViews, until, usePageHarness, valueHistory, valuesGrid, valuesViews, viewPicked, withValues, wrote, YARD } from "./page-harness";

usePageHarness();
afterEach(() => {
  getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
});

/** A done *Load*, which keeps a start state, and a running *Discharge*, which keeps none. */
const [LOAD, RUNNING] = ["feeder-89806315", "reefer-89806319"] as const;

/** The name's button in `box`, which opens its history. */
const nameIn = (box: Element | null | undefined, name: string): HTMLButtonElement => {
  const found = [...(box?.querySelectorAll("button") ?? [])].find((b) => text(b) === name);
  if (!found) throw new Error(`no name ${name}`);
  return found;
};
/** The steps of the open history, the one it was opened at marked `*`. */
const steps = () => valueHistory()?.writes.map(([step]) => step) ?? null;

test("a cell of the grid opens its name's history beside it, at the write that stands there, and nothing is read", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  valuesGrid.scroller().scrollLeft = 40;
  reads.length = 0;
  press(valuesGrid.cell("status", "Lift"));
  const time = expect.stringMatching(/^\d\d:\d\d:\d\d\.\d{3}$/);
  expect(valueHistory()).toEqual({
    name: "status",
    writes: [
      ["Start", "booked"],
      ["Pick", time, "booked → picking"],
      ["Lift*", time, "picking → lifting"],
      ["Lash", time, "lifting → lashing"],
      ["Seal", time, "lashing → sealing"],
      ["Sail", time, "sealing → sailing"],
      ["Sail", time, "sailing → done"],
    ],
  });
  // Where a value only holds, the write that set it; before the first column, what stood there.
  press(valuesGrid.cell("crane", "Lift"));
  expect(valueHistory()).toEqual({ name: "crane", writes: [["Lift*", time, "STS-05"], ["Lash", time, "STS-05 → gone"]] });
  press(valuesGrid.cell("carrier", "Seal"));
  expect(steps()).toEqual(["Start*"]);
  press(valuesGrid.cell("status", "Start"));
  expect(steps()![0]).toBe("Start*");
  expect(valuesGrid.scroller().scrollLeft, "the grid stays where it is").toBe(40);
  expect(reads).toEqual([]);
});

test("the page scrolls nowhere as a history opens, through a read and as it closes, in every view", async () => {
  // jsdom lays nothing out, so where the history stands is the stylesheet's; this is that nothing asks the page to move.
  const brought: Element[] = [];
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      if (this.closest(".tf-vbs") !== null) brought.push(this);
    },
  });
  fakeClock();
  await openVariables(RUNNING, viewPicked("grid"));
  const page = shown()!.querySelector<HTMLElement>(".tf-scroller")!;
  page.scrollTop = 900;
  const boxes = { Grid: () => valuesGrid.element(), "At a step": () => atStep.element(), Changes: () => shown()!.querySelector(".tf-vbs-view") };
  for (const [view, box] of Object.entries(boxes)) {
    valuesViews.show(view);
    // The folded *Changes* (#2948) draws a name in a row the filter opens.
    // The folded *Changes* (#2948) draws a name in a row the filter opens; left, the field takes no `Esc`.
    if (view === "Changes") {
      changes.filter("status");
      changes.field().blur();
    }
    // By `Esc`, by a second press on the name, and by its button, each after a read that added to it.
    for (const close of [() => key("Escape"), () => press(nameIn(box(), "status")), () => press(valueHistory.element()!.querySelector("button")!)]) {
      press(nameIn(box(), "status"));
      expect(valueHistory()?.name, view).toBe("status");
      reads.length = 0;
      walkOn(1);
      await advanceWatch(2_000);
      await until(() => reads.length > 0, "the watch never read");
      close();
      expect(valueHistory(), view).toBeNull();
    }
  }
  expect([page.scrollTop, brought]).toEqual([900, []]);
});

test("a name opens its history in every view, whose own place stays", async () => {
  await openVariables(LOAD, viewPicked("at_step"));
  press(atStep.step("Lash"));
  reads.length = 0;
  press(nameIn(atStep.element(), "bay"));
  // Lash left it alone: the write that stands is Lift's.
  expect(steps()).toEqual(["Lift*"]);
  expect(atStep.picked()).toBe("Lash");
  press([...atStep.element()!.querySelectorAll("tbody tr")].find((row) => text(row).startsWith("status"))!.children[1]!);
  expect(steps()).toEqual(["Start", "Pick", "Lift", "Lash*", "Seal", "Sail", "Sail"]);
  // The steps walk on beside it.
  key("ArrowUp");
  expect(atStep.picked()).toBe("Lift");
  expect(valueHistory()?.name).toBe("status");
  // Its name is the button that opened it, whichever step stands by now.
  press(nameIn(atStep.element(), "status"));
  expect(valueHistory()).toBeNull();
  press(nameIn(atStep.element(), "status"));
  expect(steps()![2]).toBe("Lift*");

  valuesViews.show("Changes");
  expect(valueHistory()?.name, "a switch leaves it open").toBe("status");
  changes.filter("statusIn");
  press(nameIn(changes.element(), "statusIn"));
  expect(valueHistory()?.name).toBe("statusIn");
  expect(steps()).toEqual(["Pick*", "Sail"]);
  expect(changes()).toHaveLength(2);
  valuesViews.show("Grid");
  press(nameIn(valuesGrid.element(), "ordersOut"));
  expect(steps()).toEqual(["Lift"]);
  expect(reads).toEqual([]);
});

test("a second press closes it, and so does Esc, before it leaves the page", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  press(valuesGrid.cell("status", "Lift"));
  press(valuesGrid.cell("status", "Lash"));
  expect(steps()![3], "another cell of the name moves the mark").toBe("Lash*");
  press(valuesGrid.cell("status", "Lash"));
  expect(valueHistory()).toBeNull();
  press(nameIn(valuesGrid.element(), "bay"));
  expect(nameIn(valuesGrid.element(), "bay").getAttribute("aria-expanded")).toBe("true");
  press(nameIn(valuesGrid.element(), "bay"));
  expect(valueHistory()).toBeNull();

  press(nameIn(valuesGrid.element(), "bay"));
  press(valuesGrid.cell("bay", "Seal"));
  expect(steps(), "opened by its name, a value of it marks its write").toEqual(["Lift*"]);
  const at = location.hash;
  key("Escape");
  expect(valueHistory()).toBeNull();
  expect(location.hash).toBe(at);
  press(nameIn(valuesGrid.element(), "bay"));
  press(shown()!.querySelector('button[aria-label="Close the history"]')!);
  expect(valueHistory()).toBeNull();
});

test("a press that selects a value's words, or follows its chip, opens nothing", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  const cell = valuesGrid.cell("status", "Lift");
  getSelection()!.selectAllChildren(cell);
  press(cell);
  expect(valueHistory()).toBeNull();
  getSelection()!.removeAllRanges();
  press(valuesGrid.cell("ordersOut", "Lift").querySelector("a")!);
  await until(() => location.hash.includes("tab=messages"), "the chip opened nothing");
});

test("a message in the history opens Messages at that version, where one written again offers the comparison", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  press(nameIn(valuesGrid.element(), "statusIn"));
  expect(valueHistory()!.writes.map((row) => row.at(-1))).toEqual(["statusIn", "statusIn → statusIn · written again"]);
  const again = [...valueHistory.element()!.querySelectorAll("a")].find((a) => text(a) === "statusIn · written again")!;
  press(again);
  await until(() => location.hash === `${YARD}/transfer/${LOAD}?message=${LOAD}-m5&tab=messages`, "the message's address never opened");
  await until(() => shown()?.textContent?.includes("Compare with before") === true, "the comparison is not offered");
  expect(button("Compare with before").disabled).toBe(false);
});

test("back from a message the picked step, the filter and the open history are as they were, for that transfer alone", async () => {
  await openVariables(LONG, viewPicked("at_step"));
  press(atStep.step("47"));
  press(nameIn(atStep.element(), "box"));
  valuesViews.show("Changes");
  changes.filter("statusIn");
  const at = steps();
  press(changes.element()!.querySelector("tbody a")!);
  await until(() => location.hash.includes("tab=messages") && valuesViews().length === 0, "the message never opened");
  history.back();
  await until(() => valuesViews().length === 3, "the values never drew again");
  expect(changes.field().value).toBe("statusIn");
  const listed = changes.writes();
  expect(listed.length > 0 && listed.every(([, , name]) => name === "statusIn")).toBe(true);
  expect([valueHistory()?.name, steps()]).toEqual(["box", at]);
  valuesViews.show("At a step");
  expect(atStep.picked()).toBe("47");
  // A closed history stays closed, and another transfer begins at its own focus.
  key("Escape");
  location.hash = `${YARD}/transfer/${LOAD}?tab=variables`;
  await until(() => atStep().steps.some((step) => step.startsWith("Sail")), "the next transfer never drew");
  expect([atStep.picked(), valueHistory()]).toEqual(["Sail", null]);
  location.hash = `${YARD}/transfer/${LONG}?tab=variables`;
  await until(() => atStep().steps.some((step) => step.startsWith("47")), "the first transfer never drew again");
  expect([atStep.picked(), valueHistory()]).toEqual(["47", null]);
});

test("another view state of the same transfer begins at its own focus, and each keeps its own place", async () => {
  await openVariables(LONG, viewPicked("at_step"));
  press(atStep.step("47"));
  press(nameIn(atStep.element(), "box"));
  // The same path, so what is drawn stays until the answer lands over it, the block in the same place.
  location.hash = `${YARD}/transfer/${LONG}?entry=40&tab=variables`;
  await until(() => atStep.picked() === "10", "the entry's own step never drew");
  expect(valueHistory()).toBeNull();
  press(atStep.step("12"));
  history.back();
  await until(() => atStep.picked() === "47", "the first address's step never drew again");
  expect(valueHistory()?.name).toBe("box");
  history.forward();
  await until(() => atStep.picked() === "12", "the second address's step never drew again");
  expect(valueHistory()).toBeNull();
});

test("a view with two such blocks keeps no place, since each would take the other's", async () => {
  const two = () => {
    const view = sliding(500, 6);
    view.sections[0]!.blocks.push(structuredClone(view.sections[0]!.blocks[1]!));
    return view;
  };
  await openSliding(two, viewPicked("at_step"));
  await until(() => valuesViews().length >= 3, "the values never drew");
  press(atStep.step("498"));
  expect(atStep.picked()).toBe("498");
  location.hash = `${YARD}/transfer/${LOAD}?tab=variables`;
  await until(() => atStep().steps.some((step) => step.startsWith("Sail")), "the next transfer never drew");
  history.back();
  await until(() => atStep().steps.some((step) => step.startsWith("498")), "the two never drew again");
  expect(atStep.picked()).toBe("500");
});

test("a watch read keeps it open and adds what was written since", async () => {
  fakeClock();
  await openVariables(RUNNING, viewPicked("grid"));
  press(valuesGrid.cell("status", "Berth"));
  const before = steps()!;
  const first = valueHistory.element()!.querySelector("li");
  walkOn(1);
  await advanceWatch(2_000);
  await until(() => (steps()?.length ?? 0) > before.length, "no write joined");
  expect(steps()!.slice(0, before.length)).toEqual(before);
  expect(valueHistory.element()!.querySelector("li") === first, "the drawn writes stay").toBe(true);
});

test("a name set and gone in every pass says each, and a value longer than its room is drawn whole on a press", async () => {
  await openVariables(STOPPED_COUNT, viewPicked("grid"));
  press(nameIn(valuesGrid.element(), "reader"));
  expect(valueHistory()!.writes.map(([step, , words]) => [step, words!.replace(/RDR-\d/g, "RDR")])).toEqual(
    ["B01", "B02", "B03"].flatMap((pass) => [[pass, "RDR"], [pass, "RDR → gone"]]),
  );
  press(nameIn(valuesGrid.element(), "packingList"));
  const drawn = () => text(valueHistory.element()!.querySelector("li")).length;
  expect(drawn()).toBeLessThan(600);
  press(button("Show all"));
  expect(drawn()).toBeGreaterThan(50_000);
  expect(text(valueHistory.element())).toContain("The source cut it.");
  press(button("Show less"));
  expect(drawn()).toBeLessThan(600);
});

test("a value the adapter cut says so where it is the one before too, in every view", async () => {
  const cut = { type: "text" as const, text: "00001;", cut: true };
  await openSliding(() => withValues(sliding(500, 2), { writes: [wrote("list", 1_000, { before: cut, after: said("short") })] }), viewPicked("at_step"));
  await until(() => valuesViews().length === 3, "the values never drew");
  expect(atStep().rows).toContainEqual(["list", "short", "was 00001; cut"]);
  press(nameIn(atStep.element(), "list"));
  expect(valueHistory()!.writes.map((row) => row.at(-1))).toEqual(["00001; cut → short"]);
  valuesViews.show("Changes");
  changes.filter("list");
  expect(changes.writes().map((row) => row.slice(1))).toEqual([["= set", "list", "short", "00001; cut"]]);
});

test("in a windowed block it begins with what stood before the window", async () => {
  await openVariables(LONG, viewPicked("at_step"));
  press(nameIn(atStep.element(), "box"));
  expect(valueHistory()!.writes[0]).toEqual(["Before entry 27", "6"]);
  expect(steps()!.at(-1)).toBe("130*");
});

/** A running item over a window of `many` passes, the newest `last`: each lets go of `box` and sets it anew, and `once` was set in pass 495. */
const sliding = (last: number, many: number) =>
  slidingValues(
    last,
    many,
    2,
    (n, first) => [
      wrote("box", first, { before: said(`box ${n - 1}`) }),
      wrote("box", first + 1, { after: said(`box ${n}`) }),
      // Set and let go in one pass, so no later window holds it.
      ...(n === 495 ? [wrote("once", first + 1, { after: said("box 1") }), wrote("once", first + 1, { before: said("box 1") })] : []),
    ],
    [{ name: "box", value: said(`box ${last - many}`) }],
  );

test("as its window slides on, the history stays open at its write, and a name that left the window says so", async () => {
  fakeClock();
  let last = 500;
  await openSliding(() => sliding(last, 6), viewPicked("grid"));
  await until(() => valuesViews().length === 3, "the values never drew");
  press(valuesGrid.cell("box", "498"));
  expect(steps()).toEqual(["Before entry 990", "495", "495", "496", "496", "497", "497", "498", "498*", "499", "499", "500", "500"]);
  const stood = valueHistory.element()!.querySelector('li[aria-current="true"]');
  const slide = async (to: number) => {
    last = to;
    await advanceWatch(2_000);
    await until(() => valuesGrid().columns.at(-1) === `${to}*`, "the next read never landed");
  };
  // Rows of 50 px in a list of 150, scrolled to the fourth: both writes of 496 and the first of 497 are in view.
  const list = valueHistory.element()!.querySelector("ol")!;
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(50);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(150);
  vi.spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(function (this: HTMLElement) {
    return [...(this.parentElement?.children ?? [])].indexOf(this) * 50;
  });
  list.scrollTop = 150;
  await slide(501);
  expect(steps()!.slice(0, 4)).toEqual(["Before entry 992", "496", "496", "497"]);
  expect(list.scrollTop, "two writes went above the ones in view").toBe(50);
  // A value pressed past what the list shows brings its write into view, and none does on a read.
  press(valuesGrid.cell("box", "501"));
  expect([steps()!.indexOf("501*"), list.scrollTop]).toEqual([12, 13 * 50 - 150]);
  press(valuesGrid.cell("box", "498"));
  expect([steps()!.indexOf("498*"), list.scrollTop]).toEqual([6, 300]);
  list.scrollTop = 50;
  await slide(502);
  expect(steps()!.slice(0, 5)).toEqual(["Before entry 994", "497", "497", "498", "498*"]);
  expect(list.scrollTop, "496's went from its top, so 497's first is as near to its place as it gets").toBe(0);
  expect(valueHistory.element()!.querySelector('li[aria-current="true"]') === stood).toBe(true);
  await slide(505);
  expect(steps()!.some((step) => step!.endsWith("*")), "the write it was opened at is gone").toBe(false);

  await slide(500);
  press(nameIn(valuesGrid.element(), "once"));
  expect(valueHistory()!.writes.map((row) => row.at(-1))).toEqual(["box 1", "box 1 → gone"]);
  await slide(502);
  expect(valueHistory()).toEqual({ name: "once", writes: [] });
  expect(text(valueHistory.element())).toContain("Nothing of it");
});

test("a history that takes room from the grid leaves the pressed cell in view", async () => {
  // The box is 900 px wide, and 540 with the history beside it.
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => (valueHistory.element() === null ? 900 : 540));
  await openVariables(LONG, viewPicked("grid"));
  const scroller = valuesGrid.scroller();
  // The names' 230 px, the column before's 148 and 125 passes of 104: scrolled to the end.
  const end = 230 + 148 + 125 * 104 - 900;
  expect(scroller.scrollLeft).toBe(end);
  // A press 10 px from the box's right edge: the last pass.
  valuesGrid.cell("weight", "130").dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: 890 }));
  await until(() => valueHistory() !== null && scroller.scrollLeft !== end, "the pressed column is out of view");
  expect(scroller.scrollLeft).toBe(end + 360);
});

test("a history opened from a name leaves the column the transfer stands in where it was seen", async () => {
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => (valueHistory.element() === null ? 900 : 540));
  await openVariables(LONG, viewPicked("grid"));
  const scroller = valuesGrid.scroller();
  const end = scroller.scrollLeft;
  const name = [...valuesGrid.element()!.querySelectorAll("tbody button")].find((button) => text(button) === "weight")!;
  press(name);
  await until(() => valueHistory() !== null && scroller.scrollLeft !== end, "the column it stands in is out of view");
  expect(scroller.scrollLeft).toBe(end + 360);
  // Scrolled out of view by the reader, it stays so.
  press(name);
  await until(() => valueHistory() === null, "the history never closed");
  scroller.scrollLeft = 1_000;
  press(name);
  await until(() => valueHistory() !== null, "the history never opened");
  expect(scroller.scrollLeft).toBe(1_000);
});

test("a pass the adapter leaves unnamed reads pass N at the grid's head, in its title and in a name's history", async () => {
  // The long Tally: from 1.16.0 each pass hands its box's number and no label (#2962).
  await openVariables(LONG, viewPicked("grid"), unfixedViews);
  const heads = [...(valuesGrid.element()?.querySelectorAll<HTMLTableCellElement>("thead th") ?? [])].slice(1, 5);
  expect(heads.map(text)).toEqual(["Before entry 27", "pass 6", "pass 7", "pass 8"]);
  expect(heads.map((head) => head.title)).toEqual(["Before entry 27", "pass 6", "pass 7", "pass 8"]);
  press(valuesGrid.cell("box", "pass 7"));
  const time = expect.stringMatching(/^\d\d:\d\d:\d\d\.\d{3}$/);
  expect(valueHistory()?.name).toBe("box");
  expect(valueHistory()?.writes.slice(0, 3)).toEqual([["Before entry 27", "6"], ["pass 7*", time, "6 → 7"], ["pass 8", time, "7 → 8"]]);
});
