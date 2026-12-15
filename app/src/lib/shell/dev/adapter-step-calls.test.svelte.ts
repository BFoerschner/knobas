/**
 * What a step called, and its error lines on the folded row, over the fake (spec #2939, #2945): *It called* draws the
 * step's chips, a press opens one, a gone call says so and leads nowhere; a failed step carries its error line in its
 * tone with its chip, and *Only problems* keeps it with any warned step, kept for the page.
 */
import { afterEach, expect, test, vi } from "vitest";

import { LONG } from "./fake/views/adapter-page";
import { key, openStepByStep, press, stepByStep, stepCalled, stepLineRow, stepLines, stepSwitches, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load* of the feeder lane; a *Restow* of the rail lane that failed, which the yard no longer runs there. */
const [LOAD, FAILED] = ["feeder-89806315", "rail-89806311"] as const;
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");

test("It called draws a step's chips, and a press on one opens its address on the page", async () => {
  await openStepByStep(LOAD);
  expect([...(stepByStep.element()?.querySelectorAll("thead th") ?? [])].map(text).filter((words) => words !== "")).toEqual(["Number", "Step", "Began", "Took", "Of the run", "It called"]);
  expect(stepCalled("2"), "Lift calls the lane's Restow").toEqual([`Feeder lane · Restow → ${YARD}?scope=feeder`]);
  expect(stepCalled("1"), "a step that called nothing").toEqual([]);

  const chip = stepByStep.row("2").querySelector<HTMLAnchorElement>(".tf-sbs-call a.tf-cchip")!;
  press(chip);
  await until(() => state().get("scope") === "feeder" && !location.hash.includes("transfer/"), "the chip never opened the lane");
});

test("a call the source no longer has keeps its name, says no longer on the server and leads nowhere", async () => {
  await openStepByStep(FAILED);
  const lift = stepByStep().findIndex(([, name]) => name!.startsWith("Lift"));
  const number = stepByStep()[lift]![0]!.replace("*", "");
  expect(stepCalled(number)).toEqual(["no longer on the server · Restow"]);
  const gone = stepByStep.row(number).querySelector<HTMLElement>(".tf-sbs-call .tf-cchip")!;
  expect(gone.tagName).toBe("SPAN");
  const was = location.hash;
  press(gone);
  await new Promise((done) => setTimeout(done, 30));
  expect(location.hash, "a press on it does nothing, and changes no row").toBe(was);
  expect(stepByStep.open(), "the step that failed, which knobas opened (#2978)").toBe(number);
});

test("the failed step's folded row carries its error line in its tone with its chip, and Only problems keeps it with any warned step", async () => {
  await openStepByStep(FAILED);
  const failed = stepByStep.element()!.querySelector<HTMLElement>("tr.tf-sbs-row.tf-sbs-err")!;
  expect(failed, "the failed step's row is drawn in its tone").not.toBeNull();
  const number = text(failed.querySelectorAll("td")[1]!);
  const lines = stepLines(number);
  expect(lines).toHaveLength(1);
  expect(lines[0]).toMatch(/^err: Error: Lift failed\. .+ Rail lane›Lift$/);
  expect(stepLineRow(number)?.querySelector(".tf-sbs-lines a.tf-cchip")?.getAttribute("href"), "its chip opens the lane").toBe(`${YARD}?scope=rail`);

  expect(stepSwitches()).toContain("Only problems");
  const all = stepByStep().length;
  stepSwitches.press("Only problems");
  await until(() => stepByStep().length < all, "Only problems kept every row");
  expect(stepByStep().map(([n]) => n!.replace("*", ""))).toEqual([number]);

  expect(stepSwitches()).toContain("Only problems*");
});

test("a step's lines stand in a row of their own under its row, across it from the name, and a press on them opens the step (#2976)", async () => {
  await openStepByStep(FAILED);
  const failed = stepByStep.element()!.querySelector<HTMLElement>("tr.tf-sbs-row.tf-sbs-err")!;
  const number = text(failed.querySelectorAll("td")[1]!);
  expect(failed.querySelector(".tf-sbs-lines"), "no line stands in the name's cell").toBeNull();
  const row = stepLineRow(number)!;
  expect(row, "the lines' row follows the step's").not.toBeNull();
  const cells = [...row.children] as HTMLTableCellElement[];
  expect(cells.map((cell) => cell.colSpan), "the fold and the number empty, then one cell to the row's end").toEqual([1, 1, 5]);
  expect(text(cells[0]) + text(cells[1])).toBe("");
  expect(row.classList.contains("tf-sbs-err"), "in the step's tone").toBe(true);
  // knobas opened the step that failed (#2978): a press on its lines folds it.
  expect(stepByStep.open()).toBe(number);
  press(row.querySelector("td:last-child")!);
  await until(() => stepByStep.open() === null, "a press on the lines never folded the step");
  const line = stepLineRow(number)!.querySelector<HTMLElement>(".tf-sbs-lines > li")!;
  expect(line.title, "folded, its title says it whole").toMatch(/^Lift failed\. /);
  press(line);
  await until(() => stepByStep.open() === number, "a press on the lines never opened the step");
  expect(stepLines(number)).toHaveLength(1);
  press(stepLineRow(number)!.querySelector("td:last-child")!);
  await until(() => stepByStep.open() === null, "a second press never closed it");
  // *Only problems* keeps the lines with their step, and lists no row of them.
  stepSwitches.press("Only problems");
  await until(() => stepByStep().length === 1, "Only problems kept every row");
  expect(stepLineRow(number)).not.toBeNull();
});

test("with Only problems on, J moves from an open step it hides to the next one it keeps", async () => {
  await openStepByStep(FAILED);
  const failed = text(stepByStep.element()!.querySelector<HTMLElement>("tr.tf-sbs-row.tf-sbs-err")!.querySelectorAll("td")[1]!);
  const first = stepByStep()[0]![0]!.replace("*", "");
  expect(first, "the run starts with a step that didn't fail").not.toBe(failed);
  await stepByStep.press(first);
  stepSwitches.press("Only problems");
  await until(() => stepByStep().length === 1, "Only problems kept every row");
  key("j");
  await until(() => stepByStep.open() === failed, "J never left the hidden step");
});

test("Only problems keeps a warned step too: the tally that failed at the scale, three attempts warned", async () => {
  await openStepByStep(LONG);
  stepSwitches.press("Only problems");
  await until(() => stepSwitches().includes("Only problems*"), "the switch never took");
  const rows = [...stepByStep.element()!.querySelectorAll<HTMLElement>("tr.tf-sbs-row")];
  expect(rows.length).toBeGreaterThan(0);
  // Each line says its tone in words to a screen reader, besides its colour.
  const said = (row: HTMLElement): HTMLElement[] => [row, ...(row.nextElementSibling?.classList.contains("tf-sbs-said") ? [row.nextElementSibling as HTMLElement] : [])];
  const lined = rows.flatMap((row) => said(row).flatMap((one) => [...one.querySelectorAll("li")].map(text)));
  expect(lined.some((line) => line.startsWith("Warning: ")), `a warned step stands: ${lined.join(" | ")}`).toBe(true);
  // A step's own tone, without a line, is said by colour alone: its class is the only reading of it.
  for (const row of rows) expect(row.matches(".tf-sbs-err, .tf-sbs-warn") || said(row).some((one) => one.querySelector("li") !== null), text(row)).toBe(true);
});

test("Only problems is kept for the page", async () => {
  await openStepByStep(FAILED);
  stepSwitches.press("Only problems");
  await until(() => stepByStep().length === 1, "Only problems kept every row");
  location.hash = `${YARD}/transfer/${LOAD}?tab=variables`;
  await until(() => stepSwitches().includes("Only problems*") && stepByStep().length === 0, "another transfer drew without the switch");
});
