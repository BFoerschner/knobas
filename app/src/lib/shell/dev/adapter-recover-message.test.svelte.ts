/**
 * A message in the recovery form over the fake (spec #2879, #2883): each message the waiting transfer holds is a
 * loose-file field, read once when the form opens. *Edit* opens the shared editor on its bytes in UTF-8, and on the
 * EDIFACT one offers *Read as Windows-1252*, which reads `Müller`. A change marks it *changed*, *Reset* undoes it, and a
 * character the set can't hold is named with its line and holds *Recover* off. The gzip message and one too large say
 * why they can't be edited, in the Code page's words. *Recover* asks naming the message, sends it as ISO 8859-1 bytes,
 * and *Messages* then lists the new version as written again, with *Compare with before*.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction } from "../../ipc/entity";
import { frameLoose } from "../../ipc/sources";
import { dialog, dialogButton, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** A *Restow* of the rail lane waiting at *Lift*: it holds `ordersOut`, `desadvOut` and `statusIn` written again. */
const WAITING = "rail-89806314";

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The parts of the loose-file field `id` (the fixture names a message's field by its variable): its row, what it says, its editor. */
const parts = (id: string): HTMLElement[] => [...(form()?.querySelectorAll<HTMLElement>(`[data-loose="${CSS.escape(id)}"]`) ?? [])];

/** The row of the loose-file field `id`: its path, size and *Edit*, labelled by its label. */
function message(id: string): HTMLElement {
  const row = parts(id).find((one) => one.getAttribute("role") === "group");
  if (!row) throw new Error(`no message "${id}" in the form: ${text(form())}`);
  expect(text(form()?.querySelector(`#${CSS.escape(row.getAttribute("aria-labelledby") ?? "")}`))).toBe(id);
  return row;
}

/** What field `id` says under its row: why it can't be edited, that it is read. */
const says = (id: string): string => text(parts(id).find((one) => one.classList.contains("tf-bform-desc")));

/** The mark on field `id`'s row, `""` for none. */
const markOf = (id: string): string => text(message(id).querySelector(".tf-bform-mark"));

/** Field `id`'s open editor, with the offer and the problem above it. */
const opened = (id: string): HTMLElement | null => parts(id).find((one) => one.classList.contains("tf-bform-loose")) ?? null;

function button(scope: Element | null, words: string): HTMLButtonElement {
  const found = [...(scope?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}": ${text(scope)}`);
  return found;
}

const editor = (id: string): HTMLTextAreaElement | null => opened(id)?.querySelector<HTMLTextAreaElement>(".tf-editor textarea") ?? null;

function type(input: HTMLTextAreaElement, value: string): void {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

/** Why *Recover* is off, `null` while it can be pressed. */
const recoverOff = (): string | null => {
  const recover = button(form(), "Recover");
  return recover.getAttribute("aria-disabled") === "true" ? recover.title : null;
};

/** Every byte read asked, by key, and every action sent directly, since the page opened. */
const asked: string[] = [];
const sent: DirectAction[] = [];
/** The key whose byte read the source answers *too large*, past its own limit. */
let tooLarge: string | null = null;

const watching = (handlers: Handlers): Handlers => ({
  ...handlers,
  loose_bytes: (args) => {
    const key = (args["file"] as { key: string }).key;
    asked.push(key);
    if (key === tooLarge) return frameLoose({ outcome: "too_large", size: 3 * 1024 * 1024, cap: null });
    return handlers["loose_bytes"]!(args);
  },
  direct_action: (args) => {
    sent.push(args["action"] as DirectAction);
    return handlers["direct_action"]!(args);
  },
});

/** Open the waiting transfer's form through its *Problem* block's link, and wait for its messages to be read. */
async function openForm(large: string | null = null): Promise<void> {
  asked.length = 0;
  sent.length = 0;
  tooLarge = large;
  await openPage(`${YARD}/transfer/${WAITING}`, watching);
  const link = (): HTMLAnchorElement | undefined => [...(shown()?.querySelectorAll<HTMLAnchorElement>("a") ?? [])].find((a) => text(a) === "Recover with changes…");
  await until(() => link() !== undefined, "the problem block never linked the form");
  press(link()!);
  await until(() => form() !== null, "the form never drew");
  await until(() => !text(form()).includes("Reading "), "the messages were never read");
}

test("the form reads each message once when it opens, and the gzip one says it can't be edited", async () => {
  await openForm();
  expect(asked.sort()).toEqual([`${WAITING}-m2`, `${WAITING}-m4`, `${WAITING}-m5`]);
  expect(text(message("ordersOut"))).toContain("Restow/ordersOut");
  expect(says("statusIn")).toBe("A binary file is not edited here");
  const edit = button(message("statusIn"), "Edit");
  expect(edit.getAttribute("aria-disabled")).toBe("true");
  expect(edit.title).toBe("A binary file is not edited here");
  press(edit);
  expect(editor("statusIn"), "no editor on a binary file").toBeNull();
  // A watch read lands the same keys: nothing is read again.
  location.hash = location.hash;
  expect(asked).toHaveLength(3);
});

test("one too large says why it can't be edited, in the Code page's words", async () => {
  // Past the source's own limit, as the fixture answers its 3 MiB manifest.
  await openForm(`${WAITING}-m4`);
  expect(says("desadvOut")).toBe("The file is longer than knobas shows, so it is not edited here");
  expect(button(message("desadvOut"), "Edit").getAttribute("aria-disabled")).toBe("true");
  expect(says("ordersOut"), "the others read as ever").toBe("");
});

test("Edit on the EDIFACT message reads Müller as Windows-1252, a change marks it, Reset undoes it, and a character outside the set holds Recover off", async () => {
  await openForm();
  press(button(message("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  expect(editor("ordersOut")!.value, "UTF-8 first: the byte reads as a replacement").toContain("M�ller");
  press(button(opened("ordersOut"), "Read as Windows-1252"));
  flushSync();
  expect(editor("ordersOut")!.value).toContain("NAD+BY+++Müller GmbH");
  expect(markOf("ordersOut"), "reading in another set changes no byte").toBe("");
  expect(text(message("ordersOut"))).toContain("read as Windows-1252");
  expect(recoverOff()).toBe("Change a field to save.");

  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("Müller GmbH", "Müller-Bäcker GmbH"));
  expect(markOf("ordersOut")).toBe("changed");
  expect(recoverOff()).toBeNull();

  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("Müller-Bäcker", "Kőszeg"));
  expect(text(opened("ordersOut")?.querySelector(".tf-bform-bad"))).toBe("Line 1 holds “ő”, which Windows-1252 can't hold.");
  expect(recoverOff()).toBe("ordersOut: Line 1 holds “ő”, which Windows-1252 can't hold.");

  press(button(form(), "Reset"));
  flushSync();
  expect(markOf("ordersOut")).toBe("");
  expect(editor("ordersOut")!.value).toContain("NAD+BY+++Müller GmbH");
  expect(recoverOff()).toBe("Change a field to save.");
});

/** A browser store that keeps what is set in it, for a test to look into (as `adapter-form`'s). */
function keptStorage(): Storage & { all: () => string[] } {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key) => map.get(key) ?? null,
    key: (index) => [...map.keys()][index] ?? null,
    removeItem: (key) => void map.delete(key),
    setItem: (key, value) => void map.set(key, String(value)),
    all: () => [...map].flat(),
  };
}

const local = keptStorage();
const session = keptStorage();
/** The entries of either browser store that hold the edit. */
const held = () => [...local.all(), ...session.all()].filter((entry) => entry.includes("Bäcker"));

test("Recover asks naming the message, sends it as ISO 8859-1 bytes, and Messages lists it as written again", async () => {
  const sessionWas = Object.getOwnPropertyDescriptor(window, "sessionStorage");
  Object.defineProperty(window, "localStorage", { value: local, configurable: true, writable: true });
  Object.defineProperty(window, "sessionStorage", { value: session, configurable: true, writable: true });
  try {
    await recoverWithAMessage();
  } finally {
    if (sessionWas !== undefined) Object.defineProperty(window, "sessionStorage", sessionWas);
  }
});

async function recoverWithAMessage(): Promise<void> {
  await openForm();
  press(button(message("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  press(button(opened("ordersOut"), "Read as Windows-1252"));
  flushSync();
  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("Müller GmbH", "Müller-Bäcker GmbH"));
  // Nothing of the edit is kept as a draft: no browser storage key holds it.
  expect(held()).toEqual([]);
  press(button(form(), "Recover"));
  await until(() => dialog() !== null, "Recover asked nothing");
  expect(text(dialog())).toContain(`Recover transfer ${WAITING} with changes to ordersOut?`);
  press(dialogButton("Recover"));
  await until(() => !location.hash.includes("tab=recover"), "the page never went to Overview");
  expect(sent).toHaveLength(1);
  const fields = sent[0]!.fields;
  const orders = fields.find((one) => one.id === "ordersOut");
  expect(orders).toMatchObject({ kind: "bytes", read: `${WAITING}-m2` });
  const bytes = Uint8Array.from(atob(orders?.kind === "bytes" ? (orders.edited ?? "") : ""), (c) => c.charCodeAt(0));
  const latin1 = (words: string) => Uint8Array.from([...words].map((c) => c.charCodeAt(0)));
  const holds = (needle: Uint8Array) => bytes.some((_, at) => needle.every((byte, i) => bytes[at + i] === byte));
  expect(holds(latin1("Müller-Bäcker GmbH")), "ü and ä one byte each").toBe(true);
  // The gzip message is handed back as read.
  expect(fields.find((one) => one.id === "statusIn")).toMatchObject({ kind: "bytes", read: `${WAITING}-m5` });
  expect(fields.find((one) => one.id === "statusIn")).not.toMatchObject({ edited: null });

  location.hash = `${YARD}/transfer/${WAITING}?tab=messages&message=${WAITING}-m2-r1`;
  const rows = () => [...(shown()?.querySelectorAll(".tf-filelist-file") ?? [])].map(text);
  await until(() => rows().some((row) => row.includes("written again") && row.startsWith("ordersOut")), "Messages never listed the new version");
  const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
  await until(
    () => [...(viewer()?.querySelectorAll<HTMLButtonElement>("header .tf-seg button") ?? [])].some((b) => text(b) === "Compare with before"),
    "the new version offered no Compare with before",
  );
  expect(held(), "no browser storage key holds the message afterwards").toEqual([]);
}
