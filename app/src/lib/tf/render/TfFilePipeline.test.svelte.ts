/**
 * The pipeline bar over a file (#2265, #2983): *Save as default for ⟨pattern⟩…* asks for a name and a pattern, as it
 * did; *Save pipeline…* beside it asks for a name and nothing else.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import { layers } from "../layers.svelte";
import TfFilePipeline from "./TfFilePipeline.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  layers.reset();
});

async function settle() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
  flushSync();
}

function open() {
  const saved: { name: string; pattern: string | null }[] = [];
  view = mount(TfFilePipeline, {
    target,
    props: {
      steps: [{ step: "gunzip" }],
      path: "exports/orders.json.gz",
      shownAs: "JSON view",
      onchange: () => {},
      onreset: () => {},
      savePattern: "*.json.gz",
      onsave: async (name: string, pattern: string) => void saved.push({ name, pattern }),
      onsavename: async (name: string) => void saved.push({ name, pattern: null }),
    },
  });
  return saved;
}

const button = (words: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.replace(/\s+/g, " ").trim() === words) ?? null;
function type(label: string, text: string) {
  const input = target.querySelector<HTMLInputElement>(`input[aria-label='${label}']`)!;
  input.value = text;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

test("Save as default still asks for a name and a pattern and saves both", async () => {
  const saved = open();
  button("Save as default for *.json.gz…")!.click();
  flushSync();
  type("Pipeline name", "Gzipped JSON");
  expect(target.querySelector("input[aria-label='File pattern']")).not.toBeNull();
  button("Save")!.click();
  await settle();
  expect(saved).toEqual([{ name: "Gzipped JSON", pattern: "*.json.gz" }]);
});

test("Save pipeline asks for a name alone", async () => {
  const saved = open();
  button("Save pipeline…")!.click();
  flushSync();
  expect(target.querySelector("input[aria-label='File pattern']")).toBeNull();
  type("Pipeline name", "Gzipped JSON");
  button("Save")!.click();
  await settle();
  expect(saved).toEqual([{ name: "Gzipped JSON", pattern: null }]);
});
