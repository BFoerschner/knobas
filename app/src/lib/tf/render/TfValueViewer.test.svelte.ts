/**
 * The value viewer (ADR-0059, #2983): a chain saved by a name alone, with the renderer it ends in; one opened with a
 * saved pipeline and changed is saved over it or as a new one, and what else uses the old one is said first.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { NamedPipeline, NamedPipelineDraft } from "../../ipc/app";
import type { PipeRun, PipeStep } from "../../ipc/entity";
import { plainPort } from "../../render/port";
import { layers } from "../layers.svelte";
import TfValueViewer, { type LookedAt } from "./TfValueViewer.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  layers.reset();
});

async function settle() {
  for (let round = 0; round < 8; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const value: LookedAt = { from: 10, to: 30, read: "json_string", name: "value", field: "data[].value", length: 20, fileName: null, line: 3 };
const done = (text: string): PipeRun => ({ outcome: "done", output: { kind: "text", text }, name: "value" }) as unknown as PipeRun;

function open(props: { named?: NamedPipeline | null; pipelines?: NamedPipeline[]; defaults?: { pattern: string; pipeline: string | null }[] }) {
  const stored: NamedPipelineDraft[][] = [];
  const ran: PipeStep[][] = [];
  view = mount(TfValueViewer, {
    target,
    props: {
      value,
      path: "orders/in.json",
      named: props.named ?? null,
      pipelines: props.pipelines ?? [],
      defaults: props.defaults ?? [],
      run: async (steps: PipeStep[]) => (ran.push(steps), done('{"a":1}')),
      save: null,
      keep: async (list: NamedPipelineDraft[]) => (stored.push(list), list.map((p, i) => ({ ...p, id: p.id ?? `new-${i}` }))),
      render: plainPort,
      onclose: () => {},
    },
  });
  return { stored, ran };
}

const button = (words: string) => [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === words) ?? null;
const nameField = () => document.querySelector<HTMLInputElement>("input[aria-label='Pipeline name']");
function type(input: HTMLInputElement, text: string) {
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

test("a chain is saved by a name alone, with the renderer it ends in", async () => {
  const { stored } = open({});
  await settle();
  // The renderer picked: JSON view.
  const select = [...document.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "json"))!;
  select.value = "json";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
  button("Save pipeline…")!.click();
  flushSync();
  type(nameField()!, "Decode payload");
  button("Save")!.click();
  await settle();
  expect(stored.at(-1)).toEqual([{ id: null, name: "Decode payload", steps: [], end: "json" }]);
  // Saved, the dialog says so and offers no second save of the same chain.
  expect(document.body.textContent).toContain("Saved as Decode payload");
  expect(button("Save pipeline…")).toBeNull();
});

test("opened with a saved pipeline and changed, it is saved over it or as a new one, and what else uses it is said first", async () => {
  const decode: NamedPipeline = { id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" };
  const { stored, ran } = open({ named: decode, pipelines: [decode], defaults: [{ pattern: "*.b64", pipeline: "decode" }] });
  await settle();
  // It ran as saved: the value taken, then its steps.
  expect(ran[0]).toEqual([{ step: "take", from: 10, to: 30, read: "json_string" }, { step: "base64_decode" }]);
  expect(document.body.textContent).toContain("Saved as Decode payload");
  // Unchanged, there is nothing to save.
  expect(button("Save pipeline…")).toBeNull();
  const select = [...document.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "xml"))!;
  select.value = "xml";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  button("Save pipeline…")!.click();
  flushSync();
  expect(document.body.textContent).toContain("Decode payload is also used for *.b64: changing it changes those too.");
  expect(nameField()!.value).toBe("Decode payload 2");
  button("Keep as new")!.click();
  await settle();
  expect(stored.at(-1)).toEqual([
    { id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" },
    { id: null, name: "Decode payload 2", steps: [{ step: "base64_decode" }], end: "xml" },
  ]);
});

test("a change saved over the old one keeps its id, so every pattern that names it follows", async () => {
  const decode: NamedPipeline = { id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" };
  const { stored } = open({ named: decode, pipelines: [decode] });
  await settle();
  const select = [...document.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "text"))!;
  select.value = "text";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  button("Save pipeline…")!.click();
  flushSync();
  button("Change Decode payload")!.click();
  await settle();
  expect(stored.at(-1)).toEqual([{ id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "text" }]);
});

test("Keep for this field works on: the chain kept for the field in the file's pattern, and a kept chain opens as kept", async () => {
  const { stored } = open({ pipelines: [] });
  await settle();
  const select = [...document.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "json"))!;
  select.value = "json";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  button("Keep for this field…")!.click();
  flushSync();
  button("Keep")!.click();
  await settle();
  expect(stored.at(-1)).toEqual([{ id: null, name: "data[].value as JSON view", steps: [], fields: [{ files: "*.json", field: "data[].value", end: "json" }] }]);
  expect(document.body.textContent).toContain("Kept as data[].value as JSON view");
});
