/**
 * The value dialog over the fake (#2973): a press on a value, a name or a message's chip of a *values by step* block, in
 * any of its views, opens one dialog over the page with the name's writes on the left and the file viewer on the right,
 * from the block's own data. `Esc` closes it and the page is as it was; a link opens it by the block's `open` key.
 */
import { afterEach, expect, test, vi } from "vitest";

import { COUNTED, LONG, STOPPED_COUNT, walkOn } from "./fake/views/adapter-page";
import {
  advanceWatch,
  atStep,
  changes,
  fakeClock,
  key,
  openSliding,
  openStepByStep,
  openVariables,
  press,
  reads,
  shown,
  slidingValues,
  stepByStep,
  text,
  unfixedViews,
  until,
  usePageHarness,
  valueDialog,
  valuesGrid,
  valuesViews,
  viewPicked,
  wrote,
  YARD,
} from "./page-harness";

usePageHarness();
afterEach(() => {
  getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
});

/** A done *Load*, which keeps a start state, and a running *Discharge*, which keeps none. */
const [LOAD, RUNNING] = ["feeder-89806315", "reefer-89806319"] as const;
const time = expect.stringMatching(/^\d\d:\d\d:\d\d\.\d{3}$/);

/** The name's button in `box`. */
const nameIn = (box: Element | null | undefined, name: string): HTMLButtonElement => {
  const found = [...(box?.querySelectorAll("button") ?? [])].find((b) => text(b) === name);
  if (!found) throw new Error(`no name ${name}`);
  return found;
};
/** The words the dialog's viewer draws, once its bytes are read. */
const viewed = async (words: string): Promise<void> => until(() => text(valueDialog.element()?.querySelector(".tf-vd-viewer")).includes(words), `the viewer never drew ${words}`);
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");

test("a cell of the grid opens every write of its name, at the write that stands there, and another write picked changes the viewer", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  valuesGrid.scroller().scrollLeft = 40;
  reads.length = 0;
  press(valuesGrid.cell("status", "Lift"));
  expect(valueDialog()).toMatchObject({
    title: "status",
    sub: "Set in the transfer",
    heading: "Every write",
    writes: [["Start", "booked"], ["Pick", time, "picking"], ["Lift*", time, "lifting"], ["Lash", time, "lashing"], ["Seal", time, "sealing"], ["Sail", time, "sailing"], ["Sail", time, "done"]],
    viewing: "status",
  });
  expect(valueDialog()!.foot).toEqual(expect.arrayContaining(["Before this write it was: picking", expect.stringMatching(/^Written at: \d\d:\d\d:\d\d\.\d{3}$/)]));
  await viewed("lifting");
  valueDialog.pick("Pick");
  expect(valueDialog()!.writes[1]![0]).toBe("Pick*");
  expect(valueDialog()!.foot).toContain("Before this write it was: booked");
  await viewed("picking");
  key("Escape");
  expect(valueDialog()).toBeNull();

  // A name local to a step says its line, and the write that let it go says so.
  press(valuesGrid.cell("crane", "Lift"));
  expect(valueDialog()).toMatchObject({ title: "crane", sub: "local to Lift", writes: [["Lift*", time, "STS-05"], ["Lash", time, "gone"]] });
  valueDialog.pick("Lash");
  expect(text(valueDialog.element()!.querySelector(".tf-vd-viewer"))).toBe("This write let it go.");
  key("Escape");
  // One write only: no list, the viewer has the room.
  press(valuesGrid.cell("carrier", "Seal"));
  expect(valueDialog()).toMatchObject({ title: "carrier", heading: null, writes: [], viewing: "carrier" });
  key("Escape");
  expect(valuesGrid.scroller().scrollLeft, "the grid stays where it is").toBe(40);
  expect(reads, "nothing is asked of the source").toEqual([]);
});

test("Esc closes it and the page is as it was: nothing scrolls, the address stays, and a read under it keeps it at its write", async () => {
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
  const at = location.hash;
  press(valuesGrid.cell("status", "Berth"));
  // Written once so far: no list, the viewer has the room.
  expect(valueDialog()).toMatchObject({ title: "status", heading: null });
  reads.length = 0;
  walkOn(1);
  await advanceWatch(2_000);
  await until(() => (valueDialog()?.writes.length ?? 0) > 1, "no write joined");
  expect(valueDialog()!.writes[0]![0], "the write it was opened at stays picked").toBe("Berth*");
  key("Escape");
  expect(valueDialog()).toBeNull();
  expect([location.hash, page.scrollTop, brought]).toEqual([at, 900, []]);
});

