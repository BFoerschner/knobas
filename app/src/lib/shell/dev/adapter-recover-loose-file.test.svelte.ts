/**
 * A loose file in the recovery form over the fake (spec #2879, #2883): each loose file the waiting transfer holds is
 * a loose-file field, read once when the form opens. *Edit* opens the shared editor on its bytes in UTF-8, and on the
 * EDIFACT one offers *Read as Windows-1252*, which reads `Müller`. A change marks it *changed*, *Reset* undoes it, and a
 * character the set can't hold is named with its line and holds *Recover* off. The gzip file and one too large say
 * why they can't be edited, in the Code page's words. *Recover* asks naming the field, sends it as ISO 8859-1 bytes,
 * and *Messages* then lists the new version as written again, with *Compare with before*.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction, SourceView } from "../../ipc/entity";
import { frameLoose, unframeLoose } from "../../ipc/sources";
import { suiteClock } from "../test-clock";
import { advanceWatch, dialog, dialogButton, fakeClock, key, openPage, press, reads, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** A *Restow* of the rail lane waiting at *Lift*: it holds `ordersOut`, `desadvOut` and `statusIn` written again. */
const WAITING = "rail-89806314";

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The parts of the loose-file field `id` (the fixture names each field by its variable): its row, what it says, its editor. */
const parts = (id: string): HTMLElement[] => [...(form()?.querySelectorAll<HTMLElement>(`[data-loose="${CSS.escape(id)}"]`) ?? [])];

/** The row of the loose-file field `id`: its path, size and *Edit*, labelled by its label. */
function looseRow(id: string): HTMLElement {
  const row = parts(id).find((one) => one.getAttribute("role") === "group");
  if (!row) throw new Error(`no loose-file field "${id}" in the form: ${text(form())}`);
  expect(text(form()?.querySelector(`#${CSS.escape(row.getAttribute("aria-labelledby") ?? "")}`))).toBe(id);
  return row;
}

/** What field `id` says under its row: why it can't be edited, that it is read. */
const says = (id: string): string => text(parts(id).find((one) => one.classList.contains("tf-bform-desc")));

/** The mark on field `id`'s row, `""` for none. */
const markOf = (id: string): string => text(looseRow(id).querySelector(".tf-bform-mark"));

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
  const recover = button(form(), "Recover…");
  return recover.getAttribute("aria-disabled") === "true" ? recover.title : null;
};

/** Every byte read asked, by key, and every action sent directly, since the page opened. */
const asked: string[] = [];
const sent: DirectAction[] = [];
/** The bytes each byte read answered, by key. */
const answered = new Map<string, Uint8Array>();
/** The key whose byte read the source answers *too large*, past its own limit. */
let tooLarge: string | null = null;
/** The key whose byte read the source answers *no longer there*, nothing kept. */
let gone: string | null = null;
/** The field the source draws read-only, `null` for none. */
let readOnlyField: string | null = null;

/** `view` with field {@link readOnlyField} of its form drawn read-only, as an adapter may draw one. */
function readOnly(view: SourceView): SourceView {
  return {
    ...view,
    sections: view.sections.map((section) => ({
      ...section,
      blocks: section.blocks.map((block) => (block.type !== "form" ? block : { ...block, fields: block.fields.map((one) => (one.id === readOnlyField ? { ...one, read_only: true } : one)) })),
    })),
  };
}

const watching = (handlers: Handlers): Handlers => ({
  ...handlers,
  loose_bytes: async (args) => {
    const key = (args["file"] as { key: string }).key;
    // The model *Overview* draws inline (#2972) is no loose file of the form.
    if (!key.startsWith("model-")) asked.push(key);
    if (key === tooLarge) return frameLoose({ outcome: "too_large", size: 3 * 1024 * 1024, cap: null });
    if (key === gone) return frameLoose({ outcome: "gone" });
    const answer = await handlers["loose_bytes"]!(args);
    const raw = answer instanceof ArrayBuffer ? new Uint8Array(answer) : Uint8Array.from(answer as ArrayLike<number>);
    answered.set(key, unframeLoose(raw).bytes);
    return answer;
  },
  direct_action: (args) => {
    sent.push(args["action"] as DirectAction);
    return handlers["direct_action"]!(args);
  },
  page_view: async (args) => readOnly((await handlers["page_view"]!(args)) as SourceView),
});

/** How the source answers while the form opens. */
interface Opening {
  /** The key the source answers *too large*. */
  tooLarge?: string;
  /** The key the source answers *no longer there*. */
  gone?: string;
  /** The clock is faked ({@link fakeClock}), so the wait moves it on a little at each look, as the page's own timers need. */
  fakedClock?: boolean;
}

