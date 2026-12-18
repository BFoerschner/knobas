/**
 * The folded *Changes* over the fake (spec #2939, #2948): a transfer's *Changes* tab as a row per step that wrote
 * something, with what it set and its counts, its writes under it when open, a loop folded once more by pass, the name
 * filter opening every row that wrote a name, its switches kept for the page, and the keys as on *Step by step*.
 */
import { afterEach, expect, test, vi } from "vitest";

import { COUNTED } from "./fake/views/adapter-page";
import { cells, changes, steps, drawnRows, key, lines, openChanges, openPage, openSliding, openVariables, press, reads, said, shown, slidingValues, text, unfixedViews, until, usePageHarness, valuesViews, viewPicked, withValues, wrote, YARD } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load*: five steps, a loop of one pass and one that found nothing. A done *Discharge*. */
const [LOAD, DISCHARGE] = ["feeder-89806315", "reefer-89806316"] as const;
/** The keys of the yard's rows, as drawn. */
const rowKeys = (): string[] => drawnRows().map((row) => lines(cells(row)[1])[0]!);

/** What a row of *Changes* is called: a step's label, a pass's. */
const changeLabel = (row: HTMLElement): string => text(row.querySelector(".tf-sbs-label") ?? row.querySelector(".tf-sbs-name"));

/** Presses `name`, and waits until the rows open are `open`, joined by commas. */
async function walk(name: string, open: string): Promise<void> {
  key(name);
  await until(() => changes.open().join() === open, `${name} never opened ${open}: ${changes.open().join()} is open`);
}

test("Changes draws a folded row per step that wrote something, with the names it set and its counts", async () => {
  await openChanges(LOAD);
  expect(changes().map(([number, name, began, , sum]) => [number, name, began, sum])).toEqual([
    ["1", "Pick Yard pick", "+0 ms", "status, statusIn → 1 = 2"],
    ["2", "Lift Crane move", "+10.00 s", "status, bay, ordersOut, crane → 1 ← 1 = 4"],
    // A local name *Lift* set is let go here: counted, and not named as set.
    ["3", "Lash ×1 Lashing, once for each lashing gang", "+20.00 s", "status, invoiceOut, rods → 1 ← 1 = 4"],
    ["4", "Seal ×0 Customs seal, once for each customs hold", "+30.00 s", "status, desadvOut = 3"],
    ["5", "Sail Departure", "+40.00 s", "status, statusIn → 1 ← 1 = 3"],
  ]);
  expect(changes.open()).toEqual([]);
  expect(changes.writes()).toEqual([]);
  expect(changes.says()).toBe("23 writes");
  // Its three tints said at the bar's right (#2976), each by its sign and words as well as its tint.
  const legend = shown()?.querySelector<HTMLElement>(".tf-chg-bar .tf-chg-legend");
  expect([...(legend?.querySelectorAll("li") ?? [])].map(text)).toEqual(["→ passed in", "← came back", "= set in the transfer"]);
  expect([...(legend?.querySelectorAll("li > span") ?? [])].map((sign) => sign.className)).toEqual(["tf-chg-n tf-chg-in", "tf-chg-n tf-chg-out", "tf-chg-n tf-chg-set"]);
});

test("an open row lists its writes in order, and a loop folds once more by pass", async () => {
  await openChanges(COUNTED);
  reads.length = 0;
  await changes.press("1");
  const open = changes.writes("1");
  expect(open.slice(0, 3)).toEqual([
    ["+0 ms", "→ passed in", "unit", "QWRU 1392947", ""],
    ["+0 ms", "= set", "status", "opening", ""],
    ["+0 ms", "= set", "container", "QWRU 1392947", ""],
  ]);
  expect(open).toHaveLength(6);
  await changes.press("2");
  const rows = changes();
  expect(rows.map(([number, name]) => `${number} ${name}`.trim())).toEqual(["1 Open Start", "2* Count bays ×12 Subflow, once for each bay of the lane", ...Array.from({ length: 12 }, (_, n) => `pass ${n + 1} of 12 B${String(n + 1).padStart(2, "0")}`), "3 Close End"]);
  // The loop counts every pass's writes, and each pass its own, but neither names nor counts what it keeps (#2947,
  // ruling of 2026-12-14): its list, its entry and its counter are the loop's, not the item's.
  expect(rows[1]![4]).toMatch(/ → 24 ← 24 = 64$/);
  expect(rows[1]![4]).not.toMatch(/bays|\bbay\b|index/);
  expect(rows[4]).toEqual(["", "pass 3 of 12 B03", "+1 min 10 s", "30.00 s", "counted, reader, expected → 2 ← 2 = 5"]);
  // A loop lists its passes, and opens none; its own writes stand before them and after them, its list entry by entry,
  // each by its full name (#2947).
  const own = changes.writes().map(([, what, name, value]) => `${what} ${name} ${value}`);
  expect(own).toEqual([...Array.from({ length: 12 }, (_, n) => `= set bays[${n}] B${String(n + 1).padStart(2, "0")}`), "= set status counting", "= set bay B01", "= set ordersOut ordersOut m2", "= set reader local to Scan gone", "= set expected local to Compare 7", "= set index 12"]);
  await changes.press("B03");
  expect(changes.open(), "the pass opens under its loop").toEqual(["2", "B03"]);
  const pass = changes.writes("B03");
  // The loop's counter, by its full name (#2947), then the parameters passed in.
  expect(pass.slice(0, 3)).toEqual([
    ["+1 min 10 s", "= set", "index", "2", "1"],
    ["+1 min 10 s", "→ passed in", "unit", "QWRU 1392947", ""],
    ["+1 min 10 s", "→ passed in", "pass", "3", ""],
  ]);
  expect(pass).toContainEqual(["+1 min 10 s", "= set", "bay", "B03", "B02"]);
  expect(pass).toContainEqual(["+1 min 30 s", "= set", "reader local to Scan", "gone", "RDR-1"]);
  // Its writes are in the order they happened.
  expect(pass.map(([at]) => at)).toEqual([...pass.map(([at]) => at)].sort((a, b) => a!.localeCompare(b!, "en", { numeric: true })));
  await new Promise((done) => setTimeout(done, 50));
  expect(reads, "the source is asked nothing").toEqual([]);
});

