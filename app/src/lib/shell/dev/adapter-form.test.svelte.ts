/**
 * A form on the adapter page over the fake (spec #2870, #2872): a lane's *Settings* tab draws its settings as a form
 * block, each kind as it asks, a read-only field that can't be edited and a hint beside its field; a changed field is
 * marked *was → is* until it is edited back or *Reset*; a number that doesn't parse holds *Save* off with the reason;
 * *Save* queues one write of the changed values and their values as read, echoed *queued* then *sent*, and once it lands the marks are gone; and
 * over a draw from the mirror the fields are read-only and *Save* is off. Under the watch (#2873) a read lands field by
 * field, keeping an edit and naming the source's change beside it, and leaving with unsaved input asks first.
 */
import { flushSync } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";

import { FROM_SYNC } from "../../tf/adapter-page/from-sync";
import { arrivalAt } from "../../tf/opener";
import { startWalk } from "../../tf/adapter-page/walk.svelte";
import { advanceWatch, dialog, dialogButton, fakeClock, key, NOON, openPage, PAGE, press, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();
// The fake puts each lane under inspection from minute 40 to 45 of every hour (`lane-settings.ts`, `INSPECTION`), so a
// test on the real clock would read the inspected settings in that window. Every test's date is noon, its timers real;
// one that needs the watch calls `fakeClock`.
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: NOON });
});

/** The reefer lane's *Settings* tab. */
const SETTINGS = `${YARD}?scope=reefer&tab=settings`;

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The control of the field labelled `label`. */
function field<T extends HTMLElement = HTMLInputElement>(label: string): T {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  const control = found === undefined ? null : form()?.querySelector<T>(`#${CSS.escape(found.htmlFor)}`);
  if (!control) throw new Error(`no field "${label}" in the form: ${text(form())}`);
  return control;
}

/** What stands beside field `label`: its control's box, with its hint. */
const beside = (label: string): string => text(field(label).parentElement);

/** The marks drawn, each *was → is*, in the form's order, without what changed on the source that heads one. */
const marks = (): string[] => [...(form()?.querySelectorAll(".tf-bform-mark") ?? [])].map((mark) => text(mark).replace(/^Now .* on the source · /, ""));

/** What the form says is wrong with a field, under it. */
const problems = (): string[] => [...(form()?.querySelectorAll(".tf-bform-bad") ?? [])].map(text);

const formButton = (words: string): HTMLButtonElement => {
  const found = [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}" in the form`);
  return found;
};

/** Why *Save* is off, in the form's foot; `""` while it is on. */
const why = (): string => text(form()?.querySelector(".tf-bform-foot .tf-dwhy"));
/** The echo of the form's write, in its foot. */
const echo = (): string => text(form()?.querySelector(".tf-bform-foot .tf-queued-mark"));

