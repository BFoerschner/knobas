/**
 * A form's secret field over the fake (spec #2870, #2875): a lane's gate code says *set* or *not set*, is empty, shows
 * what was typed on *Show*, is marked *changed* with neither value, and left empty is unchanged. A *Save* that changes it
 * is sent directly, never queued: *Saving…* while it is out, the input kept as typed; done, the code is dropped and the
 * view read again; a refusal keeps the input with the fixture's reason; no answer says it may have been stored. Either
 * reads the view again too, so a save refused because the lane moved can be sent again at once. With the
 * source silent it fails at once and keeps the input; held behind the source's four reads in flight, it is dropped by
 * *Discard* and checks the silence again when its turn comes. Under a watch read, a typed code says *Changed on the source*
 * where whether one is set changed.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction } from "../../ipc/entity";
import type { DirectReply } from "../../ipc/sources";
import { heldInFlight, IN_FLIGHT_MOST, unanswered } from "../../tf/adapter-page/watch.svelte";
import { dialog, dialogButton, key, openPage, press, reads, shown, text, until, usePageHarness, writes, YARD, type Handlers } from "./page-harness";

usePageHarness();

const settingsOf = (lane: string): string => `${YARD}?scope=${lane}&tab=settings`;

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The control of the field labelled `label`. */
function field(label: string): HTMLInputElement {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  const control = found === undefined ? null : form()?.querySelector<HTMLInputElement>(`#${CSS.escape(found.htmlFor)}`);
  if (!control) throw new Error(`no field "${label}" in the form: ${text(form())}`);
  return control;
}

const gate = (): HTMLInputElement => field("Gate code");

/** What the gate code says beside it: *set* or *not set*. */
const gateWord = (): string => text(gate().parentElement?.querySelector(".tf-bform-hint"));

/** The button `words` the form offers, `null` where it offers none: one kept hidden for its room is not offered. */
const formButton = (words: string): HTMLButtonElement | null =>
  [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words && !one.classList.contains("tf-bform-unshown")) ?? null;

function button(words: string): HTMLButtonElement {
  const found = formButton(words);
  if (!found) throw new Error(`no button "${words}" in the form: ${text(form())}`);
  return found;
}

/** Every mark the form draws, in order. */
const marks = (): string[] => [...(form()?.querySelectorAll(".tf-bform-mark") ?? [])].map(text);

/** What the form says beside its buttons, and its tone; `null` for nothing said. */
function said(): { text: string; tone: string } | null {
  const line = form()?.querySelector(".tf-bform-foot .tf-bform-said");
  if (!line) return null;
  const tone = [...line.classList].find((one) => /^tf-(ok|warn|err|info|muted)$/.test(one)) ?? "";
  return { text: text(line), tone: tone.replace(/^tf-/, "") };
}

/** Types `value` into a field, as a reader does, then leaves it, as the reader does to press a button. */
function type(input: HTMLInputElement, value: string): void {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.blur();
  flushSync();
}

/** Every action sent directly since the page opened. */
const sent: DirectAction[] = [];

/** How the page's source answers a direct action now: the fake's own answer, unless a test holds it or answers for it. */
let answer: ((action: DirectAction, fake: () => unknown) => unknown) | null = null;

/** `view` with every form's field `id` read as `kind`, as the source answers once someone else changed it. */
function withField(view: unknown, id: string, kind: unknown): unknown {
  if (Array.isArray(view)) return view.map((one) => withField(one, id, kind));
  if (view === null || typeof view !== "object") return view;
  const one = Object.fromEntries(Object.entries(view).map(([name, value]) => [name, withField(value, id, kind)]));
  if (one["type"] === "form" && Array.isArray(one["fields"])) {
    one["fields"] = (one["fields"] as { id: string }[]).map((field) => (field.id === id ? { ...field, kind } : field));
  }
  return one;
}

/** `view` with every form's gate code read as `set`, as the source answers once someone else set or cleared it. */
const withGate = (view: unknown, set: boolean): unknown => withField(view, "gate", { type: "secret", set });

const watching =
  (down: () => boolean, gateSet: () => boolean | null) =>
  (handlers: Handlers): Handlers => ({
    ...handlers,
    direct_action: (args) => {
      const action = args["action"] as DirectAction;
      sent.push(action);
      const fake = () => handlers["direct_action"]!(args);
      return answer === null ? fake() : answer(action, fake);
    },
    page_view: (args) => {
      if (down()) throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
      const set = gateSet();
      const view = handlers["page_view"]!(args);
      return set === null ? view : Promise.resolve(view).then((one) => withGate(one, set));
    },
  });