test("a name typed opens every row that wrote it, and clearing the filter closes them again", async () => {
  await openChanges(LOAD);
  await changes.press("2");
  changes.filter("statusIn");
  await until(() => changes.open().join() === "1,5", `the filter opened ${changes.open().join()}`);
  expect(changes().map(([number]) => number), "the rows that wrote it alone").toEqual(["1*", "5*"]);
  expect(changes.writes().map(([, , name]) => name)).toEqual(["statusIn", "statusIn"]);
  expect(changes.says()).toBe("2 of 23 writes");
  // A press closes a row the filter opened.
  press(changes.row("5").querySelectorAll("td")[3]!);
  expect(changes.open()).toEqual(["1"]);
  changes.filter("");
  expect(changes().map(([number]) => number), "the step picked before stays open").toEqual(["1", "2*", "3", "4", "5"]);
  changes.filter("ladder");
  expect(text(shown())).toContain("No write to a name with “ladder” in it.");
});

test("Everything against the transfer's values, Clock times and Every step open do what they say, and are kept for the page", async () => {
  await openChanges(LOAD);
  press(changes.switch("The transfer's values"));
  expect(changes()[0]![4], "no parameter is counted").toBe("status, statusIn = 2");
  expect(changes.says()).toBe("16 of 23 writes");
  press(changes.switch("Clock times"));
  expect(changes()[0]![2]).toMatch(/^\d\d:\d\d:\d\d\.\d{3}$/);
  press(changes.switch("Every step open"));
  expect(changes.open()).toEqual(["1", "2", "3", "4", "5"]);
  expect(changes.writes("1").map(([at, what, name]) => [at!.length, what, name])).toEqual([
    [12, "= set", "status"],
    [12, "= set", "statusIn"],
  ]);
  // With every row open, a press closes one.
  press(changes.row("2").querySelectorAll("td")[3]!);
  expect(changes.open()).toEqual(["1", "3", "4", "5"]);

  // Another transfer of the page opens with the same switches.
  location.hash = `${YARD}/transfer/${DISCHARGE}?tab=changes`;
  await until(() => changes().some(([, name]) => name!.startsWith("Unlash")), "the next transfer never drew");
  const pressed = ["The transfer's values", "Clock times", "Every step open"].map((words) => changes.switch(words).getAttribute("aria-pressed"));
  expect(pressed).toEqual(["true", "true", "true"]);
  expect(changes.open()).toHaveLength(changes().length);
  press(changes.switch("Everything"));
  expect(changes.says()).toMatch(/^\d+ writes$/);
});

test.for(["Every step open", "the filter"] as const)("with %s, K walks back into a loop's drawn passes from the row after it, and J out of them, as on Step by step", async (how) => {
  await openChanges(COUNTED);
  if (how === "Every step open") press(changes.switch("Every step open"));
  else {
    // Both the loop's passes and *Close* wrote a name with `expected` in it. The keys are the table's once the field lets go.
    changes.filter("expected");
    changes.field().blur();
  }
  await until(() => changes.open().includes("B12") && changes.open().includes("3"), `${how} never opened the passes and Close: ${changes.open().join()}`);
  const step = async (by: string, lands: string) => {
    key(by);
    await until(() => changes.picked() === lands, `${by} opened ${changes.picked()}, not ${lands}`);
  };
  await step("k", "3");
  await step("k", "B12");
  await step("k", "B11");
  await step("j", "B12");
  await step("j", "3");
  if (how === "the filter") return;
  // A press closes the loop: its passes are no longer drawn, and `K` steps over them to it.
  await changes.press("2");
  expect(changes.open()).not.toContain("B12");
  await step("k", "2");
  // Landed on, the loop is open again, as on *Step by step*: `J` walks into its passes, and once the keys leave it, `K`
  // from the row after it walks back into them.
  for (let n = 1; n <= 12; n += 1) await step("j", `B${String(n).padStart(2, "0")}`);
  await step("j", "3");
  await step("k", "B12");
});

