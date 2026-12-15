/**
 * A form's history over the fake (spec #2870, #2876): beside a lane's *Settings* form the fixture draws the lane's
 * versions as a table in a side panel, newest first, the newest marked current and offering no *Revert…*; *Revert…* on
 * an earlier version asks in the fixture's sentence, queues and echoes on its row, and once it lands the form and the
 * history read again, the form holding that version's values as a new version.
 */
import { expect, test } from "vitest";

import { actions, advanceWatch, cells, dialog, dialogButton, drawnRows, fakeClock, lines, NOON, openPage, press, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** The reefer lane's *Settings* tab. */
const SETTINGS = `${YARD}?scope=reefer&tab=settings`;

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;
/** The folded history under the form (#3003). */
const historyFold = (): HTMLDetailsElement | null => shown()?.querySelector<HTMLDetailsElement>("details.tf-collapse.tf-bside-fold") ?? null;
/** The history panel inside the fold. */
const panel = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bside-panel") ?? null;

/** Each version as drawn, newest first: its key's lines, what changed, its row's buttons. */
const versions = (): string[][] =>
  drawnRows()
    .filter((row) => panel()?.contains(row))
    .map((row) => {
      const [key, , changed] = cells(row);
      return [...lines(key), text(changed), [...row.querySelectorAll("button")].map(text).join(" ")];
    });

/** The row of version `n`. */
const version = (n: number): HTMLElement => {
  const found = drawnRows().find((row) => lines(cells(row)[0])[0] === `Version ${n}`);
  if (!found) throw new Error(`no row of version ${n}: ${JSON.stringify(versions())}`);
  return found;
};

const fieldValue = (label: string): string => {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  return form()?.querySelector<HTMLInputElement>(`#${CSS.escape(found?.htmlFor ?? "")}`)?.value ?? "";
};

const formButton = (words: string): HTMLButtonElement => {
  const found = [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}" in the form`);
  return found;
};

/** Saves a speed limit of `speed` through the form, and lets the save land and the tab read again. */
async function saveSpeed(speed: string): Promise<void> {
  const input = [...form()!.querySelectorAll("label")].find((one) => text(one) === "Speed limit")!;
  const control = form()!.querySelector<HTMLInputElement>(`#${CSS.escape(input.htmlFor)}`)!;
  control.focus();
  control.value = speed;
  control.dispatchEvent(new Event("input", { bubbles: true }));
  formButton("Save").focus();
  press(formButton("Save"));
  await advanceWatch(0);
  await advanceWatch(2_800);
}

test("under the form, the lane's versions fold with their count, stand newest first, and the newest is marked current and offers no Revert…", async () => {
  fakeClock();
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "the lane's form and its history never drew");
  expect(panel()?.contains(form()), "the history is apart from the form, not around it").toBe(false);
  const fold = historyFold();
  expect(fold, "the history sits in a fold under the form").not.toBeNull();
  expect(fold!.open, "folded by default").toBe(false);
  expect(text(fold!.querySelector("summary"))).toBe("History 1");
  expect(form()!.compareDocumentPosition(fold!) & Node.DOCUMENT_POSITION_FOLLOWING, "the history stands under the form").toBeTruthy();
  press(fold!.querySelector<HTMLElement>("summary")!);
  expect(fold!.open, "one press opens the history").toBe(true);
  expect(versions(), "before any save, the first settings alone").toEqual([["Version 1", "current", "First settings", ""]]);

  await saveSpeed("30");
  expect(text(historyFold()?.querySelector("summary"))).toBe("History 2");
  expect(versions()).toEqual([
    ["Version 2", "current", "Speed limit 30", ""],
    ["Version 1", "First settings", "Revert"],
  ]);
});

test("Revert… on an earlier version asks in the fixture's sentence, queues and echoes, and once it lands the form holds that version's values", async () => {
  fakeClock();
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "the lane's form and its history never drew");
  await saveSpeed("30");
  writes.length = 0;

  press([...version(1).querySelectorAll("button")].find((one) => text(one) === "Revert")!);
  expect(text(dialog())).toContain("Revert Reefer lane to version 1? Its settings are set as they were then and kept as version 3. Version 2 stays in the history.");
  expect(writes, "nothing queued before the reader confirms").toEqual([]);
  press(dialogButton("Revert"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: "a-yard:lane-reefer", id: "revert_lane_settings", fields: { version: "1" } } }]);
  expect(text(actions(version(1))), "the echo stands on the row it was pressed on").toBe("Revert queued");
  expect(dialog(), "asked once").toBeNull();

  await advanceWatch(2_800);
  expect(fieldValue("Speed limit"), "the form read again").toBe("25");
  expect(versions()).toEqual([
    ["Version 3", "current, back to version 1", "Speed limit 25", ""],
    ["Version 2", "Speed limit 30", "Revert"],
    ["Version 1", "First settings", "Revert"],
  ]);
});

test("an inspection under way is no version, and a revert that lands during it is drawn as reverted, not inspected", async () => {
  fakeClock(NOON);
  await openPage(SETTINGS);
  await until(() => form() !== null && panel() !== null, "the lane's form and its history never drew");
  await saveSpeed("30");

  // 12:41: the lane is under inspection (#2873), drawn on the form only.
  await advanceWatch(41 * 60_000);
  expect(fieldValue("Note")).toBe("Under inspection");
  expect(versions().map(([key]) => key), "the inspection is no version").toEqual(["Version 2", "Version 1"]);

  press([...version(1).querySelectorAll("button")].find((one) => text(one) === "Revert")!);
  press(dialogButton("Revert"));
  await advanceWatch(0);
  await advanceWatch(2_800);
  expect(fieldValue("Speed limit")).toBe("25");
  expect(fieldValue("Note"), "the revert landed since the inspection began: it draws over it no more").toBe("");
  expect(versions().map(([key]) => key)).toEqual(["Version 3", "Version 2", "Version 1"]);
});
