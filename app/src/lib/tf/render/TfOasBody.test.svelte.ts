/**
 * An answer's body in the API explorer (#2533) with the app's reads mocked: a JSON answer in the compact JSON view with
 * its jq query and no rail, an XML answer in the compact XML view with XPath, HTML only ever as its text, *Render as*,
 * *Pipeline* run over the kept answer in the backend (never over text the page sends), and a failed step said.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { BodyView } from "./oas-answer";

const bodies = vi.hoisted(() => new Map<number, string>());
const reads = vi.hoisted(() => [] as [number, boolean][]);
const piped = vi.hoisted(() => [] as { id: number; name: string; steps: unknown[] }[]);
const jq = vi.hoisted(() => ({ opened: [] as unknown[], asked: [] as [number, string][] }));
vi.mock("../../ipc/api", async (original) => ({
  ...(await original<typeof import("../../ipc/api")>()),
  apiAnswerBody: async (id: number, pretty: boolean) => {
    const body = bodies.get(id);
    if (body === undefined) throw { code: "not_found", message: "The answer is no longer kept." };
    reads.push([id, pretty]);
    // As Rust does: JSON indented where asked and it parses, else the bytes as they came.
    let out = body;
    if (pretty) {
      try {
        out = JSON.stringify(JSON.parse(body), null, 2);
      } catch {
        out = body;
      }
    }
    return new TextEncoder().encode(out);
  },
  apiAnswerPiped: async (id: number, name: string, steps: { step: string; filter?: string }[]) => {
    piped.push({ id, name, steps: structuredClone(steps) });
    if (steps.some((s) => s.step === "gunzip")) return { outcome: "failed", failure: { index: 0, name: "gunzip", why: "error", error: "invalid gzip header", input: { size: 9, head: '{"a": 1}', binary: false } } };
    const filter = steps.find((s) => s.step === "jq")?.filter ?? ".";
    return { outcome: "done", name: name.replace(/\.gz$/, ""), output: { kind: "text", text: filter === ".items" ? '[\n  {\n    "id": 7\n  }\n]\n' : '{"made": true}\n' } };
  },
  jsonQueryOpen: async (source: unknown) => (jq.opened.push(source), 41),
  jsonQuery: async (id: number, filter: string) => (jq.asked.push([id, filter]), { state: "answered", values: ["7"], count: 1, paths: [["items", 0, "id"]], ms: 1 }),
  jsonQueryClose: async () => {},
}));

const { default: TfOasBody } = await import("./TfOasBody.svelte");

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
  bodies.clear();
  reads.length = 0;
  piped.length = 0;
  jq.opened.length = 0;
  jq.asked.length = 0;
});
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

async function settle() {
  for (let round = 0; round < 12; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}
const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const button = (label: string) => [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === label);
const pressed = () => [...target.querySelectorAll<HTMLButtonElement>('[aria-label="Render as"] button')].filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => text(b));

function draw(id: number, contentType: string, body: string, extra: Record<string, unknown> = {}) {
  bodies.set(id, body);
  const shared = $state<BodyView>({ steps: null, as: null });
  view = mount(TfOasBody, { target, props: { answer: { id, status: 200, content_type: contentType, bytes: body.length }, view: shared, ...extra } });
  return shared;
}

test("an HTML answer is only ever its text: no frame, no script element, the views refused", async () => {
  const page = '<!doctype html><html><body><script>window.ran = true</script><img src=x onerror="window.ran=true"></body></html>';
  draw(3, "text/html; charset=utf-8", page);
  await settle();
  expect(pressed()).toEqual(["Text"]);
  expect(target.querySelector("pre.tf-oas-ansbody")!.textContent).toBe(page);
  expect(target.querySelector("script, iframe, img")).toBeNull();
  expect((window as { ran?: boolean }).ran).toBeUndefined();
  expect(button("JSON view")!.disabled).toBe(true);
  expect(button("XML view")!.disabled).toBe(true);
});

