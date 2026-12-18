/**
 * Previewing an earlier version in a form over the fake (#3019):
 * 1. Pressing *Preview* on an earlier version's row in the history asks nothing and sends nothing, fills the form with
 *    its proposed values, marks each changed field *was → is*, brings the form into view, and shows the proposal line
 *    with *Dismiss* over the form.
 * 2. Changing a field on top of the proposed values and pressing *Save* sends all values as they stand in the form,
 *    and once the save lands the page drops the preview state and proposal banner.
 * 3. *Reset* or *Dismiss* puts the values as read back, disables *Save*, and returns the page to its plain address.
 * 4. Leaving the preview with nothing typed asks nothing; typing something first makes leaving or previewing another
 *    row ask once (*Discard your changes?*).
 * 5. A secret changed in a later version is never filled; the proposal banner names it and says it stays as it is.
 * 6. A watch read that lands meanwhile treats a proposed value as an edit (keeps it, shows *Now … on the source* if
 *    the source moved under it, and never clobbers a reader's further edit).
 */
import { flushSync } from "svelte";
import { afterEach, expect, test } from "vitest";

import { advanceWatch, cells, dialog, dialogButton, drawnRows, fakeClock, lines, NOON, openPage, press, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

const SETTINGS = `${YARD}?scope=reefer&tab=settings`;

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;
const panel = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bside-panel") ?? null;
const proposalBanner = (): HTMLElement | null => form()?.querySelector<HTMLElement>(".tf-bform-proposal") ?? null;

function field<T extends HTMLElement = HTMLInputElement>(label: string): T {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  const control = found === undefined ? null : form()?.querySelector<T>(`#${CSS.escape(found.htmlFor)}`);
  if (!control) throw new Error(`no field "${label}" in form`);
  return control;
}

const formButton = (words: string): HTMLButtonElement => {
  const found = [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}" in form`);
  return found;
};

const marks = (): string[] => [...(form()?.querySelectorAll(".tf-bform-mark") ?? [])].map(text);

function type(label: string, value: string): void {
  const input = field<HTMLInputElement | HTMLTextAreaElement>(label);
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

const versionRow = (n: number): HTMLElement => {
  const found = drawnRows().find((row) => panel()?.contains(row) && lines(cells(row)[0])[0] === `Version ${n}`);
  if (!found) throw new Error(`no row of version ${n}`);
  return found;
};

const previewLink = (n: number): HTMLAnchorElement => {
  const found = [...versionRow(n).querySelectorAll<HTMLAnchorElement>("a")].find((one) => text(one) === "Preview");
  if (!found) throw new Error(`no Preview link on version ${n}`);
  return found;
};

function clickLink(link: HTMLAnchorElement): void {
  const href = link.getAttribute("href");
  if (!href) throw new Error("link has no href");
  location.hash = href;
}

async function saveValues(changes: Record<string, string>): Promise<void> {
  for (const [label, value] of Object.entries(changes)) type(label, value);
  press(formButton("Save"));
  await advanceWatch(0);
  await advanceWatch(2_800);
}

const origScrollIntoView = Object.getOwnPropertyDescriptor(Element.prototype, "scrollIntoView");
afterEach(() => {
  if (origScrollIntoView) Object.defineProperty(Element.prototype, "scrollIntoView", origScrollIntoView);
  else Reflect.deleteProperty(Element.prototype, "scrollIntoView");
});

test("Preview fills proposed values without sending or asking, brings the form into view, and Save sends edited + proposed values", async () => {
  fakeClock(NOON);
  const scrolled: Element[] = [];
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      scrolled.push(this);
    },
  });

  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "form and history drew");
  await saveValues({ "Speed limit": "30" });
  writes.length = 0;

  // Step 1 & 2 & 3: Preview Version 1 sends nothing, asks nothing, fills fields, marks changed, brings form into view.
  clickLink(previewLink(1));
  await until(() => proposalBanner() !== null, "proposal banner drew");
  expect(writes, "Preview sends nothing").toEqual([]);
  expect(dialog(), "Preview asks nothing").toBeNull();
  expect(location.hash).toContain("version=1");
  expect(text(proposalBanner())).toContain("The values of version 1. Nothing is saved yet.");
  expect(field("Speed limit").value).toBe("25");
  expect(marks()).toEqual(["was 30 → is 25"]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBeNull();
  expect(scrolled.some((el) => el === form()), "form scrolled into view").toBe(true);

  // AC 2: Reader edits Note on top of proposed Speed limit and saves: source gets both.
  type("Note", "Checked before revert");
  expect(marks()).toEqual(["was nothing → is Checked before revert", "was 30 → is 25"]);
  press(formButton("Save"));
  await advanceWatch(0);
  expect(writes).toEqual([
    {
      SourceAction: {
        entity: "a-yard:lane-reefer",
        id: "save_lane_settings",
        fields: {
          note: "Checked before revert",
          speed: "25",
          "knobas:read": JSON.stringify({ note: "", speed: "30" }),
          "knobas:labels": JSON.stringify({ note: "Note", speed: "Speed limit" }),
        },
      },
    },
  ]);

  // Once the save lands, the preview state and proposal banner clear and the form holds the saved values as read.
  await advanceWatch(2_800);
  await until(() => proposalBanner() === null, "proposal dismissed after landed save");
  expect(location.hash).not.toContain("version=");
  expect(field("Speed limit").value).toBe("25");
  expect(field("Note").value).toBe("Checked before revert");
  expect(marks()).toEqual([]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");
});

