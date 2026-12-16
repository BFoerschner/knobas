/**
 * A form block's searchable `choice` field (#3018): short lists stay a `<select>`, long lists open a narrowed list on
 * focus, narrow anywhere in the label as the reader types, move with arrows, take on `Enter` or click, put back on
 * `Esc`, ignore non-option text, mark `was → is` by the options' labels, and keep both typed text and the list's place
 * when a watch read lands while the list is open.
 */
import { flushSync, mount, untrack, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { ChoiceOption, ViewAction } from "../../ipc/entity";
import type { BlockHost } from "./TfBlocks.svelte";
import type { FormBlock } from "./form";
import TfForm from "./TfForm.svelte";

function makeCredentials(count = 60): ChoiceOption[] {
  return Array.from({ length: count }, (_, i) => {
    const n = String(i + 1).padStart(2, "0");
    return {
      value: `cred-${n}`,
      label: `Credential ${n} (${i % 2 === 0 ? "SAP" : "SFTP"} prod)`,
    };
  });
}

function makeForm(options: ChoiceOption[], overrides?: { value?: string; readOnly?: boolean; extraValue?: string }): FormBlock {
  return {
    type: "form",
    title: "Landscape settings",
    fields: [
      { id: "host", label: "Host", kind: { type: "text", value: overrides?.extraValue ?? "erp.example" } },
      {
        id: "cred",
        label: "Credential",
        ...(overrides?.readOnly ? { read_only: true } : {}),
        kind: {
          type: "choice",
          value: overrides?.value ?? options[0]!.value,
          options,
        },
      },
    ],
    save: { id: "save_landscape" },
  };
}

let target: HTMLElement;
let floats: HTMLElement;
let drawn: ReturnType<typeof mount> | null = null;
let started: ViewAction[] = [];

const HOST: BlockHost = {
  hrefOf: (entityId) => `#/item/${entityId}`,
  hrefOfPath: () => null,
  place: null,
  viewState: null,
  openRow: null,
  leftRow: () => null,
  act: (action) => started.push(action),
};

function draw(initial: FormBlock, host: BlockHost = HOST): { update: (next: FormBlock) => void } {
  const props = $state({ block: initial, host });
  drawn = mount(TfForm, { target, props });
  flushSync();
  return {
    update(next: FormBlock) {
      untrack(() => {
        props.block = next;
      });
      flushSync();
    },
  };
}

const clean = (el: Element | null | undefined): string => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

function fieldControl<T extends HTMLElement = HTMLInputElement>(labelText: string): T {
  const lbl = [...target.querySelectorAll("label")].find((one) => clean(one) === labelText);
  const el = lbl === undefined ? null : target.querySelector<T>(`#${CSS.escape(lbl.htmlFor)}`);
  if (!el) throw new Error(`missing field "${labelText}"`);
  return el;
}

function listboxOf(input: HTMLInputElement): HTMLElement | null {
  const id = input.getAttribute("aria-controls");
  return id ? document.getElementById(id) : null;
}

function optionsOf(input: HTMLInputElement): HTMLElement[] {
  const list = listboxOf(input);
  return list ? [...list.querySelectorAll<HTMLElement>('[role="option"]')] : [];
}

function typeInto(input: HTMLInputElement, text: string): void {
  input.focus();
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function pressKey(el: HTMLElement, key: string): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  el.dispatchEvent(event);
  flushSync();
  return event;
}

beforeEach(() => {
  target = document.createElement("div");
  floats = document.createElement("div");
  floats.className = "tf-floats";
  document.body.append(target, floats);
  started = [];
});

afterEach(() => {
  if (drawn !== null) unmount(drawn);
  drawn = null;
  target.remove();
  floats.remove();
});

test("a short choice list stays a plain select", () => {
  draw(makeForm(makeCredentials(5)));
  const control = fieldControl<HTMLSelectElement>("Credential");
  expect(control.tagName).toBe("SELECT");
  expect(control.options).toHaveLength(5);
});

test("in a 60-option choice, focus opens all options, typing narrows anywhere in the label, Enter takes the first, and the mark uses option labels", () => {
  draw(makeForm(makeCredentials(60)));
  const input = fieldControl<HTMLInputElement>("Credential");
  expect(input.tagName).toBe("INPUT");
  expect(input.getAttribute("role")).toBe("combobox");
  expect(input.getAttribute("aria-autocomplete")).toBe("list");
  expect(input.getAttribute("aria-expanded")).toBe("false");
  expect(input.value).toBe("Credential 01 (SAP prod)");

  input.focus();
  flushSync();
  expect(input.getAttribute("aria-expanded")).toBe("true");
  expect(optionsOf(input)).toHaveLength(60);

  // Typing a substring in the middle of the label narrows to every option holding it.
  typeInto(input, "42 (sftp");
  const hits = optionsOf(input);
  expect(hits.map(clean)).toEqual(["Credential 42 (SFTP prod)"]);
  expect(hits[0]!.querySelector("mark")).not.toBeNull();

  // Broader substring leaving several matches: Enter takes the first.
  typeInto(input, "sftp 4");
  const several = optionsOf(input);
  expect(several.length).toBeGreaterThan(1);
  expect(clean(several[0])).toBe("Credential 04 (SFTP prod)");

  pressKey(input, "Enter");
  expect(input.getAttribute("aria-expanded")).toBe("false");
  expect(input.value).toBe("Credential 04 (SFTP prod)");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 04 (SFTP prod)");

  // Save carries the option's underlying value, not its label.
  const saveBtn = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => clean(b) === "Save")!;
  saveBtn.click();
  flushSync();
  expect(started).toHaveLength(1);
  expect(started[0]!.values["cred"]).toBe("cred-04");

  // Reset restores the original label and drops the mark.
  const resetBtn = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => clean(b) === "Reset")!;
  resetBtn.click();
  flushSync();
  expect(input.value).toBe("Credential 01 (SAP prod)");
  expect(target.querySelector(".tf-bform-mark")).toBeNull();
});