/** Types `value` into a text field, as a reader does, in one go: it has the focus, as a field typed in has. */
function type(label: string, value: string): void {
  const input = field<HTMLInputElement | HTMLTextAreaElement>(label);
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

/** Picks `value` in a choice, as a reader does: it keeps the focus, and fires `input` then `change`, as a select does. */
function pick(label: string, value: string): void {
  const select = field<HTMLSelectElement>(label);
  select.focus();
  select.value = value;
  select.dispatchEvent(new Event("input", { bubbles: true }));
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

async function openSettings(change?: Parameters<typeof openPage>[1]): Promise<void> {
  await openPage(SETTINGS, change);
  await until(() => form() !== null, "the lane's form never drew");
}

test("each kind draws as the source holds it, a read-only field can't be edited, and a hint stands beside its field", async () => {
  await openSettings();
  expect(text(form()?.querySelector("h3"))).toBe("Lane settings");
  expect([...form()!.querySelectorAll("label")].map(text)).toEqual(["Key", "Name", "Note", "Speed limit", "Mode", "Night shifts", "Gate code"]);
  expect(field("Key").value).toBe("lane-reefer");
  expect(field("Key").readOnly, "the key is read-only").toBe(true);
  expect(field("Name").value).toBe("Reefer lane");
  expect(field("Note").tagName, "a long text is a text area").toBe("TEXTAREA");
  expect(field("Speed limit").value).toBe("25");
  expect(beside("Speed limit"), "its hint beside it").toBe("km/h");
  const mode = field<HTMLSelectElement>("Mode");
  expect([...mode.options].map(text)).toEqual(["Steady", "Rush hours", "Quiet"]);
  expect(mode.value).toBe("steady");
  expect(field("Night shifts").type).toBe("checkbox");
  expect(field("Night shifts").checked).toBe(false);
  expect(text(form()), "a description under its field").toContain("Shown to whoever works the lane.");

  type("Key", "lane-other");
  expect(marks(), "a read-only field takes no edit").toEqual([]);
});

test("a changed field is marked was → is, one edited back loses its mark, and Reset puts every field back", async () => {
  await openSettings();
  expect(formButton("Save").getAttribute("aria-disabled"), "nothing changed yet").toBe("true");
  expect(why()).toBe("Change a field to save.");

  type("Speed limit", "30");
  pick("Mode", "rush");
  press(field("Night shifts"));
  type("Note", "Mind the reefer plugs.");
  expect(marks()).toEqual(["was nothing → is Mind the reefer plugs.", "was 25 → is 30", "was Steady → is Rush hours", "was off → is on"]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBeNull();
  expect(why()).toBe("");

  type("Speed limit", "25");
  expect(marks(), "edited back, the speed limit loses its mark").toEqual(["was nothing → is Mind the reefer plugs.", "was Steady → is Rush hours", "was off → is on"]);

  press(formButton("Reset"));
  expect(marks()).toEqual([]);
  expect([field("Speed limit").value, field<HTMLSelectElement>("Mode").value, String(field("Night shifts").checked), field("Note").value]).toEqual(["25", "steady", "false", ""]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");
});

/** How many values the form's foot says changed; `""` while it says none. */
const count = (): string => text(form()?.querySelector(".tf-bform-foot .tf-bform-count"));

test("each mark stands on its field's own row, so marking moves nothing, and the foot counts the values changed", async () => {
  await openSettings();
  const drawn = lines();
  expect(count(), "nothing changed yet").toBe("");

  type("Speed limit", "35");
  pick("Mode", "rush");
  expect(lines(), "no mark takes a line of its own").toBe(drawn);
  expect(text(field("Speed limit").parentElement), "the mark stands beside the field, after its unit").toBe("km/h was 25 → is 35");
  expect(text(field("Mode").parentElement?.querySelector(".tf-bform-mark"))).toBe("was Steady → is Rush hours");
  expect(count()).toBe("2 values changed. Nothing is sent until you save.");

  type("Speed limit", "25");
  expect(count(), "edited back, it is no longer counted").toBe("1 value changed. Nothing is sent until you save.");
  press(formButton("Reset"));
  expect(count()).toBe("");
  expect(lines()).toBe(drawn);
});

test("a number that doesn't parse says so under its field and holds Save off with that reason", async () => {
  await openSettings();
  const drawn = lines();
  type("Speed limit", "fast");
  expect(problems()).toEqual(["Not a number."]);
  expect(lines(), "it says so on the field's own row").toBe(drawn);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");
  expect(why()).toBe("Speed limit is not a number.");
  press(formButton("Save"));
  expect(writes, "a press queues nothing").toEqual([]);

  type("Speed limit", "32.5");
  expect(problems()).toEqual([]);
  expect(why()).toBe("");
});

test("Save queues one write of the changed values, echoed queued then sent, and once it lands the marks are gone", async () => {
  fakeClock();
  await openSettings();
  type("Speed limit", "30");
  pick("Mode", "rush");
  // The reader leaves the field for *Save*, as a press does.
  formButton("Save").focus();
  press(formButton("Save"));
  await advanceWatch(0);
  // Each changed value beside its value as read (#2935), so the adapter can refuse where one moved on the source since.
  expect(writes).toEqual([
    { SourceAction: { entity: "a-yard:lane-reefer", id: "save_lane_settings", fields: { speed: "30", mode: "rush", "knobas:read": '{"speed":"25","mode":"steady"}', "knobas:labels": '{"speed":"Speed limit","mode":"Mode"}' } } },
  ]);
  expect(echo()).toBe("Save queued");

  await advanceWatch(700);
  expect(echo()).toBe("Save sent");
  await advanceWatch(2_100);
  expect(echo(), "a read asked after it was sent shows the values themselves").toBe("");
  expect(marks(), "the values read are the ones typed").toEqual([]);
  expect([field("Speed limit").value, field<HTMLSelectElement>("Mode").value]).toEqual(["30", "rush"]);
  expect(formButton("Save").getAttribute("aria-disabled")).toBe("true");
});

test("over a draw from the mirror the fields are read-only and Save is off until the source answers", async () => {
  // The source never answers: what the page draws is the mirror's.
  await openSettings((handlers) => ({ ...handlers, page_view: () => new Promise(() => {}) }));
  for (const label of ["Name", "Note", "Speed limit"]) expect(field<HTMLInputElement>(label).readOnly, label).toBe(true);
  expect(field<HTMLSelectElement>("Mode").disabled).toBe(true);
  expect(field("Night shifts").disabled).toBe(true);
  type("Speed limit", "30");
  expect(marks()).toEqual([]);
  const save = formButton("Save");
  expect(save.getAttribute("aria-disabled")).toBe("true");
  expect(save.title).toBe(FROM_SYNC);
  expect(why()).toBe(FROM_SYNC);
  press(save);
  expect(writes, "a press queues nothing").toEqual([]);
});

/** What the form says changed on the source under the reader's edits, beside their fields, in the form's order. */
const sourceChanges = (): string[] => [...(form()?.querySelectorAll(".tf-bform-now") ?? [])].map(text);
/** How many lines the form's grid draws: naming a change on the source adds none. */
const lines = (): number => form()?.querySelector(".tf-bform-grid")?.children.length ?? 0;

/** Noon and 39½ minutes: half a minute before the lanes' inspection (`lane-settings.ts`, `INSPECTION`) changes their settings. */
const BEFORE_INSPECTION = NOON + 39.5 * 60_000;

test("under the watch an edited field keeps its input and names the source's change, and an untouched field takes the new value", async () => {
  fakeClock(BEFORE_INSPECTION);
  await openSettings();
  type("Note", "Mind the reefer plugs.");
  expect(document.activeElement, "the reader is still in the field").toBe(field("Note"));
  expect(field("Night shifts").checked).toBe(false);
  expect(sourceChanges()).toEqual([]);
  const drawn = lines();

  // The next read, a minute on, lands inside the inspection: the source's note and night shifts changed.
  await advanceWatch(60_000);
  expect(field("Note").value, "the edit stays as typed").toBe("Mind the reefer plugs.");
  expect(document.activeElement, "and the reader stays in it").toBe(field("Note"));
  expect(sourceChanges()).toEqual(["Now Under inspection on the source"]);
  expect(lines(), "it stands in the mark's own line: nothing moves").toBe(drawn);
  expect(marks(), "its was is the source's new value").toEqual(["was Under inspection → is Mind the reefer plugs."]);
  expect(field("Night shifts").checked, "the untouched field takes the new value").toBe(true);

  // The inspection ends: the source holds again what the edit began from, and the field no longer says it changed.
  await advanceWatch(6 * 60_000);
  expect(field("Note").value).toBe("Mind the reefer plugs.");
  expect(sourceChanges()).toEqual([]);
  expect(marks()).toEqual(["was nothing → is Mind the reefer plugs."]);
  expect(field("Night shifts").checked).toBe(false);
});

test("a read lands under a choice that holds the focus: the pick stays and an untouched field takes the new value (#2913)", async () => {
  fakeClock(BEFORE_INSPECTION);
  await openSettings();
  pick("Mode", "rush");
  expect(document.activeElement, "the reader is still on the choice").toBe(field("Mode"));
  expect(field("Night shifts").checked).toBe(false);

  // The next read, a minute on, lands inside the inspection: the source's note and night shifts changed.
  await advanceWatch(60_000);
  expect(field<HTMLSelectElement>("Mode").value, "the pick stays").toBe("rush");
  expect(document.activeElement, "and the reader stays on it").toBe(field("Mode"));
  expect(marks()).toEqual(["was Steady → is Rush hours"]);
  expect(field("Night shifts").checked, "the untouched field takes the new value").toBe(true);
  expect(field("Note").value).toBe("Under inspection");
});

test("Save pressed with the focus left on a choice, as a click does in WebKit: once it lands the marks are gone (#2913)", async () => {
  fakeClock();
  await openSettings();
  type("Speed limit", "30");
  pick("Mode", "rush");
  press(formButton("Save"));
  expect(document.activeElement, "the focus stays on the choice").toBe(field("Mode"));
  await advanceWatch(0);
  expect(echo()).toBe("Save queued");

  await advanceWatch(2_800);
  expect(echo(), "a read asked after it was sent shows the values themselves").toBe("");
  expect(marks()).toEqual([]);
  expect([field("Speed limit").value, field<HTMLSelectElement>("Mode").value]).toEqual(["30", "rush"]);
  expect(text(shown()?.querySelector(".tf-bside-panel")), "the history beside the form lands too").toContain("Version 2");
});

/** The lane's head tab called `name`: a link to the same address with one key changed. */
function headTab(name: string): HTMLAnchorElement {
  const found = [...(shown()?.querySelectorAll<HTMLAnchorElement>(".tf-tabs a") ?? [])].find((a) => text(a) === name);
  if (!found) throw new Error(`no tab "${name}"`);
  return found;
}

/** The question asked before the address changes, with its buttons; `null` while none is asked. */
const asked = (): string | null => {
  const open = dialog();
  return open === null ? null : `${text(open.querySelector("h2"))} [${[...open.querySelectorAll("button")].map(text).filter(Boolean).join(", ")}]`;
};
const ASKED = "Discard your changes? [Stay, Discard]";

/** The reefer lane opened at its own address, then its *Settings* tab pressed, so Back leads off the form. */
async function openSettingsFromLane(): Promise<void> {
  await openPage(`${YARD}?scope=reefer`);
  await until(() => [...(shown()?.querySelectorAll(".tf-tabs a") ?? [])].some((a) => text(a) === "Settings"), "the lane's tabs never drew");
  press(headTab("Settings"));
  await until(() => form() !== null, "the lane's form never drew");
}

test("Back asks to discard a form's unsaved input: Stay keeps the form as it was, Discard goes back", async () => {
  await openSettingsFromLane();
  type("Speed limit", "30");
  field("Speed limit").blur();

  key("[", { metaKey: true });
  await until(() => asked() !== null, "Back asked nothing");
  expect(asked()).toBe(ASKED);
  expect(location.hash, "the address stands while it asks").toBe(SETTINGS);
  press(dialogButton("Stay"));
  expect(asked()).toBeNull();
  expect(location.hash).toBe(SETTINGS);
  expect(field("Speed limit").value, "the input as it was").toBe("30");
  expect(marks()).toEqual(["was 25 → is 30"]);

  key("[", { metaKey: true });
  await until(() => asked() !== null, "Back asked nothing the second time");
  press(dialogButton("Discard"));
  await until(() => location.hash === `${YARD}?scope=reefer` && form() === null, "Discard never went back");

  // Forward again: the form shows the source's values, nothing of the edit kept.
  key("]", { metaKey: true });
  await until(() => form() !== null, "the form never drew again");
  expect(asked()).toBeNull();
  expect(field("Speed limit").value).toBe("25");
  expect(marks()).toEqual([]);
});

test("a tab press asks while a field holds unsaved input, and Discard goes to the tab", async () => {
  await openSettings();
  pick("Mode", "rush");

  press(headTab("Transfers"));
  await until(() => asked() !== null, "the tab asked nothing");
  expect(asked()).toBe(ASKED);
  press(dialogButton("Stay"));
  expect(location.hash).toBe(SETTINGS);
  expect(field<HTMLSelectElement>("Mode").value).toBe("rush");

  press(headTab("Transfers"));
  await until(() => asked() !== null, "the tab asked nothing the second time");
  press(dialogButton("Discard"));
  await until(() => form() === null && headTab("Transfers").getAttribute("aria-current") === "page", "Discard never went to the tab");

  press(headTab("Settings"));
  await until(() => form() !== null, "the form never drew again");
  expect(asked(), "nothing to discard: the form went with its input").toBeNull();
  expect(field<HTMLSelectElement>("Mode").value).toBe("steady");
});

test("J and K ask while a field holds unsaved input: Stay stays, Discard steps on", async () => {
  await openSettings();
  // The lane was opened from a list with a transfer on either side of it: `J` and `K` step there.
  const rows = [{ key: "prev", path: "transfer/prev" }, { key: "reefer", path: "" }, { key: "next", path: "transfer/next" }];
  startWalk({ section: PAGE.slice(2), source: "a-yard", list: YARD, name: "Yard", rows, at: 1 }, SETTINGS);
  press(field("Night shifts"));
  field("Night shifts").blur();

  key("j");
  await until(() => asked() !== null, "J asked nothing");
  expect(asked()).toBe(ASKED);
  press(dialogButton("Stay"));
  expect(location.hash).toBe(SETTINGS);
  expect(field("Night shifts").checked).toBe(true);

  key("k");
  await until(() => asked() !== null, "K asked nothing");
  press(dialogButton("Discard"));
  await until(() => location.hash.includes("transfer%2Fprev") || location.hash.includes("transfer/prev"), `K never stepped on: ${location.hash}`);
  expect(asked()).toBeNull();
});

test("after Stay turns Esc back, the next move is no return", async () => {
  await openSettingsFromLane();
  type("Speed limit", "30");
  field("Speed limit").blur();

  key("Escape");
  await until(() => asked() !== null, "Esc asked nothing");
  press(dialogButton("Stay"));
  expect(location.hash).toBe(SETTINGS);

  press(formButton("Reset"));
  press(headTab("Transfers"));
  await until(() => form() === null && headTab("Transfers").getAttribute("aria-current") === "page", "the tab never opened");
  expect(asked()).toBeNull();
  expect(arrivalAt(location.hash)?.returning, "the tab press is a press, not Esc's step back").toBe(false);
});

test("nothing asks when no field holds unsaved input", async () => {
  await openSettings();
  type("Speed limit", "30");
  type("Speed limit", "25");
  field("Speed limit").blur();

  press(headTab("Transfers"));
  await until(() => form() === null && headTab("Transfers").getAttribute("aria-current") === "page", "the tab never opened");
  expect(asked()).toBeNull();
});

/** A browser storage that keeps what is set in it, for the test to look in. */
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

test("no browser storage holds what is typed in a form, while it is typed or after it is discarded", async () => {
  const local = keptStorage();
  const session = keptStorage();
  const sessionWas = Object.getOwnPropertyDescriptor(window, "sessionStorage");
  Object.defineProperty(window, "localStorage", { value: local, configurable: true, writable: true });
  Object.defineProperty(window, "sessionStorage", { value: session, configurable: true, writable: true });
  try {
    await openSettings();
    type("Name", "Cold-chain lane");
    type("Note", "Mind the reefer plugs.");
    type("Speed limit", "33");
    const typed = ["Cold-chain lane", "Mind the reefer plugs.", "33"];
    const held = () => [...local.all(), ...session.all()].filter((entry) => typed.some((words) => entry.includes(words)));
    expect(held()).toEqual([]);

    field("Speed limit").blur();
    press(headTab("Transfers"));
    await until(() => asked() !== null, "the tab asked nothing");
    press(dialogButton("Discard"));
    await until(() => form() === null, "Discard never went to the tab");
    expect(held()).toEqual([]);
  } finally {
    if (sessionWas !== undefined) Object.defineProperty(window, "sessionStorage", sessionWas);
  }
});

/** The top bar's nav entry called `name`. */
function navEntry(name: string): HTMLAnchorElement {
  const found = [...document.querySelectorAll<HTMLAnchorElement>(".tf-nav a")].find((a) => a.firstChild?.textContent?.trim() === name);
  if (!found) throw new Error(`no nav entry "${name}"`);
  return found;
}

test("leaving for another section asks, and after Discard the page kept for the way back holds the source's values", async () => {
  await openSettings();
  type("Speed limit", "30");
  field("Speed limit").blur();

  press(navEntry("Inbox"));
  await until(() => asked() !== null, "the nav entry asked nothing");
  press(dialogButton("Discard"));
  await until(() => location.hash.startsWith("#/inbox"), "Discard never went to the Inbox");

  // The nav entry goes back to the page as it was left, its address and its form with it.
  press(navEntry("Survey desk"));
  await until(() => location.hash === SETTINGS && form() !== null, "the page never came back");
  expect(asked()).toBeNull();
  expect(field("Speed limit").value, "nothing of the edit kept").toBe("25");
  expect(marks()).toEqual([]);
});
