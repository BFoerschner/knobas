/**
 * *Recover with changes…* over the fake (spec #2879, #2882): a waiting transfer's *Problem* block links its form on the
 * transfer's own page. *Recover*, the fixture's direct-only action, asks once with the changed fields by their labels,
 * says *Recover, sending…* in its button's words, is sent directly and never queued, and once it's done the page goes to *Overview*. A transfer that
 * moved on is refused with the fixture's reason and the edit stays; with the source silent it fails at once and keeps
 * the edit; one with no answer says it may have happened and isn't sent again. A transfer that isn't waiting shows the
 * note on the form's address.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction } from "../../ipc/entity";
import type { DirectReply } from "../../ipc/sources";
import { dialog, dialogButton, dialogLines, key, openPage, press, shown, text, until, usePageHarness, writes, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** A *Restow* of the rail lane waiting at *Lift*. */
const WAITING = "rail-89806314";
/** The yard's newest transfer, running. */
const RUNNING = "reefer-89806319";

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The labels of the form's fields, in order. */
const labels = (): string[] => [...(form()?.querySelectorAll(".tf-bform-grid label") ?? [])].map(text);

/** The control of the field labelled `label`. */
function field(label: string): HTMLInputElement | HTMLTextAreaElement {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  const control = found === undefined ? null : form()?.querySelector<HTMLInputElement | HTMLTextAreaElement>(`#${CSS.escape(found.htmlFor)}`);
  if (!control) throw new Error(`no field "${label}" in the form: ${text(form())}`);
  return control;
}

function button(words: string): HTMLButtonElement {
  const found = [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}" in the form: ${text(form())}`);
  return found;
}

/** What the form says beside its buttons; `null` for nothing said. */
const said = (): string | null => {
  const line = form()?.querySelector(".tf-bform-foot .tf-bform-said");
  return line ? text(line) : null;
};

function type(input: HTMLInputElement | HTMLTextAreaElement, value: string): void {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.blur();
  flushSync();
}

/** Every action sent directly since the page opened. */
const sent: DirectAction[] = [];
/** How the source answers a direct action now: the fake's own, unless a test answers for it. */
let answer: ((fake: () => unknown) => unknown) | null = null;
/** Whether the yard's reads fail, a silent source. */
let down = false;

const watching = (handlers: Handlers): Handlers => ({
  ...handlers,
  direct_action: (args) => {
    sent.push(args["action"] as DirectAction);
    const fake = () => handlers["direct_action"]!(args);
    return answer === null ? fake() : answer(fake);
  },
  page_view: (args) => {
    if (down) throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
    return handlers["page_view"]!(args);
  },
});

/** The first text variable of the form, by its label: one the test changes. */
const variable = (): string => labels().find((label) => label !== "Waits at")!;

/** Open `key`'s form through its *Problem* block's link. */
async function openForm(key: string = WAITING): Promise<void> {
  sent.length = 0;
  answer = null;
  down = false;
  await openPage(`${YARD}/transfer/${key}`, watching);
  const link = (): HTMLAnchorElement | undefined => [...(shown()?.querySelectorAll<HTMLAnchorElement>("a") ?? [])].find((a) => text(a) === "Recover with changes…");
  await until(() => link() !== undefined, "the problem block never linked the form");
  press(link()!);
  await until(() => form() !== null, "the form never drew");
}

test("the Problem block's link opens the form on the transfer's page: the step it waits at, then its variables", async () => {
  await openForm();
  expect(location.hash).toContain(`transfer/${WAITING}`);
  expect(location.hash).toContain("tab=recover");
  expect(labels()[0]).toBe("Waits at");
  expect(field("Waits at").readOnly).toBe(true);
  expect(labels().length, "its variables").toBeGreaterThan(1);
  expect(button("Recover…").getAttribute("aria-disabled"), "nothing changed").toBe("true");
});

test("Recover asks with the changed labels, says Recover, sending…, is sent directly, never queued, and the page goes to Overview", async () => {
  await openForm();
  const name = variable();
  type(field(name), "released");
  let land: (() => void) | null = null;
  answer = (fake) => new Promise((resolve) => (land = () => resolve(fake())));
  press(button("Recover…"));
  await until(() => dialog() !== null, "Recover asked nothing");
  // The title says what it does to what; the body says what follows without asking again (design system, Dialogs).
  expect(text(dialog()!.querySelector("h2"))).toBe(`Recover transfer ${WAITING} with changes to ${name}?`);
  expect(dialogLines()).toEqual(["It goes straight to the source, once, and is never queued. Your changes stay here until it answers."]);
  expect(sent, "nothing sent before the answer").toEqual([]);
  press(dialogButton("Recover"));
  await until(() => said() === "Recover, sending…", "Recover, sending… never stood");
  expect(field(name).value, "the edit kept while it is out").toBe("released");
  land!();
  await until(() => !location.hash.includes("tab=recover"), "the page never went to Overview");
  expect(location.hash).toContain(`transfer/${WAITING}`);
  expect(dialog(), "leaving asked nothing: the source holds the edit").toBeNull();
  expect(sent).toHaveLength(1);
  expect(sent[0]).toMatchObject({ id: "recover_with_changes", entity: `a-yard:${WAITING}` });
  expect(sent[0]!.fields.find((one) => one.id === name)).toMatchObject({ kind: "plain", edited: "released" });
  expect(writes, "nothing queued").toEqual([]);
});

