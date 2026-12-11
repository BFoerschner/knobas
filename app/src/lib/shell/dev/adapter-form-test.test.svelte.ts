/**
 * A form's *Test* over the fake (spec #2870, #2874): a lane's *Settings* tab sends its *Test* directly, with every
 * field as read and as edited, and queues nothing; its answer stands beside the form in its tone, a refusal says the
 * fixture's reason, and an edit clears it. With the source silent, *Test* fails at once, saying why, and sends nothing.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { DirectAction } from "../../ipc/entity";
import { key, openPage, press, shown, text, until, usePageHarness, writes, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The reefer lane's *Settings* tab. */
const SETTINGS = `${YARD}?scope=reefer&tab=settings`;

const form = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-bform") ?? null;

/** The control of the field labelled `label`. */
function field(label: string): HTMLInputElement {
  const found = [...(form()?.querySelectorAll("label") ?? [])].find((one) => text(one) === label);
  const control = found === undefined ? null : form()?.querySelector<HTMLInputElement>(`#${CSS.escape(found.htmlFor)}`);
  if (!control) throw new Error(`no field "${label}" in the form: ${text(form())}`);
  return control;
}

const formButton = (words: string): HTMLButtonElement => {
  const found = [...(form()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === words);
  if (!found) throw new Error(`no button "${words}" in the form: ${text(form())}`);
  return found;
};

/** What *Test* answered, beside the buttons, and its tone; `null` for nothing said. */
function said(): { text: string; tone: string } | null {
  const line = form()?.querySelector(".tf-bform-acts .tf-bform-said");
  if (!line) return null;
  const tone = [...line.classList].find((one) => /^tf-(ok|warn|err|info|muted)$/.test(one)) ?? "";
  return { text: text(line), tone: tone.replace(/^tf-/, "") };
}

/** Types `value` into a text field, as a reader does, then leaves it, as the reader does to press *Test*. */
function type(label: string, value: string): void {
  const input = field(label);
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.blur();
  flushSync();
}

/** Every action sent directly since the page opened. */
const sent: DirectAction[] = [];

/** `handlers` with every `direct_action` written to {@link sent}, and `page_view` failing while `down()` says so. */
const watching =
  (down: () => boolean = () => false) =>
  (handlers: Handlers): Handlers => ({
    ...handlers,
    direct_action: (args) => {
      sent.push(args["action"] as DirectAction);
      return handlers["direct_action"]!(args);
    },
    page_view: (args) => {
      if (down()) throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
      return handlers["page_view"]!(args);
    },
  });

async function openSettings(down?: () => boolean): Promise<void> {
  sent.length = 0;
  await openPage(SETTINGS, watching(down));
  await until(() => form() !== null, "the lane's form never drew");
}

test("Test is sent directly with every field, its answer stands in its tone, a refusal says why, and an edit clears it", async () => {
  await openSettings();
  expect(formButton("Test").getAttribute("aria-disabled"), "Test needs no change").toBeNull();
  press(formButton("Test"));
  expect(said(), "while it is out").toEqual({ text: "Testing…", tone: "muted" });
  await until(() => said()?.text !== "Testing…", "Test never answered");
  expect(said()).toEqual({ text: "The yard would take these settings.", tone: "ok" });
  expect(sent).toHaveLength(1);
  expect(sent[0]!.id).toBe("test_lane_settings");
  expect(sent[0]!.entity).toBe("a-yard:lane-reefer");
  expect(sent[0]!.fields.map((one) => one.id)).toEqual(["key", "name", "note", "speed", "mode", "night"]);

  type("Speed limit", "45");
  expect(said(), "a field changed: what Test said is gone").toBeNull();
  press(formButton("Test"));
  await until(() => said()?.text !== "Testing…" && said() !== null, "Test never answered");
  expect(said()).toEqual({ text: "The test failed: Reefer lane can't be set faster than 40 km/h: 45 km/h is over it", tone: "err" });
  expect(sent[1]!.fields.find((one) => one.id === "speed")).toEqual({ kind: "plain", id: "speed", read: "25", edited: "45" });

  type("Speed limit", "30");
  expect(said()).toBeNull();
  expect(writes, "Test queues nothing").toEqual([]);
  expect(field("Speed limit").value, "the edit stands").toBe("30");
});

test("a number that doesn't parse holds Test off with its reason and sends nothing", async () => {
  await openSettings();
  type("Speed limit", "fast");
  expect(formButton("Test").getAttribute("aria-disabled")).toBe("true");
  expect(formButton("Test").title).toBe("Speed limit is not a number.");
  press(formButton("Test"));
  expect(sent).toEqual([]);
  expect(said()).toBeNull();
});

test("with the source silent, Test fails at once, says why, and sends nothing", async () => {
  let down = false;
  await openSettings(() => down);
  down = true;
  key("r");
  await until(() => text(shown()?.querySelector(".tf-heldnote")).includes("did not answer"), "the read never failed");
  press(formButton("Test"));
  await until(() => said() !== null && said()?.text !== "Testing…", "Test said nothing");
  expect(said()).toEqual({ text: "Harbour yard did not answer, so nothing was tested: the yard did not answer within 30 s", tone: "err" });
  expect(sent, "nothing sent").toEqual([]);
});