test("on Changes, presses faster than the address lands go on from the row the last one opened, into its loop's passes", async () => {
  await openChanges(COUNTED);
  await changes.press("3");
  key("k");
  key("j");
  await until(() => changes.picked() === "B01", `K then J opened ${String(changes.picked())}, not the loop's first pass`);
});

test("J and K walk the folded rows into an open loop's passes, and ⇧J walks the transfers keeping the tab", async () => {
  await openChanges(COUNTED);
  reads.length = 0;
  await walk("j", "1");
  await walk("j", "2");
  await walk("j", "2,B01");
  await walk("ArrowDown", "2,B02");
  await walk("k", "2,B01");
  await walk("ArrowUp", "2");
  await walk("k", "1");
  expect(new URLSearchParams(location.hash.split("?")[1]).get("tab")).toBe("changes");
  expect(text(shown()?.querySelector(".tf-chg .tf-sbs-keys"))).toBe("J K step M model");
  expect(reads, "a walk asks the source nothing").toEqual([]);
});

test("⇧J and ⇧K walk the yard's transfers on Changes, keeping the tab", async () => {
  await openPage(YARD);
  await until(() => rowKeys().includes(LOAD), "the yard never drew the transfer");
  const keys = rowKeys();
  const next = keys[keys.indexOf(LOAD) + 1]!;
  press(drawnRows()[keys.indexOf(LOAD)]!);
  const tab = () => shown()?.querySelector<HTMLAnchorElement>('.tf-tabs a[href$="tab=changes"]') ?? null;
  await until(() => location.hash === `${YARD}/transfer/${LOAD}` && tab() !== null, "the transfer never opened");
  press(tab()!);
  await until(() => changes().length === 5, "the changes never drew");
  expect(text(shown()?.querySelector(".tf-chg .tf-sbs-keys"))).toBe("J K step ⇧J ⇧K row M model");
  key("J", { shiftKey: true });
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=changes`);
  await until(() => changes().length > 0 && location.hash.includes(next) && text(shown()?.querySelector("h1")).length > 0, "the next transfer never drew");
  key("K", { shiftKey: true });
  expect(location.hash).toBe(`${YARD}/transfer/${LOAD}?tab=changes`);
});

test("a block without view draws this Changes as its third view, its columns its rows", async () => {
  await openVariables(LOAD, viewPicked("changes"), unfixedViews);
  expect(valuesViews()).toEqual(["Grid", "At a step", "Changes*"]);
  expect(changes().map(([number, name]) => `${number} ${name}`)).toEqual(["1 Pick Yard pick", "2 Lift Crane move", "3 Lash ×1 Lashing, once for each lashing gang", "4 Seal ×0 Customs seal, once for each customs hold", "5 Sail Departure"]);
  // A block that picks by no key keeps its open row itself.
  await changes.press("2");
  expect(changes.open()).toEqual(["2"]);
  expect(location.hash).not.toContain("step=");
});

test("an older adapter's block folds by its columns, each a step with no number nor times", async () => {
  await openVariables(LOAD, viewPicked("changes"));
  expect(changes().map(([number, name, began]) => `${number}${name}${began}`)).toEqual(["Pick", "Lift", "Lash", "Seal", "Sail"]);
});

test("an open loop lists its own writes where they fall between its passes, and no row for a pass that wrote nothing", async () => {
  const passes = [{ label: "box 1", tone: "ok" as const, first: 2, last: 4 }, { label: "box 2", tone: "ok" as const, first: 6, last: 7 }, { label: "box 3", tone: "ok" as const, first: 8, last: 8 }];
  const loop = { label: "Each box", tone: "ok" as const, first: 0, last: 9, loop: "once for each box", passes };
  const writes = [wrote("list", 0, { after: said("1,2") }), wrote("box", 3, { after: said("1") }), wrote("index", 5, { after: said("1") }), wrote("box", 6, { after: said("2") }), wrote("index", 9, { after: said("2") })];
  await openSliding(() => withValues(slidingValues(0, 1, 10, () => []), { columns: [loop], writes, focus: 9, window: undefined, before: undefined }), viewPicked("changes"));
  await until(() => changes().length > 0, "the changes never drew");
  expect(changes()[0]![4]).toBe("list, box, index = 5");
  press(changes.row("Each box").querySelectorAll("td")[3]!);
  // The loop's rows in order: its own write before its first pass, a pass, its own between, a pass, its own after. *box 3* wrote nothing.
  const drawn = [...changes.element()!.querySelectorAll<HTMLElement>(":scope > tbody > tr")].map((row) =>
    row.matches(".tf-chg-row") ? changeLabel(row) : [...row.querySelectorAll("tr.tf-chg-w")].map((write) => text(write.children[2])).join(),
  );
  expect(drawn).toEqual(["Each box", "list", "box 1", "index", "box 2", "index"]);
  expect(changes().slice(1).map(([, name, , , sum]) => `${name} ${sum}`)).toEqual(["pass 1 of 3 box 1 box = 1", "pass 2 of 3 box 2 box = 1"]);
});

test.for([
  ["j", "3", "4"],
  ["k", "1", "2"],
] as const)("from a step that wrote nothing, %s opens the listed row next to it, not an end", async ([by, lands, row]) => {
  // Four steps: *Seal* wrote nothing, so *Changes* lists no row for it; *Step by step* opened it, and the address keeps it.
  const columns = [
    { label: "Open", tone: "ok" as const, number: 1, first: 0, last: 0 },
    { label: "Lift", tone: "ok" as const, number: 2, first: 1, last: 1 },
    { label: "Seal", tone: "ok" as const, number: 3, first: 2, last: 2 },
    { label: "Close", tone: "ok" as const, number: 4, first: 3, last: 3 },
  ];
  const writes = [wrote("unit", 0, { after: said("U1") }), wrote("bay", 1, { after: said("B1") }), wrote("status", 3, { after: said("closed") })];
  const view = () => withValues(slidingValues(0, 1, 4, () => []), { columns, writes, focus: 3, window: undefined, before: undefined, view: "changes", pick: "step" });
  await openSliding(view, undefined, "step=2");
  await until(() => changes().length === 3, "the changes never drew at Seal");
  expect(changes.open(), "no row is open for a step that wrote nothing").toEqual([]);
  key(by);
  await until(() => location.hash.endsWith(`step=${lands}`), `${by} opened ${location.hash}, not step ${lands}`);
  await until(() => changes.open().join() === row, `${by} opened row ${changes.open().join()}, not ${row}`);
});

test("on a block without view, J and K walk the items on Changes as on every other view, and no row opens", async () => {
  // Story 75 and #2943: a block without `view` draws as today, so its *Changes* folds but leaves J and K to the items.
  await openPage(YARD, (handlers) => viewPicked("changes")(unfixedViews(handlers)));
  await until(() => rowKeys().includes(LOAD), "the yard never drew the transfer");
  const keys = rowKeys();
  const next = keys[keys.indexOf(LOAD) + 1]!;
  press(drawnRows()[keys.indexOf(LOAD)]!);
  const tab = () => shown()?.querySelector<HTMLAnchorElement>('.tf-tabs a[href$="tab=variables"]') ?? null;
  await until(() => location.hash === `${YARD}/transfer/${LOAD}` && tab() !== null, "the transfer never opened");
  press(tab()!);
  await until(() => changes().length === 5, "the changes never drew");
  expect(valuesViews()).toEqual(["Grid", "At a step", "Changes*"]);
  expect(shown()?.querySelector(".tf-chg .tf-sbs-keys"), "no keys strip: J and K are the items'").toBeNull();
  key("j");
  await until(() => location.hash === `${YARD}/transfer/${next}?tab=variables`, `J opened ${location.hash}, not the next transfer`);
  expect(changes.open(), "J opened no row").toEqual([]);
  key("k");
  await until(() => location.hash === `${YARD}/transfer/${LOAD}?tab=variables`, `K opened ${location.hash}, not the transfer before`);
});

test("on Changes the steps bar marks the step the address has open, and says each loop as Step by step does (#2976)", async () => {
  await openChanges(LOAD);
  await until(() => steps().length === 5, "the bar never drew");
  expect(steps.names()).toEqual(["Pick", "Lift", "Lash ×1", "Seal ×0", "Sail"]);
  const current = () => [...(shown()?.querySelectorAll('.tf-stepsbar a[aria-current="step"]') ?? [])].map((one) => one.getAttribute("aria-label")!.split(",")[0]);
  expect(current(), "no step open, none marked").toEqual([]);
  await changes.press("2");
  await until(() => current().length > 0, "the bar never marked the open step");
  expect(current()).toEqual(["Lift"]);
  await changes.press("4");
  await until(() => current()[0] === "Seal", `the mark never moved: ${current().join()}`);
});