/** Open the waiting transfer's form through its *Problem* block's link, and wait for its loose files to be read. */
async function openForm(opening: Opening = {}): Promise<void> {
  asked.length = 0;
  sent.length = 0;
  answered.clear();
  tooLarge = opening.tooLarge ?? null;
  gone = opening.gone ?? null;
  readOnlyField = null;
  await openPage(`${YARD}/transfer/${WAITING}`, watching);
  const link = (): HTMLAnchorElement | undefined => [...(shown()?.querySelectorAll<HTMLAnchorElement>("a") ?? [])].find((a) => text(a) === "Recover with changes…");
  await until(() => link() !== undefined, "the problem block never linked the form");
  press(link()!);
  for (let look = 0; opening.fakedClock === true && look < 60 && form() === null; look += 1) await advanceWatch(50);
  await until(() => form() !== null, "the form never drew");
  await until(() => !text(form()).includes("Reading "), "the loose files were never read");
}

test("the form reads each loose file once when it opens, and the gzip one says it can't be edited", async () => {
  await openForm();
  expect(asked.sort()).toEqual([`${WAITING}-m2`, `${WAITING}-m4`, `${WAITING}-m5`]);
  expect(text(looseRow("ordersOut"))).toContain("Restow/ordersOut");
  expect(says("statusIn")).toBe("A binary file is not edited here");
  const edit = button(looseRow("statusIn"), "Edit");
  expect(edit.getAttribute("aria-disabled")).toBe("true");
  expect(edit.title).toBe("A binary file is not edited here");
  press(edit);
  expect(editor("statusIn"), "no editor on a binary file").toBeNull();
});

test("a watch read of the form asks for no loose file again", async () => {
  // The suite's own instant, the clock faked from it so the watch reads only when moved on.
  fakeClock(suiteClock());
  await openForm({ fakedClock: true });
  expect(asked).toHaveLength(3);
  const before = reads.length;
  await advanceWatch(10_000);
  await until(() => reads.slice(before).some((read) => read.endsWith("?tab=recover")), "the watch never read the form again");
  expect(asked, "the same keys landed: nothing read again").toHaveLength(3);
});

test("one too large says why it can't be edited, in the Code page's words", async () => {
  // Past the source's own limit, as the fixture answers its 3 MiB manifest.
  await openForm({ tooLarge: `${WAITING}-m4` });
  expect(says("desadvOut")).toBe("The file is longer than knobas shows, so it is not edited here");
  expect(button(looseRow("desadvOut"), "Edit").getAttribute("aria-disabled")).toBe("true");
  expect(says("ordersOut"), "the others read as ever").toBe("");
});

test("a read-only one offers View, and its Edit is off with the reason", async () => {
  await openForm();
  readOnlyField = "ordersOut";
  // A read lands the field read-only, as the source draws it now.
  key("r");
  await until(() => button(looseRow("ordersOut"), "Edit").getAttribute("aria-disabled") === "true", "the read never landed the field read-only");
  expect(button(looseRow("ordersOut"), "Edit").title).toBe("The source draws this field read-only, so it is not edited here");
  const view = button(looseRow("ordersOut"), "View");
  expect([view.getAttribute("aria-disabled"), view.title], "View reads it all the same, with no reason to be off").toEqual([null, ""]);
});

test("one no longer there says why it can't be edited, in the Code page's words", async () => {
  await openForm({ gone: `${WAITING}-m4` });
  expect(says("desadvOut")).toBe("The file is no longer on the server, so it is not edited here");
  const edit = button(looseRow("desadvOut"), "Edit");
  expect(edit.getAttribute("aria-disabled")).toBe("true");
  expect(edit.title).toBe("The file is no longer on the server, so it is not edited here");
});