test("arrow keys move through options, Enter takes the active one, Esc puts back what was picked, and non-option text leaves the value unchanged", () => {
  draw(makeForm(makeCredentials(60)));
  const input = fieldControl<HTMLInputElement>("Credential");

  typeInto(input, "sftp 4");
  pressKey(input, "ArrowDown");
  pressKey(input, "ArrowDown");
  const hits = optionsOf(input);
  expect(hits[2]!.classList.contains("tf-act")).toBe(true);
  expect(input.getAttribute("aria-activedescendant")).toBe(hits[2]!.id);

  pressKey(input, "Enter");
  expect(input.value).toBe("Credential 24 (SFTP prod)");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 24 (SFTP prod)");

  // Type non-matching text and press Enter: value stays Credential 24.
  typeInto(input, "not-a-credential");
  expect(optionsOf(input)).toHaveLength(0);
  expect(clean(listboxOf(input))).toContain("No match for not-a-credential.");
  pressKey(input, "Enter");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 24 (SFTP prod)");

  // Esc puts back what was picked and stops propagation / prevents default so the shell and dialogs stay put.
  let escaped = false;
  const onWindowKey = () => (escaped = true);
  window.addEventListener("keydown", onWindowKey);
  const escEvent = pressKey(input, "Escape");
  window.removeEventListener("keydown", onWindowKey);
  expect(escEvent.defaultPrevented).toBe(true);
  expect(escaped).toBe(false);
  expect(input.getAttribute("aria-expanded")).toBe("false");
  expect(input.value).toBe("Credential 24 (SFTP prod)");

  // Partial or unknown text on blur leaves the value unchanged and puts back what was picked.
  typeInto(input, "sap");
  input.blur();
  flushSync();
  expect(input.getAttribute("aria-expanded")).toBe("false");
  expect(input.value).toBe("Credential 24 (SFTP prod)");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 24 (SFTP prod)");

  // Exact unique label typed and blurred takes that option.
  typeInto(input, "Credential 07 (SAP prod)");
  input.blur();
  flushSync();
  expect(input.value).toBe("Credential 07 (SAP prod)");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 07 (SAP prod)");

  // Clicking an option takes it and closes; picking back the original clears the mark.
  input.focus();
  flushSync();
  const fifth = optionsOf(input)[4]!;
  fifth.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
  flushSync();
  expect(input.getAttribute("aria-expanded")).toBe("false");
  expect(input.value).toBe("Credential 05 (SAP prod)");
  expect(clean(target.querySelector(".tf-bform-mark"))).toBe("was Credential 01 (SAP prod) → is Credential 05 (SAP prod)");

  // Clicking the focused closed input reopens the list; picking the original clears the mark.
  input.click();
  flushSync();
  expect(input.getAttribute("aria-expanded")).toBe("true");
  optionsOf(input)[0]!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
  flushSync();
  expect(input.value).toBe("Credential 01 (SAP prod)");
  expect(target.querySelector(".tf-bform-mark")).toBeNull();
});