test("Reset and Dismiss restore the values as read, turn Save off, and drop the version view state", async () => {
  fakeClock(NOON);
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "form and history drew");
  await saveValues({ "Speed limit": "30" });

  // Preview then Reset
  clickLink(previewLink(1));
  await until(() => proposalBanner() !== null, "proposal banner drew");
  expect(field("Speed limit").value).toBe("25");
  press(formButton("Reset"));
  await until(() => proposalBanner() === null && !location.hash.includes("version="), "Reset restored page");
  expect(field("Speed limit").value).toBe("30");
  expect(marks()).toEqual([]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");

  // Preview then Dismiss
  clickLink(previewLink(1));
  await until(() => proposalBanner() !== null, "proposal banner drew again");
  expect(field("Speed limit").value).toBe("25");
  press(formButton("Dismiss"));
  await until(() => proposalBanner() === null && !location.hash.includes("version="), "Dismiss restored page");
  expect(field("Speed limit").value).toBe("30");
  expect(marks()).toEqual([]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");
});

test("leaving or switching Preview asks nothing unless the reader typed something, then asks once", async () => {
  fakeClock(NOON);
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "form and history drew");
  await saveValues({ "Speed limit": "30" });
  await saveValues({ "Speed limit": "35" });

  // Preview Version 1, then immediately Preview Version 2: asks nothing, replaces values.
  clickLink(previewLink(1));
  await until(() => text(proposalBanner()).includes("version 1"), "version 1 proposed");
  expect(field("Speed limit").value).toBe("25");

  clickLink(previewLink(2));
  await until(() => text(proposalBanner()).includes("version 2"), "version 2 proposed");
  expect(dialog(), "switching Preview with nothing typed asks nothing").toBeNull();
  expect(field("Speed limit").value).toBe("30");

  // Leaving the page while previewing with nothing typed asks nothing.
  location.hash = `${YARD}?scope=reefer`;
  await until(() => form() === null, "left Settings without prompt");
  expect(dialog()).toBeNull();

  // Back to Settings, preview Version 1, type something, then click Preview on Version 2 -> asks once!
  location.hash = `${SETTINGS}&version=1`;
  await advanceWatch(1);
  await until(() => text(proposalBanner()).includes("version 1"), "version 1 loaded");
  type("Note", "My own note");

  clickLink(previewLink(2));
  await advanceWatch(1);
  await advanceWatch(1);
  await until(() => dialog() !== null, "leave guard asks once");
  expect(text(dialog())).toContain("Discard your changes?");
  // Stay keeps the edit on Version 1.
  press(dialogButton("Stay"));
  await until(() => dialog() === null, "dialog closed");
  expect(field("Note").value).toBe("My own note");
  expect(location.hash).toContain("version=1");

  // Try again and Discard -> loads Version 2's proposed values.
  clickLink(previewLink(2));
  await advanceWatch(1);
  await advanceWatch(1);
  await until(() => dialog() !== null, "leave guard asks again");
  press(dialogButton("Discard"));
  await advanceWatch(1);
  await advanceWatch(1);
  await until(() => text(proposalBanner()).includes("version 2"), "switched to version 2 after Discard");
  expect(field("Speed limit").value).toBe("30");
  expect(field("Note").value).toBe("");
});

test("a secret changed since the previewed version stays empty and is named in the proposal banner", async () => {
  fakeClock(NOON);
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "form and history drew");

  // Direct save changes Speed limit AND Gate code (creates Version 2 with gate: true).
  type("Speed limit", "30");
  type("Gate code", "secret-42");
  press(formButton("Save"));
  await until(() => field("Speed limit").value === "30" && field("Gate code").value === "", "direct save landed");

  clickLink(previewLink(1));
  await until(() => proposalBanner() !== null, "proposal banner drew");
  expect(field("Speed limit").value).toBe("25");
  expect(field("Gate code").value, "secret is never proposed").toBe("");
  expect(text(proposalBanner())).toContain("Gate code differed in this version and stays as it is.");
});

test("a watch read that lands meanwhile treats a proposed value as an edit", async () => {
  fakeClock(NOON);
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "form and history drew");
  // Save Note = "Before inspection" and Night shifts = false (already false) as Version 2.
  await saveValues({ Note: "Before inspection", "Speed limit": "30" });

  // Preview Version 1 (Note: "" proposed over "Before inspection", Speed limit: "25" proposed over "30").
  clickLink(previewLink(1));
  await until(() => proposalBanner() !== null, "proposal banner drew");
  expect(field("Note").value).toBe("");
  expect(field("Speed limit").value).toBe("25");
  expect(marks()).toEqual(["was Before inspection → is nothing", "was 30 → is 25"]);

  // Reader also tweaks Speed limit from proposed 25 to 28.
  type("Speed limit", "28");

  // Advance to 12:41: inspection changes Note on the source to "Under inspection" and Night shifts to true!
  await advanceWatch(41 * 60_000);
  // Note held a proposed edit ("") whose source value moved from "Before inspection" -> "Under inspection":
  // kept as "", and marked with Now Under inspection on the source!
  expect(field("Note").value, "proposed Note is not overwritten by watch read").toBe("");
  expect(marks()[0]).toBe("Now Under inspection on the source · was Under inspection → is nothing");
  // Reader's tweak to Speed limit (28) is not overwritten back to proposed 25 by the watch read!
  expect(field("Speed limit").value).toBe("28");
  // Night shifts was not proposed or edited, so it takes the watch read's live value (true).
  expect(field<HTMLInputElement>("Night shifts").checked).toBe(true);
});
