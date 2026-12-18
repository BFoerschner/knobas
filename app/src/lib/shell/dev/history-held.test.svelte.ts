/**
 * History stays put under a dialog (#1086, #1527, #3000): `⌘[`, `⌘]` and the mouse's back and forward buttons leave the
 * address and the dialog as they were. *Keep finished…* on an adapter page's rail is the dialog here: it guards no
 * leave, so nothing but the shell's own check holds history. The model's dialog alone lets history step under it
 * (`adapter-model.test.svelte.ts`).
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import { dialog, key, keyOn, openPage, press, shown, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** The shown rail's row named `label`. */
const railRow = (label: string): HTMLElement | null =>
  [...(shown()?.querySelectorAll<HTMLElement>(".tf-prl-row") ?? [])].find((row) => text(row.querySelector(".tf-prl-nm")) === label) ?? null;

/** A press of the mouse's button `button`, as a browser sends it. */
function mouse(button: 3 | 4): void {
  for (const type of ["mousedown", "mouseup", "auxclick"]) window.dispatchEvent(new MouseEvent(type, { button, bubbles: true, cancelable: true }));
  flushSync();
}

const STEPS: [string, "back" | "forward", () => void][] = [
  ["⌘[", "back", () => key("[", { metaKey: true })],
  ["⌘]", "forward", () => key("]", { metaKey: true })],
  ["the mouse's back button", "back", () => mouse(3)],
  ["the mouse's forward button", "forward", () => mouse(4)],
];

/** The yard's middle address of three, with the one before it and the one after it in history. */
const [FIRST, MIDDLE, LAST] = [`${YARD}?tab=lanes`, `${YARD}?state=failed`, `${YARD}?state=done`];
async function atMiddle(): Promise<void> {
  await openPage(FIRST);
  for (const next of [MIDDLE, LAST]) {
    location.hash = next;
    await until(() => location.hash === next && railRow("Reefer lane") !== null, `${next} never drew`);
  }
  key("[", { metaKey: true });
  await until(() => location.hash === MIDDLE, "⌘[ never stepped back to the middle address");
}

test.each(STEPS)("%s leaves the address and an open dialog as they were, and steps once it is shut", async (name, way, step) => {
  await atMiddle();
  railRow("Reefer lane")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
  const item = () => [...document.querySelectorAll<HTMLElement>("[role=menuitem]")].find((one) => text(one).startsWith("Keep finished")) ?? null;
  await until(() => item() !== null, "the rail row's menu never offered Keep finished…");
  press(item()!);
  await until(() => dialog() !== null && dialog()!.querySelector("select") !== null, "Keep finished… never opened");
  const before = text(dialog());

  step();
  // A step of history lands in a later task, so the address is given the time to change.
  await new Promise((done) => setTimeout(done, 50));
  flushSync();
  expect(location.hash, `${name} moved the address under the dialog`).toBe(MIDDLE);
  expect(text(dialog()), `${name} changed the dialog`).toBe(before);

  keyOn(dialog()!, "Escape");
  await until(() => dialog() === null, "Esc never closed the dialog");
  step();
  await until(() => location.hash === (way === "back" ? FIRST : LAST), `${name} never stepped ${way} with no dialog open`);
});