test("a read that lands while the list is open changes neither the list's place nor what was typed", () => {
  const form = draw(makeForm(makeCredentials(60)));
  const input = fieldControl<HTMLInputElement>("Credential");

  typeInto(input, "sftp");
  // Move down to the 5th matching option and simulate scrolling the listbox.
  for (let i = 0; i < 4; i++) pressKey(input, "ArrowDown");
  const listBefore = listboxOf(input)!;
  const activeBefore = input.getAttribute("aria-activedescendant");
  const activeLabelBefore = clean(optionsOf(input)[4]);
  listBefore.scrollTop = 140;

  // A watch read lands with fresh arrays and even a changed value on another field and on the source.
  form.update(makeForm(makeCredentials(60), { value: "cred-03", extraValue: "erp-2.example" }));

  const listAfter = listboxOf(input)!;
  expect(listAfter, "the listbox stays mounted").toBe(listBefore);
  expect(input.getAttribute("aria-expanded")).toBe("true");
  expect(input.value, "what was typed stays intact").toBe("sftp");
  expect(listAfter.scrollTop, "the list's scroll place stays intact").toBe(140);
  expect(input.getAttribute("aria-activedescendant"), "the active option stays at the same place").toBe(activeBefore);
  expect(clean(optionsOf(input)[4])).toBe(activeLabelBefore);
  expect(optionsOf(input)[4]!.classList.contains("tf-act")).toBe(true);
});

test("read-only choice box does not open and unmounting while open removes the floating listbox", () => {
  draw(makeForm(makeCredentials(20), { readOnly: true }));
  const ro = fieldControl<HTMLInputElement>("Credential");
  expect(ro.readOnly).toBe(true);
  ro.focus();
  flushSync();
  expect(ro.getAttribute("aria-expanded")).toBe("false");
  expect(listboxOf(ro)).toBeNull();

  unmount(drawn!);
  drawn = null;

  draw(makeForm(makeCredentials(20)));
  const live = fieldControl<HTMLInputElement>("Credential");
  live.focus();
  flushSync();
  const list = floats.querySelector<HTMLElement>('[role="listbox"]')!;
  expect(list).not.toBeNull();

  // Mousedown on the listbox itself (padding / scrollbar) prevents default so focus and list stay open.
  const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
  list.dispatchEvent(down);
  expect(down.defaultPrevented).toBe(true);
  expect(live.getAttribute("aria-expanded")).toBe("true");

  // Typing after scrolling down resets scrollTop to 0 so the active first match is visible.
  list.scrollTop = 200;
  typeInto(live, "sap");
  expect(list.scrollTop).toBe(0);

  // Moving to another address (hashchange on a kept page) closes the floated listbox.
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  flushSync();
  expect(live.getAttribute("aria-expanded")).toBe("false");
  expect(floats.querySelector('[role="listbox"]')).toBeNull();

  // Reopen and unmount: floating listbox is cleaned up from .tf-floats.
  live.click();
  flushSync();
  expect(floats.querySelector('[role="listbox"]')).not.toBeNull();
  unmount(drawn!);
  drawn = null;
  expect(floats.querySelector('[role="listbox"]')).toBeNull();
});
