/**
 * Checking an edited message before *Recover* over the fake (spec #2879, #2884): *Show changes* on a changed message
 * draws the app's line diff of the text as read and as edited, and stands on no unchanged one. *View* runs the Code
 * page's viewer on the text as edited, read-only, with *Render as* and the pipeline; a chain built there is for looking
 * and never reaches what *Recover* sends; *Edit* returns to the editor where it was. *Zen* works on the editor and on
 * *View*. The transfer is the fake's *Discharge* waiting at *Stack*, which holds the fixture's XML message `invoiceOut`,
 * the one with a PDF in base64 inside.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction, PipeStep } from "../../ipc/entity";
import { dialog, dialogButton, key, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** A *Discharge* of the reefer lane waiting at *Stack*: it holds `invoiceOut` (m3), the XML with a PDF inside. */
const WAITING = "reefer-89806310";

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The parts of the loose-file field `id`: its row, what it says, its open panel. */
const parts = (id: string): HTMLElement[] => [...(form()?.querySelectorAll<HTMLElement>(`[data-loose="${CSS.escape(id)}"]`) ?? [])];
/** The row of the loose-file field `id`: its path, size, *Edit*, *View* and *Show changes*. */
const message = (id: string): HTMLElement => {
  const row = parts(id).find((one) => one.getAttribute("role") === "group");
  if (!row) throw new Error(`no message "${id}" in the form: ${text(form())}`);
  return row;
};
/** Field `id`'s open panel: the editor, the viewer or the changes. */
const panel = (id: string): HTMLElement | null => parts(id).find((one) => one.classList.contains("tf-bform-loose")) ?? null;
/** Field `id`'s editor, where it is drawn and not hidden. */
const editor = (id: string): HTMLTextAreaElement | null => {
  const area = panel(id)?.querySelector<HTMLTextAreaElement>(".tf-editor textarea") ?? null;
  return area?.closest("[hidden]") ? null : area;
};
/** Field `id`'s viewer. */
const viewer = (id: string): HTMLElement | null => panel(id)?.querySelector<HTMLElement>(".tf-loose") ?? null;
const drawnAs = (id: string): string | null => viewer(id)?.dataset["shows"] ?? null;