test("Cancel on the ask sends nothing and keeps the edit", async () => {
  await openForm();
  const name = variable();
  type(field(name), "released");
  press(button("Recover…"));
  await until(() => dialog() !== null, "Recover asked nothing");
  press(dialogButton("Cancel"));
  await until(() => dialog() === null, "Cancel never closed the ask");
  expect(sent).toEqual([]);
  expect(field(name).value).toBe("released");
});

test("a transfer that moved on is refused with the fixture's reason, and the edit stays", async () => {
  await openForm();
  const name = variable();
  type(field(name), "released");
  answer = () => ({ kind: "refused", reason: `${WAITING} is running now, not waiting: it moved on since the form was read.` }) satisfies DirectReply;
  press(button("Recover…"));
  await until(() => dialog() !== null, "Recover asked nothing");
  press(dialogButton("Recover"));
  await until(() => said() !== null && said() !== "Recover, sending…", "the recovery never answered");
  expect(said()).toBe(`Recover refused: ${WAITING} is running now, not waiting: it moved on since the form was read.`);
  expect(field(name).value, "the edit stays").toBe("released");
  expect(location.hash).toContain("tab=recover");
});

test("with the source silent Recover fails at once and keeps the edit; one with no answer says it may have happened", async () => {
  await openForm();
  const name = variable();
  type(field(name), "released");
  answer = () => ({ kind: "unanswered", message: "No answer from the source: it may have been stored" }) satisfies DirectReply;
  press(button("Recover…"));
  press(dialogButton("Recover"));
  await until(() => said() !== null && said() !== "Recover, sending…", "the recovery never answered");
  expect(said()).toBe("No answer from the source: Recover may have gone through, so it is not sent again.");
  expect(sent, "sent once").toHaveLength(1);
  expect(field(name).value).toBe("released");

  down = true;
  key("r");
  await until(() => text(shown()?.querySelector(".tf-heldnote")).includes("did not answer"), "the read never failed");
  type(field(name), "released again");
  press(button("Recover…"));
  press(dialogButton("Recover"));
  await until(() => said()?.startsWith("Harbour yard did not answer") === true, "Recover waited for a silent yard");
  expect(said()).toBe("Harbour yard did not answer, so Recover was not sent: the yard did not answer within 30 s");
  expect(sent, "nothing sent to a silent yard").toHaveLength(1);
  expect(field(name).value).toBe("released again");
});

/** The question asked before the address changes, with its buttons; `null` while none is asked. */
const leaveAsked = (): string | null => {
  const open = dialog();
  return open === null ? null : `${text(open.querySelector("h2"))} [${[...open.querySelectorAll("button")].map(text).filter(Boolean).join(", ")}]`;
};

test("Back with a changed variable asks Discard your changes?: Stay keeps the edit, Discard leaves the form", async () => {
  await openForm();
  const name = variable();
  type(field(name), "released");
  const at = location.hash;
  key("[", { metaKey: true });
  await until(() => leaveAsked() !== null, "Back asked nothing");
  expect(leaveAsked()).toBe("Discard your changes? [Stay, Discard]");
  press(dialogButton("Stay"));
  expect(location.hash).toBe(at);
  expect(field(name).value, "the edit as it was").toBe("released");

  key("[", { metaKey: true });
  await until(() => leaveAsked() !== null, "Back asked nothing the second time");
  press(dialogButton("Discard"));
  await until(() => !location.hash.includes("tab=recover"), "Discard never went back");
  expect(location.hash).toContain(`transfer/${WAITING}`);
  expect(sent, "nothing sent").toEqual([]);
});

test("a transfer that isn't waiting shows the note on the form's address", async () => {
  sent.length = 0;
  down = false;
  await openPage(`${YARD}/transfer/${RUNNING}?tab=recover`, watching);
  await until(() => text(shown()).includes("is not waiting"), "the note never drew");
  expect(text(shown())).toContain(`${RUNNING} is not waiting at a step, so there is nothing to recover with changes.`);
  expect(form()).toBeNull();
});
