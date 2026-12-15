/**
 * Settings › Renderers' named pipelines (#2983): an edit keeps what its form does not show, the fields the pipeline is
 * kept for and the renderer it ends in, and ↑ moves one a place.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { NamedPipeline, NamedPipelineDraft } from "../../ipc/app";

vi.mock("../../ipc/api", async (original) => ({
  ...(await original<typeof import("../../ipc/api")>()),
  imageHosts: async () => ({ hosts: [] }),
  xmlCheck: async () => ({ on: false }),
  xsdLocations: async () => ({ pointed: [] }),
}));

const { default: TfPipelinesSettings } = await import("./TfPipelinesSettings.svelte");
const { createNamedPipelines, createCommandSteps } = await import("../../render/pipelines.svelte");
const { createRendererDefaults } = await import("../../render/defaults.svelte");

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
});

async function settle() {
  for (let round = 0; round < 8; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

const attachment: NamedPipeline = {
  id: "attachment",
  name: "Attachment",
  steps: [{ step: "base64_decode" }],
  fields: [{ files: "*.xml", field: "MIME_DATA", end: "pdf" }],
  end: "pdf",
};
const decode: NamedPipeline = { id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" };

function open(list: NamedPipeline[]) {
  const stored: NamedPipelineDraft[][] = [];
  const pipelines = createNamedPipelines({
    read: async () => list,
    save: async (drafts) => (stored.push(drafts), drafts.map((d) => ({ ...d, id: d.id ?? "new" }) as NamedPipeline)),
  });
  const stepCommands = createCommandSteps({ read: async () => [], save: async () => [] });
  const defaults = createRendererDefaults({ read: async () => [], save: async (next) => next });
  view = mount(TfPipelinesSettings, { target, props: { pipelines, stepCommands, defaults } });
  return stored;
}

const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label='${label}']`) ?? [...document.querySelectorAll("button")].find((b) => b.textContent?.trim() === label) ?? null;

test("an edit keeps the fields a pipeline is kept for and the renderer it ends in", async () => {
  const stored = open([attachment]);
  await settle();
  // The list says the renderer after the steps.
  expect(target.textContent).toContain("base64 decode → PDF");
  button("Edit Attachment…")!.click();
  await settle();
  const name = document.querySelector<HTMLInputElement>("#tf-ppl-name")!;
  name.value = "Invoice attachment";
  name.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  button("Save pipeline")!.click();
  await settle();
  expect(stored.at(-1)).toEqual([{ ...attachment, name: "Invoice attachment" }]);
});

test("↑ moves a pipeline one place, the first has none to go", async () => {
  const stored = open([attachment, decode]);
  await settle();
  expect(button("Move Attachment up")!.disabled).toBe(true);
  button("Move Decode payload up")!.click();
  await settle();
  expect(stored.at(-1)!.map((p) => p.id)).toEqual(["decode", "attachment"]);
});