test("a name or a value opens it in At a step and in Changes too", async () => {
  await openVariables(LOAD, viewPicked("at_step"));
  press(atStep.step("Lash"));
  press([...atStep.element()!.querySelectorAll("tbody tr")].find((row) => text(row).startsWith("status"))!.children[1]!);
  expect(valueDialog()!.writes.map(([step]) => step)).toEqual(["Start", "Pick", "Lift", "Lash*", "Seal", "Sail", "Sail"]);
  key("Escape");
  // Lash left `bay` alone: the write that stands is Lift's, its only one.
  press(nameIn(atStep.element(), "bay"));
  expect(valueDialog()).toMatchObject({ title: "bay", heading: null, writes: [] });
  key("Escape");
  expect(atStep.picked(), "its own place stays").toBe("Lash");

  valuesViews.show("Changes");
  changes.filter("status");
  changes.field().blur();
  press(nameIn(changes.element(), "status"));
  expect(valueDialog()?.title).toBe("status");
  key("Escape");
});

test("a value's words can be marked where they stand, in a row, in the panel and in Changes, and a press that marks nothing opens it", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  const cell = valuesGrid.cell("status", "Lift");
  getSelection()!.selectAllChildren(cell.querySelector(".tf-vbs-v")!);
  press(cell);
  expect(valueDialog(), "the press marked words").toBeNull();
  getSelection()!.removeAllRanges();
  press(cell);
  expect(valueDialog()?.title).toBe("status");
  key("Escape");

  valuesViews.show("Changes");
  changes.filter("status");
  changes.field().blur();
  const value = changes.element()!.querySelector<HTMLElement>("tbody .tf-chg-w .tf-vbs-v")!;
  getSelection()!.selectAllChildren(value);
  press(value);
  expect(valueDialog()).toBeNull();
  getSelection()!.removeAllRanges();
  press(value);
  expect(valueDialog()?.title).toBe("status");
  key("Escape");
});

test("in Step by step a value of an open step's groups, of its panel and of a loop's box opens it, marked words opening nothing", async () => {
  await openStepByStep(LOAD);
  await stepByStep.press("2");
  const group = stepByStep.element()!.querySelector<HTMLElement>(".tf-sbs-group .tf-sbs-w .tf-vbs-v:not(.tf-chip)")!;
  getSelection()!.selectAllChildren(group);
  press(group);
  expect(valueDialog()).toBeNull();
  getSelection()!.removeAllRanges();
  press(group);
  expect(valueDialog()).not.toBeNull();
  key("Escape");

  const panel = shown()!.querySelector<HTMLElement>(".tf-sbs-panel .tf-sbs-pvalues > li .tf-vbs-v:not(.tf-chip)")!;
  const name = text(panel.closest("li")!.querySelector(".tf-vbs-name"));
  getSelection()!.selectAllChildren(panel);
  press(panel);
  expect(valueDialog()).toBeNull();
  getSelection()!.removeAllRanges();
  press(panel);
  expect(valueDialog()?.title).toBe(name);
  // The panel stands at the open step: the write that left the value it says is picked.
  expect(valueDialog()!.writes.filter(([step]) => step!.endsWith("*"))).toHaveLength(valueDialog()!.heading === null ? 0 : 1);
  key("Escape");
});

test("a parameter of a loop's pass lists the same parameter at each pass, the pressed one picked", async () => {
  await openStepByStep(COUNTED);
  await stepByStep.press("2");
  await stepByStep.press("B03");
  const pass = [...stepByStep.element()!.querySelectorAll<HTMLElement>(".tf-sbs-in .tf-sbs-w")].find((row) => text(row.querySelector("dt")) === "pass")!;
  reads.length = 0;
  press(pass.querySelector("dd")!);
  const dialog = valueDialog()!;
  expect([dialog.title, dialog.sub, dialog.heading]).toEqual(["pass", "Passed in", "At each pass of Count bays"]);
  expect(dialog.writes).toHaveLength(12);
  expect(dialog.writes[2]).toEqual([expect.stringMatching(/B03\*$/), time, "3"]);
  valueDialog.pick(dialog.writes[4]![0]!);
  await viewed("5");
  key("Escape");
  expect(stepByStep.open(), "the pass stays open").toBe("B03");
  expect(reads).toEqual([]);
});

test("a message's chip opens it on the file, with the way to Messages", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  press(valuesGrid.cell("statusIn", "Pick").querySelector("button.tf-chip")!);
  // Nothing else of the transfer holds it: no list.
  expect(valueDialog()).toMatchObject({ title: "statusIn m1", sub: "Load/statusIn", heading: null, viewing: "Load/statusIn" });
  const open = valueDialog.element()!.querySelector<HTMLAnchorElement>("a.tf-btn")!;
  expect(text(open)).toBe("Open in Messages");
  press(open);
  await until(() => location.hash === `${YARD}/transfer/${LOAD}?message=${LOAD}-m1&tab=messages`, "the message's address never opened");
  expect(valueDialog()).toBeNull();
});