test("Edit on the EDIFACT file reads Müller as Windows-1252, a change marks it, Reset undoes it, and a character outside the set holds Recover off", async () => {
  await openForm();
  press(button(looseRow("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  expect(editor("ordersOut")!.value, "UTF-8 first: the byte reads as a replacement").toContain("M�ller");
  press(button(opened("ordersOut"), "Read as Windows-1252"));
  flushSync();
  expect(editor("ordersOut")!.value).toContain("NAD+BY+++Müller GmbH");
  expect(markOf("ordersOut"), "reading in another set changes no byte").toBe("");
  expect(text(looseRow("ordersOut"))).toContain("read as Windows-1252");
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

test("an edit made in UTF-8 on bytes that aren't keeps Read as Windows-1252…, which asks, then reads them again in it", async () => {
  await openForm();
  press(button(looseRow("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("GmbH", "AG"));
  expect(recoverOff()).toBe("ordersOut: Its bytes are not UTF-8, so writing it back in UTF-8 would change bytes you didn't edit. Read it as Windows-1252.");

  // The way out the reason names stands: it asks first, since the edit was made on the bytes read in UTF-8.
  press(button(opened("ordersOut"), "Read as Windows-1252…"));
  await until(() => dialog() !== null, "it asked nothing");
  expect(text(dialog()!.querySelector("h2"))).toBe("Read ordersOut as Windows-1252?");
  press(dialogButton("Cancel"));
  await until(() => dialog() === null, "Cancel never closed it");
  expect(editor("ordersOut")!.value, "Cancel keeps the edit").toContain("AG");

  press(button(opened("ordersOut"), "Read as Windows-1252…"));
  await until(() => dialog() !== null, "it asked nothing the second time");
  press(dialogButton("Read as Windows-1252"));
  await until(() => dialog() === null, "it never closed");
  flushSync();
  expect(editor("ordersOut")!.value).toContain("NAD+BY+++Müller GmbH");
  expect(markOf("ordersOut"), "the edit made in UTF-8 is gone").toBe("");
  expect(text(looseRow("ordersOut"))).toContain("read as Windows-1252");
  expect(recoverOff()).toBe("Change a field to save.");
});

/** The question asked before the address changes, with its buttons; `null` while none is asked. */
const leaveAsked = (): string | null => {
  const open = dialog();
  return open === null ? null : `${text(open.querySelector("h2"))} [${[...open.querySelectorAll("button")].map(text).filter(Boolean).join(", ")}]`;
};

test("Back with a changed loose file asks Discard your changes?: Stay keeps the edit, Discard leaves the form", async () => {
  await openForm();
  press(button(looseRow("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  press(button(opened("ordersOut"), "Read as Windows-1252"));
  flushSync();
  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("Müller GmbH", "Müller-Bäcker GmbH"));
  editor("ordersOut")!.blur();
  const at = location.hash;
  key("[", { metaKey: true });
  await until(() => leaveAsked() !== null, "Back asked nothing");
  expect(leaveAsked()).toBe("Discard your changes? [Stay, Discard]");
  press(dialogButton("Stay"));
  expect(location.hash).toBe(at);
  expect(markOf("ordersOut")).toBe("changed");
  expect(editor("ordersOut")!.value, "the edit as it was").toContain("Müller-Bäcker GmbH");

  key("[", { metaKey: true });
  await until(() => leaveAsked() !== null, "Back asked nothing the second time");
  press(dialogButton("Discard"));
  await until(() => !location.hash.includes("tab=recover"), "Discard never went back");
  expect(sent, "nothing sent").toEqual([]);
});

/**
 * A browser store that keeps what is set in it, for a test to look into (as `adapter-form`'s): the test environment
 * has none of its own, and the app reaches `localStorage` and `sessionStorage` where it writes, never earlier.
 */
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

test("Recover asks naming the loose file, sends it as ISO 8859-1 bytes, and Messages lists it as written again", async () => {
  const was = { localStorage: Object.getOwnPropertyDescriptor(window, "localStorage"), sessionStorage: Object.getOwnPropertyDescriptor(window, "sessionStorage") };
  Object.defineProperty(window, "localStorage", { value: local, configurable: true, writable: true });
  Object.defineProperty(window, "sessionStorage", { value: session, configurable: true, writable: true });
  try {
    await recoverWithAnEditedFile();
  } finally {
    for (const [name, descriptor] of Object.entries(was)) {
      if (descriptor === undefined) delete (window as unknown as Record<string, unknown>)[name];
      else Object.defineProperty(window, name, descriptor);
    }
  }
});

async function recoverWithAnEditedFile(): Promise<void> {
  await openForm();
  press(button(looseRow("ordersOut"), "Edit"));
  await until(() => editor("ordersOut") !== null, "the editor never opened");
  press(button(opened("ordersOut"), "Read as Windows-1252"));
  flushSync();
  type(editor("ordersOut")!, editor("ordersOut")!.value.replace("Müller GmbH", "Müller-Bäcker GmbH"));
  // Nothing of the edit is kept as a draft: no browser storage key holds it.
  expect(held()).toEqual([]);
  press(button(form(), "Recover…"));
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
  // The gzip file and the IDoc nobody edited are handed back as read, byte for byte.
  for (const [id, key] of [["statusIn", `${WAITING}-m5`], ["desadvOut", `${WAITING}-m4`]] as const) {
    const field = fields.find((one) => one.id === id);
    expect(field).toMatchObject({ kind: "bytes", read: key });
    const back = Uint8Array.from(atob(field?.kind === "bytes" ? (field.edited ?? "") : ""), (c) => c.charCodeAt(0));
    expect(back, `${id} as read`).toEqual(answered.get(key));
  }

  location.hash = `${YARD}/transfer/${WAITING}?tab=messages&message=${WAITING}-m2-r1`;
  const rows = () => [...(shown()?.querySelectorAll(".tf-filelist-file") ?? [])].map(text);
  await until(() => rows().some((row) => row.includes("written again") && row.startsWith("ordersOut")), "Messages never listed the new version");
  const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
  await until(
    () => [...(viewer()?.querySelectorAll<HTMLButtonElement>("header .tf-seg button") ?? [])].some((b) => text(b) === "Compare with before"),
    "the new version offered no Compare with before",
  );
  expect(held(), "no browser storage key holds the edit afterwards").toEqual([]);
}