async function openSettings(lane: string, down: () => boolean = () => false, gateSet: () => boolean | null = () => null): Promise<void> {
  sent.length = 0;
  answer = null;
  await openPage(settingsOf(lane), watching(down, gateSet));
  await until(() => form() !== null, "the lane's form never drew");
}

test("the gate code says whether one is set, is empty, shows what was typed, is marked changed with no value, and left empty is unchanged", async () => {
  await openSettings("reefer");
  expect(gateWord()).toBe("set");
  expect(gate().type).toBe("password");
  expect(gate().value, "empty until typed in").toBe("");
  expect(gate().placeholder).toBe("Unchanged. Type a new one to replace it.");
  // #2915: *set*, *Show* and the mark live in one tail group so a narrower form moves them together under a full-width box.
  const tail = gate().parentElement?.querySelector(".tf-bform-secret-tail");
  expect(tail).not.toBeNull();
  expect(tail?.querySelector(".tf-bform-hint")?.textContent).toBe("set");
  expect(tail?.querySelector("button")?.textContent).toBe("Show");
  expect(tail?.querySelector(".tf-bform-slot")).not.toBeNull();
  expect(formButton("Show"), "nothing typed to show").toBeNull();
  expect(button("Save").title).toBe("Change a field to save.");

  type(gate(), "Tide-Gauge-7");
  expect(marks()).toEqual(["changed"]);
  expect(text(form()), "neither value is drawn").not.toContain("Tide-Gauge-7");
  press(button("Show"));
  flushSync();
  expect(gate().type).toBe("text");
  expect(gate().value).toBe("Tide-Gauge-7");
  press(button("Hide"));
  flushSync();
  expect(gate().type).toBe("password");

  type(gate(), "");
  expect(marks(), "left empty: unchanged").toEqual([]);
  expect(formButton("Show")).toBeNull();
  expect(button("Save").getAttribute("aria-disabled")).toBe("true");
});

test("a lane with no gate code says not set", async () => {
  await openSettings("feeder");
  expect(gateWord()).toBe("not set");
  expect(gate().value).toBe("");
});

test("Test sends a typed code and never one that wasn't typed", async () => {
  await openSettings("reefer");
  press(button("Test"));
  await until(() => sent.length === 1, "Test never went");
  expect(sent[0]!.fields.find((one) => one.id === "gate")).toEqual({ kind: "secret", id: "gate", set: true, edited: null });
  await until(() => said()?.text !== "Testing…", "Test never answered");
  type(gate(), "Tide-Gauge-7");
  press(button("Test"));
  await until(() => sent.length === 2, "Test never went");
  expect(sent[1]!.fields.find((one) => one.id === "gate")).toEqual({ kind: "secret", id: "gate", set: true, edited: "Tide-Gauge-7" });
});

test("a Save that changes the gate code goes directly: Saving… holds every field as typed, done drops the code and reads the view again", async () => {
  await openSettings("feeder");
  let land: (() => void) | null = null;
  answer = (_, fake) => new Promise((resolve) => (land = () => resolve(fake())));
  type(field("Speed limit"), "35");
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => sent.length === 1, "Save was never sent directly");
  expect(writes, "nothing queued").toEqual([]);
  expect(sent[0]!.id).toBe("save_lane_settings");
  expect(sent[0]!.fields.find((one) => one.id === "gate")).toEqual({ kind: "secret", id: "gate", set: false, edited: "Quay-Lantern" });
  expect(sent[0]!.fields.find((one) => one.id === "speed")).toEqual({ kind: "plain", id: "speed", read: "40", edited: "35" });
  expect(said()).toEqual({ text: "Saving…", tone: "muted" });
  expect([field("Speed limit").value, gate().value], "held as typed").toEqual(["35", "Quay-Lantern"]);
  expect(gate().readOnly && field("Speed limit").readOnly, "no field changes while it is out").toBe(true);
  expect(button("Save").getAttribute("aria-disabled")).toBe("true");

  const before = reads.length;
  land!();
  await until(() => said()?.text === "Saved.", "the save never answered");
  expect(said()?.tone).toBe("ok");
  expect(gate().value, "the code goes once the source holds it").toBe("");
  await until(() => reads.length > before, "the view was never read again");
  await until(() => gateWord() === "set", "the read never said the code is set");
  await until(() => marks().length === 0, "the saved speed limit kept its mark");
  expect(field("Speed limit").value).toBe("35");
  expect(writes, "nothing queued").toEqual([]);
});

