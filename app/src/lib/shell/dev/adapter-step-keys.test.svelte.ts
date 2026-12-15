/**
 * The keys of a page with *Step by step* over the fake (spec #2939, #2943; Björn's ruling of 2026-12-13): `J`, `K`, `↑`
 * and `↓` walk its steps, and `⇧J` and `⇧K` the items of the list the page was opened from, keeping the tab. Every other
 * tab keeps `J` and `K` for items. The keys strip says which.
 */
import { afterEach, expect, test, vi } from "vitest";

import { cells, drawnRows, key, lines, openPage, openStepByStep, press, reads, shown, stepByStep, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();
afterEach(() => vi.restoreAllMocks());

/** A done *Load*, five steps. */
const LOAD = "feeder-89806315";
/** The view state of the shown address. */
const state = (): URLSearchParams => new URLSearchParams(location.hash.split("?")[1] ?? "");
/** The keys of the yard's rows, as drawn. */
const rowKeys = (): string[] => drawnRows().map((row) => lines(cells(row)[1])[0]!);
/** The keys strip of *Step by step*: what it says. */
const strip = (): string => text(stepByStep.element()?.querySelector(".tf-sbs-keys"));

/** Presses `name` with `mods`, and waits until step `open` is the open one. */
async function walk(name: string, open: string | null, mods: KeyboardEventInit = {}): Promise<void> {
  key(name, mods);
  await until(() => stepByStep.open() === open, `${name} never opened ${String(open)}: ${String(stepByStep.open())} is open`);
}

test("J, K, ↓ and ↑ open the next and the previous step, stop at the ends, write the address and ask nobody", async () => {
  await openStepByStep(LOAD);
  reads.length = 0;
  // knobas opened the first by itself (#2978): `K` stays on it, and the keys walk on from it.
  expect(stepByStep.open()).toBe("1");
  key("k");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "K stays on the first").toBe("1");
  expect(state().has("step"), "and writes nothing").toBe(false);
  await walk("j", "2");
  await walk("ArrowDown", "3");
  await walk("k", "2");
  await walk("ArrowUp", "1");
  expect(state().get("step"), "the address names the first step's entry").toBe("0");
  key("k");
  key("ArrowUp");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "K stops at the first").toBe("1");
  for (const next of ["2", "3", "4", "5"]) await walk("j", next);
  key("j");
  await new Promise((done) => setTimeout(done, 30));
  expect(stepByStep.open(), "J stops at the last").toBe("5");
  expect(reads, "a walk asks the source nothing").toEqual([]);
  expect(strip(), "opened from no list: the step keys alone, and M for the model the view holds (#2976)").toBe("J K step M model");
});

test("presses faster than the address lands each move one step", async () => {
  await openStepByStep(LOAD);
  key("j");
  key("j");
  key("j");
  await until(() => stepByStep.open() === "4", `three presses from the first opened ${String(stepByStep.open())}`);
  key("k");
  key("k");
  await until(() => stepByStep.open() === "2", `two back opened ${String(stepByStep.open())}`);
});

test("⇧J and ⇧K walk the yard's transfers on Variables and keep the tab; on Trace and Messages J and K still do", async () => {
  await openPage(YARD);
  await until(() => rowKeys().includes(LOAD), "the yard never drew the transfer");
  const keys = rowKeys();
  const [at, next] = [keys.indexOf(LOAD), keys[keys.indexOf(LOAD) + 1]!];
  press(drawnRows()[at]!);
  const tab = (value: string) => shown()?.querySelector<HTMLAnchorElement>(`.tf-tabs a[href$="tab=${value}"]`) ?? null;
  await until(() => location.hash === `${YARD}/transfer/${LOAD}` && tab("variables") !== null, "the transfer never opened");
  press(tab("variables")!);
  await until(() => stepByStep().length === 5, "the steps never drew");
  expect(strip()).toBe("J K step ⇧J ⇧K row M model");

  key("J", { shiftKey: true });
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=variables`);
  await until(() => stepByStep().length > 0 && text(shown()?.querySelector("h1")).length > 0 && location.hash.includes(next), "the next transfer never drew");
  key("K", { shiftKey: true });
  expect(location.hash).toBe(`${YARD}/transfer/${LOAD}?tab=variables`);
  await until(() => stepByStep().length === 5, "the transfer before never drew");
  await until(() => strip() === "J K step ⇧J ⇧K row M model", `after ⇧K: ${strip()}`);

  // On *Trace* plain `J` walks the transfers, as it does on every tab without *Step by step*.
  press(tab("trace")!);
  await until(() => location.hash === `${YARD}/transfer/${LOAD}?tab=trace` && stepByStep.element() === null, "Trace never opened");
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=trace`);
  await until(() => tab("messages") !== null && location.hash.includes(next), "the next transfer's trace never drew");
  key("k");
  expect(location.hash, "K walks back on Trace").toBe(`${YARD}/transfer/${LOAD}?tab=trace`);
  await until(() => tab("messages") !== null && text(shown()?.querySelector("h1")).includes("QWRU"), "the transfer's trace never drew again");
  press(tab("messages")!);
  await until(() => shown()?.querySelector(".tf-filelist-keys") !== null, "Messages never drew");
  // Its keys strip says the plain item keys, as on any tab without *Step by step*.
  await until(() => /J ?K row/.test(text(shown()?.querySelector(".tf-filelist-keys"))), `Messages never said J K row: ${text(shown()?.querySelector(".tf-filelist-keys"))} at ${location.hash} ${text(shown()?.querySelector("h1"))}`);
  expect(stepByStep.element()).toBeNull();
});