const buttons = (scope: Element | null): HTMLButtonElement[] => [...(scope?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
function button(scope: Element | null, words: string): HTMLButtonElement {
  const found = buttons(scope).find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}": ${buttons(scope).map(text).join(" | ")}`);
  return found;
}

function type(input: HTMLTextAreaElement, value: string): void {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

const sent: DirectAction[] = [];
/** What `text_piped` was asked to run, and over which text. */
const piped: { text: string; steps: string[] }[] = [];

const watching = (handlers: Handlers): Handlers => ({
  ...handlers,
  direct_action: (args) => {
    sent.push(args["action"] as DirectAction);
    return handlers["direct_action"]!(args);
  },
  text_piped: (args) => {
    piped.push({ text: String(args["text"]), steps: ((args["steps"] as PipeStep[] | undefined) ?? []).map((one) => one.step) });
    return handlers["text_piped"]!(args);
  },
});

async function openForm(): Promise<void> {
  sent.length = 0;
  piped.length = 0;
  await openPage(`${YARD}/transfer/${WAITING}`, watching);
  const link = (): HTMLAnchorElement | undefined => [...(shown()?.querySelectorAll<HTMLAnchorElement>("a") ?? [])].find((a) => text(a) === "Recover with changes…");
  await until(() => link() !== undefined, "the problem block never linked the form");
  press(link()!);
  await until(() => form() !== null, "the form never drew");
  await until(() => !text(form()).includes("Reading "), "the messages were never read");
}

/** Open `invoiceOut`'s editor and change its total to 1920.00: answers the text as edited. */
async function editTheTotal(): Promise<string> {
  press(button(message("invoiceOut"), "Edit"));
  await until(() => editor("invoiceOut") !== null, "the editor never opened");
  const edited = editor("invoiceOut")!.value.replace("<total>1840.00</total>", "<total>1920.00</total>");
  expect(edited).not.toBe(editor("invoiceOut")!.value);
  type(editor("invoiceOut")!, edited);
  return edited;
}

test("Show changes stands on a changed loose file alone, and draws the line diff of the text as read and as edited", async () => {
  await openForm();
  for (const id of ["invoiceOut", "ordersOut", "desadvOut"]) {
    expect(buttons(message(id)).map(text), `${id} unchanged`).not.toContain("Show changes");
  }
  await editTheTotal();
  expect(buttons(message("ordersOut")).map(text), "the others stay unchanged").not.toContain("Show changes");
  press(button(message("invoiceOut"), "Show changes"));
  await until(() => panel("invoiceOut")?.querySelector(".tf-dview") != null, "no changes were drawn");
  const drawn = text(panel("invoiceOut"));
  expect(drawn).toContain("<total>1840.00</total>");
  expect(drawn).toContain("<total>1920.00</total>");
  expect(editor("invoiceOut"), "the changes stand in the editor's place").toBeNull();
});

test("View draws the XML view of the text as edited, read-only, and Edit returns to the same line", async () => {
  await openForm();
  const edited = await editTheTotal();
  const area = editor("invoiceOut")!;
  const at = edited.indexOf("1920.00");
  area.setSelectionRange(at, at);
  press(button(message("invoiceOut"), "View"));
  await until(() => drawnAs("invoiceOut") === "xml", `View never drew the XML view (${drawnAs("invoiceOut") ?? "no viewer"})`);
  await until(() => text(viewer("invoiceOut")).includes("1920.00"), `the edit never drew: ${text(viewer("invoiceOut"))}`);
  expect(text(viewer("invoiceOut"))).not.toContain("1840.00");
  expect(editor("invoiceOut"), "read-only: no editor while viewing").toBeNull();
  expect(buttons(viewer("invoiceOut")).map(text), "nothing of the edit is saved from View").not.toContain("Download");
  expect(text(viewer("invoiceOut")?.querySelector("header"))).toContain("Render as");

  // A pointer's press takes focus to the button pressed.
  const back = button(message("invoiceOut"), "Edit");
  back.focus();
  expect(document.activeElement).toBe(back);
  press(back);
  await until(() => editor("invoiceOut") !== null, "Edit never returned to the editor");
  expect(viewer("invoiceOut")).toBeNull();
  expect(editor("invoiceOut")!.value).toBe(edited);
  expect(document.activeElement, "the editor has the caret back").toBe(editor("invoiceOut"));
  expect(editor("invoiceOut")!.selectionStart, "at the same place").toBe(at);
});

test("View follows the text under it: after Reset it draws the loose file as read", async () => {
  await openForm();
  await editTheTotal();
  press(button(message("invoiceOut"), "View"));
  await until(() => text(viewer("invoiceOut")).includes("1920.00"), "View never drew the edit");
  press(button(form(), "Reset"));
  await until(() => text(viewer("invoiceOut")).includes("1840.00"), `View still draws the edit after Reset: ${text(viewer("invoiceOut"))}`);
  expect(text(viewer("invoiceOut"))).not.toContain("1920.00");
});

test("a chain built in View runs on the text as edited and leaves what Recover sends as typed", async () => {
  await openForm();
  const edited = await editTheTotal();
  press(button(message("invoiceOut"), "View"));
  await until(() => drawnAs("invoiceOut") === "xml", "View never drew the XML view");
  press(button(viewer("invoiceOut"), "Pipeline"));
  press(button(viewer("invoiceOut"), "Add step…"));
  const step = [...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find((one) => text(one).startsWith("base64"));
  if (!step) throw new Error(`no base64 step: ${[...document.querySelectorAll("[role=menuitem]")].map(text).join(" | ")}`);
  press(step);
  await until(() => piped.length > 0, "the chain never ran");
  expect(piped[0], "over the text as edited").toMatchObject({ text: edited });

  press(button(form(), "Recover…"));
  await until(() => dialog() !== null, "Recover asked nothing");
  press(dialogButton("Recover"));
  await until(() => sent.length === 1, "Recover was never sent");
  const invoice = sent[0]!.fields.find((one) => one.id === "invoiceOut");
  expect(invoice).toMatchObject({ kind: "bytes", read: `${WAITING}-m3` });
  const bytes = Uint8Array.from(atob(invoice?.kind === "bytes" ? (invoice.edited ?? "") : ""), (c) => c.charCodeAt(0));
  expect(new TextDecoder().decode(bytes), "the raw edit, no chain over it").toBe(edited);
});

test("Zen works on the editor and on View, and leaving it returns to the form as it was", async () => {
  const zen = () => document.querySelector("main.tf-main")?.classList.contains("tf-zen") ?? false;
  await openForm();
  key("z");
  expect(zen(), "no editor open: the form is no place of Zen's").toBe(false);
  const edited = await editTheTotal();
  editor("invoiceOut")!.blur();
  key("z");
  await until(zen, "Z never drew the editor in Zen mode");
  expect(editor("invoiceOut")!.value).toBe(edited);
  expect(panel("invoiceOut")!.classList.contains("tf-bform-open"), "the panel Zen keeps").toBe(true);

  press(button(message("invoiceOut"), "View"));
  await until(() => drawnAs("invoiceOut") === "xml", "View never drew the XML view");
  expect(zen(), "Zen holds from the editor to View").toBe(true);
  key("z");
  await until(() => !zen(), "Z never left Zen mode");
  expect(drawnAs("invoiceOut")).toBe("xml");

  key("z");
  await until(zen, "Z never drew View in Zen mode");
  press(button(message("invoiceOut"), "View"));
  await until(() => !zen(), "Zen mode outlived the last panel");
  expect(button(form(), "Reset").getAttribute("aria-disabled"), "the edit is kept").toBeNull();
});