/** The top bar's nav entry called `name`. */
function navEntry(name: string): HTMLAnchorElement {
  const found = [...document.querySelectorAll<HTMLAnchorElement>(".tf-nav a")].find((a) => a.firstChild?.textContent?.trim() === name);
  if (!found) throw new Error(`no nav entry "${name}"`);
  return found;
}

test("Discard while Saving… is out drops the typed code from the page kept for the way back, and a late refusal brings none back", async () => {
  await openSettings("feeder");
  let land: (() => void) | null = null;
  answer = () => new Promise((resolve) => (land = () => resolve({ kind: "refused", reason: "the yard is closed" } satisfies DirectReply)));
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => said()?.text === "Saving…", "the save never went");

  press(navEntry("Inbox"));
  await until(() => dialog() !== null, "leaving asked nothing while the save was out");
  press(dialogButton("Discard"));
  await until(() => location.hash.startsWith("#/inbox"), "Discard never went to the Inbox");
  land!();
  await new Promise((resolve) => setTimeout(resolve, 50));

  press(navEntry("Survey desk"));
  await until(() => form() !== null, "the page never came back");
  expect(gate().value, "nothing of the typed code kept").toBe("");
  expect(marks()).toEqual([]);
});

/** Four of the yard's page reads out, each landing when its function is called: a fifth call waits for one. */
function fourOut(): { landed: (() => void)[]; out: Promise<void>[] } {
  const landed: (() => void)[] = [];
  const out = Array.from({ length: IN_FLIGHT_MOST }, () => heldInFlight("a-yard", () => new Promise<void>((resolve) => landed.push(resolve))));
  return { landed, out };
}

test("a Save held behind the yard's four reads and discarded on the way out is never sent", async () => {
  await openSettings("feeder");
  const { landed, out } = fourOut();
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => said()?.text === "Saving…", "the save never went");

  press(navEntry("Inbox"));
  await until(() => dialog() !== null, "leaving asked nothing while the save was held");
  press(dialogButton("Discard"));
  await until(() => location.hash.startsWith("#/inbox"), "Discard never went to the Inbox");
  for (const land of landed) land();
  await Promise.all(out);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(sent, "the discarded code was sent once a read landed").toEqual([]);
});

test("a Save held behind the yard's four reads checks the silence again when its turn comes, and sends nothing to a silent yard", async () => {
  await openSettings("reefer");
  const { landed, out } = fourOut();
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => said()?.text === "Saving…", "the save never went");
  unanswered.set("a-yard", "the yard did not answer within 30 s");
  landed.shift()!();
  await until(() => said()?.text !== "Saving…", "the held save never answered");
  expect(said()).toEqual({ text: "Harbour yard did not answer, so nothing was saved: the yard did not answer within 30 s", tone: "err" });
  expect(sent, "nothing sent to a silent yard").toEqual([]);
  expect(gate().value, "the input kept").toBe("Quay-Lantern");
  for (const land of landed) land();
  await Promise.all(out);
});

test("Discard while Saving… frees the form on the page kept for the way back, and the late answer says nothing", async () => {
  await openSettings("feeder");
  let land: (() => void) | null = null;
  answer = () => new Promise((resolve) => (land = () => resolve({ kind: "refused", reason: "the yard is closed" } satisfies DirectReply)));
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => sent.length === 1, "the save never went");

  press(navEntry("Inbox"));
  await until(() => dialog() !== null, "leaving asked nothing while the save was out");
  press(dialogButton("Discard"));
  await until(() => location.hash.startsWith("#/inbox"), "Discard never went to the Inbox");
  press(navEntry("Survey desk"));
  await until(() => form() !== null, "the page never came back");
  expect(said(), "nothing said of a save that was discarded").toBeNull();
  expect(gate().readOnly, "the form is held as if the save were still out").toBe(false);
  type(field("Speed limit"), "30");
  expect(marks()).toEqual(["was 40 → is 30"]);
  expect(button("Save").getAttribute("aria-disabled")).toBeNull();

  land!();
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(said(), "the late answer says nothing").toBeNull();
  expect(field("Speed limit").value, "the new edit kept").toBe("30");
});