/** A message as a held file, tagged `tag`. */
const message = (key: string, tag: string) => ({
  type: "file" as const,
  file: { key, path: "Order/orderMessage", size: 120 },
  opens: { label: "orderMessage", path: `transfer/${LOAD}`, state: { tab: ["messages"], message: [key] } },
  tag,
});

test("a message lists every name that holds it, how each holds it, and the chip says its tag", async () => {
  const [was, now] = [message("m-411", "411"), message("m-412", "412")];
  const view = () =>
    slidingValues(
      500,
      2,
      3,
      (n, first) => (n === 500 ? [wrote("body", first, { side: "in", after: now }), wrote("response", first + 1, { side: "out", after: now }), wrote("orderMessage", first + 2, { before: was, after: now })] : []),
      [{ name: "orderMessage", value: was }],
    );
  await openSliding(view, viewPicked("grid"));
  await until(() => valuesViews().length === 3, "the values never drew");
  const chip = valuesGrid.cell("orderMessage", "500").querySelector<HTMLElement>("button.tf-chip")!;
  expect([text(chip), chip.querySelector(".tf-vbs-tag")?.textContent]).toEqual(["orderMessage 412", "412"]);
  press(chip);
  expect(valueDialog()).toMatchObject({
    title: "orderMessage 412",
    heading: "Where it stands",
    writes: [
      [expect.stringMatching(/500$/), time, "passed in as body"],
      [expect.stringMatching(/500$/), time, "came back as response"],
      [expect.stringMatching(/500\*$/), time, "set orderMessage"],
    ],
  });
  expect(valueDialog()!.foot).toContain("Before this write it was: orderMessage 411");
  key("Escape");
  // The one it took the place of stands where it was.
  press(valuesGrid.cell("orderMessage", "Before entry 1497").querySelector("button.tf-chip")!);
  expect(valueDialog()).toMatchObject({ title: "orderMessage 411", heading: null });
});

test("a link opens it by the block's open key at the step pick names, and closing it drops the key in place", async () => {
  await openStepByStep(LOAD, "value=status");
  await until(() => valueDialog() !== null, "the link opened nothing");
  // No step picked: its latest write.
  expect(valueDialog()!.writes.at(-1)![0]).toBe("5 Sail*");
  const length = history.length;
  reads.length = 0;
  key("Escape");
  await until(() => !state().has("value"), "the key stayed");
  expect([valueDialog(), history.length]).toEqual([null, length]);
  await new Promise((done) => setTimeout(done, 50));
  expect(reads, "the source is asked nothing").toEqual([]);

  // A name the block doesn't hold opens nothing, and the key goes.
  location.hash = `${YARD}/transfer/${LOAD}?tab=variables&value=nobody`;
  await until(() => !state().has("value"), "the key stayed");
  expect(valueDialog()).toBeNull();
});

test("in a windowed block it begins with what stood before the window", async () => {
  await openVariables(LONG, viewPicked("at_step"));
  press(nameIn(atStep.element(), "box"));
  expect(valueDialog()!.writes[0]).toEqual(["Before entry 27", "6"]);
  expect(valueDialog()!.writes.at(-1)![0]).toBe("130*");
});

test("a value the adapter cut opens whole as far as it was handed, and says it was cut", async () => {
  await openVariables(STOPPED_COUNT, viewPicked("grid"));
  press(nameIn(valuesGrid.element(), "packingList"));
  expect(text(valueDialog.element()!.querySelector(".tf-vd-viewer .tf-vnote"))).toContain("The source cut this value");
  // All of what was handed, its 64 KiB, is the viewer's file.
  expect(text(valueDialog.element()!.querySelector(".tf-vd-viewer .tf-fmeta"))).toBe("64.0 KB");
});

test("a pass the adapter leaves unnamed reads pass N in the dialog", async () => {
  await openVariables(LONG, viewPicked("grid"), unfixedViews);
  press(valuesGrid.cell("box", "pass 7"));
  expect(valueDialog()!.writes.slice(0, 2)).toEqual([["Before entry 27", "6"], [expect.stringMatching(/pass 7\*$/), time, "7"]]);
});

test("the page opened at a message and back keeps no dialog", async () => {
  await openVariables(LOAD, viewPicked("grid"));
  press(valuesGrid.cell("status", "Lift"));
  key("Escape");
  location.hash = `${YARD}/transfer/${LOAD}?message=${LOAD}-m1&tab=messages`;
  await until(() => valuesViews().length === 0, "the message never opened");
  history.back();
  await until(() => valuesViews().length === 3, "the values never drew again");
  expect(valueDialog()).toBeNull();
});