test("a refused save keeps the input and says the fixture's reason; one with no answer says it may have been stored", async () => {
  await openSettings("reefer");
  type(field("Name"), " ");
  type(gate(), "Quay-Lantern");
  const opened = reads.length;
  press(button("Save"));
  await until(() => said() !== null && said()?.text !== "Saving…", "the save never answered");
  expect(said()).toEqual({ text: "Not saved: a lane's name can't be blank", tone: "err" });
  expect([field("Name").value, gate().value], "the input kept").toEqual([" ", "Quay-Lantern"]);
  expect(marks()).toEqual(["was Reefer lane → is", "changed"]);
  await until(() => reads.length > opened, "the view was not read again after the refusal");

  answer = () => ({ kind: "unanswered", message: "No answer from the source: it may have been stored" }) satisfies DirectReply;
  type(field("Name"), "Reefer lane north");
  const refused = reads.length;
  press(button("Save"));
  await until(() => said() !== null && said()?.text !== "Saving…", "the save never answered");
  expect(said()).toEqual({ text: "No answer from the source: it may have been stored", tone: "warn" });
  expect(gate().value, "the input kept").toBe("Quay-Lantern");
  await until(() => reads.length > refused, "the view was not read again to show whether it was stored");
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(sent, "sent once each, never again").toHaveLength(2);
  expect(writes).toEqual([]);
});

test("with the source silent, the save fails at once, says why, keeps the input and sends nothing", async () => {
  let down = false;
  await openSettings("reefer", () => down);
  down = true;
  key("r");
  await until(() => text(shown()?.querySelector(".tf-heldnote")).includes("did not answer"), "the read never failed");
  type(gate(), "Quay-Lantern");
  press(button("Save"));
  await until(() => said() !== null && said()?.text !== "Saving…", "the save said nothing");
  expect(said()).toEqual({ text: "Harbour yard did not answer, so nothing was saved: the yard did not answer within 30 s", tone: "err" });
  expect(gate().value).toBe("Quay-Lantern");
  expect(sent, "nothing sent").toEqual([]);
  expect(writes).toEqual([]);
});

test("a typed code says Changed on the source where a read finds whether one is set changed, with no value", async () => {
  let set: boolean | null = null;
  await openSettings("reefer", undefined, () => set);
  type(gate(), "Quay-Lantern");
  const before = reads.length;
  key("r");
  await until(() => reads.length > before, "the page was never read again");
  expect(text(form()?.querySelector(".tf-bform-now"))).toBe("");

  set = false;
  key("r");
  await until(() => gateWord() === "not set", "the source's change never landed");
  expect(text(form()?.querySelector(".tf-bform-now"))).toBe("Changed on the source");
  expect(marks()).toEqual(["Changed on the source · changed"]);
  expect(gate().value, "the typed code kept").toBe("Quay-Lantern");
});

test("a refused save reads the view again at once, so the next Save sends what the source holds now", async () => {
  let speed: string | null = null;
  sent.length = 0;
  answer = null;
  await openPage(settingsOf("reefer"), (handlers) => {
    const seen = watching(() => false, () => null)(handlers);
    return { ...seen, page_view: (args) => Promise.resolve(seen["page_view"]!(args)).then((view) => (speed === null ? view : withField(view, "speed", { type: "number", value: speed }))) };
  });
  await until(() => form() !== null, "the lane's form never drew");
  type(gate(), "Quay-Lantern");
  speed = "35";
  const moved = 'Speed limit changed on the yard since the form was read: it is "35" now';
  answer = () => ({ kind: "refused", reason: moved }) satisfies DirectReply;
  const before = reads.length;
  press(button("Save"));
  await until(() => said()?.text === `Not saved: ${moved}`, "the save was never refused");
  await until(() => reads.length > before, "the view was not read again after the refusal");
  await until(() => field("Speed limit").value === "35", "the read never landed in the form");
  expect(said(), "the reason stays").toEqual({ text: `Not saved: ${moved}`, tone: "err" });
  expect(gate().value, "the input kept").toBe("Quay-Lantern");

  answer = () => ({ kind: "done", line: null }) satisfies DirectReply;
  press(button("Save"));
  await until(() => sent.length === 2, "Save was never sent again");
  expect(sent[1]!.fields.find((one) => one.id === "speed")).toEqual({ kind: "plain", id: "speed", read: "35", edited: "35" });
});
