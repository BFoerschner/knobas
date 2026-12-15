/**
 * Level under level (#2983): what a pipeline put out is drawn by the JSON view in the value viewer, with its right-click,
 * so a part of it opens a second viewer over the first. The second's chain runs from the file, the first's `Take` and
 * chain before its own, so its `Take` names the first output's own bytes. The backend here is a small runner of `Take`
 * and base64 over the file's bytes, so a `Take` that names the wrong bytes decodes nothing.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { NamedPipeline } from "../../ipc/app";
import type { PipeRun, PipeStep } from "../../ipc/entity";
import { openWithUsed } from "../../render/open-with";
import { plainPort } from "../../render/port";
import { allRenderers } from "../../render/registry";
import { until } from "../../shell/test-wait";
import TfContextMenu from "../context/TfContextMenu.svelte";
import type { MenuPorts } from "../context/ports";
import { keptValue } from "../kept-value";
import { layers } from "../layers.svelte";
import { createApps } from "../openin/apps.svelte";
import type { FileDrawFrom } from "./file-draw";

vi.mock("../../ipc/api", async (original) => ({ ...(await original<typeof import("../../ipc/api")>()), jsonQueryClose: async () => {} }));
const { default: TfFileDraw } = await import("./TfFileDraw.svelte");

const DECODE: NamedPipeline = { id: "decode", name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" };

const none = () => Promise.resolve(null);
const ports = { head: none, checkout: none, objectPage: none, sources: () => Promise.resolve([]), resolveUrl: none, copyText: none, copyLater: none, copySelection: () => true, openExternal: none, openWeb: () => {}, submitWrite: none, ackAlert: none, unackAlert: none, createLink: none, inboxAck: none, inboxDone: none, clone: none, go: () => {} } as unknown as MenuPorts;
const apps = createApps({ checkoutSettings: () => Promise.reject(new Error("none")), setCheckoutApplications: none, openCheckout: none, openFolder: none } as never);

let target: HTMLElement;
let views: ReturnType<typeof mount>[] = [];
beforeEach(() => {
  target = document.createElement("main");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
  location.hash = "#/inbox";
});
afterEach(() => {
  for (const view of views) unmount(view);
  views = [];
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

const enc = new TextEncoder();
const dec = new TextDecoder();
/** Where `piece` stands in `text`, as UTF-8 bytes. */
const bytesOf = (text: string, piece: string) => ({ from: enc.encode(text.slice(0, text.indexOf(piece))).length, to: enc.encode(text.slice(0, text.indexOf(piece) + piece.length)).length });
const b64 = (text: string) => btoa(String.fromCharCode(...enc.encode(text)));

/** The backend: `Take` and base64 decode run over the file's bytes; any other step fails there, numbered from 1. */
function backend(file: string) {
  const ran: PipeStep[][] = [];
  const run = async (steps: PipeStep[]): Promise<PipeRun> => {
    ran.push(steps);
    let bytes = enc.encode(file);
    for (const [i, s] of steps.entries()) {
      try {
        if (s.step === "take") bytes = bytes.slice(s.from, s.to);
        else if (s.step === "base64_decode") bytes = Uint8Array.from(atob(dec.decode(bytes)), (c) => c.charCodeAt(0));
        else throw new Error(`${s.step} found no token`);
      } catch (cause) {
        return { outcome: "failed", failure: { index: i + 1, name: s.step, why: "error", error: String(cause), input: { size: bytes.length, head: dec.decode(bytes.slice(0, 40)) } } } as unknown as PipeRun;
      }
    }
    return { outcome: "done", name: "x", output: { kind: "text", text: dec.decode(bytes) } } as unknown as PipeRun;
  };
  return { ran, run };
}

/** The menu with `DECODE` saved, and a message drawn by the JSON view whose pipelines run on `backend`. */
async function drawMessage(file: string) {
  const held = new Map<string, string>();
  const used = openWithUsed(keptValue(() => ({ getItem: (k) => held.get(k) ?? null, setItem: (k, v) => void held.set(k, v), removeItem: (k) => void held.delete(k) }), "knobas.openWith.used"));
  views.push(mount(TfContextMenu, { target: document.body, props: { onsearch: () => {}, apps, ports, layers, dev: false, pipelines: { list: [DECODE] }, used } }));
  const { ran, run } = backend(file);
  const drawn = { path: "orders/message.json", text: file, binary: false };
  const from: FileDrawFrom = { id: "loose:fixture/m-1", sha: null, asRead: (d) => d === drawn, query: async () => 0, pipeline: () => {}, values: () => ({ run, save: null }) };
  const json = allRenderers().find((one) => one.id === "json")!;
  views.push(mount(TfFileDraw, { target, props: { drawn, renderer: json, render: plainPort, commands: {} as never, frame: async () => "", room: "body", from } }));
  await settle();
  return ran;
}

const dialogs = () => [...document.querySelectorAll<HTMLElement>("[role=dialog]")];
const menus = () => [...document.querySelectorAll<HTMLElement>("[role=menu]")];
const item = (id: string, at = menus().at(-1)) => at?.querySelector<HTMLButtonElement>(`[data-item="${id}"]`) ?? null;
/** What matches `selector` in `dialog` itself, not in a dialog opened over it (which is drawn inside it). */
const own = (dialog: HTMLElement, selector: string) => [...dialog.querySelectorAll<HTMLElement>(selector)].find((node) => node.closest("[role=dialog]") === dialog) ?? null;
const lineIn = (root: ParentNode, n: number) => root.querySelector<HTMLElement>(`.tf-l[data-n="${n}"]`);

function rightClick(node: Element) {
  node.dispatchEvent(new PointerEvent("pointerdown", { button: 2, bubbles: true, cancelable: true }));
  node.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 40, button: 2 }));
  flushSync();
}

/** Line `n` in `root` right-clicked, *Open with ›*, then `row`: once the view has read the line's parts. */
async function openWith(root: () => ParentNode, n: number, row: string) {
  await until(() => lineIn(root(), n) !== null, `line ${n} drawn`, { timeout: 10_000 });
  await until(() => (rightClick(lineIn(root(), n)!), item("open-with", menus()[0]) !== null), `line ${n}'s Open with`, { timeout: 5_000 });
  item("open-with", menus()[0])!.click();
  await settle();
  item(row)!.click();
  await settle();
}

const INNER_VALUE = '{"x":1}';
const INNER = `{\n  "kind": "order",\n  "details": "${b64(INNER_VALUE)}"\n}\n`;
const MESSAGE = `{\n  "data": [\n    {\n      "value": "${b64(INNER)}"\n    }\n  ]\n}\n`;
const TAKE_1 = { step: "take", ...bytesOf(MESSAGE, b64(INNER)), read: "json_string" } as const;

test("a base64 value opened with Decode payload is drawn by the JSON view; a value in it opens a second dialog over the first, and Esc closes only that", async () => {
  const ran = await drawMessage(MESSAGE);
  await openWith(() => target, 4, "with-p:decode");
  expect(ran.at(-1)).toEqual([TAKE_1, { step: "base64_decode" }]);
  const first = dialogs()[0]!;
  // The decoded JSON, drawn by the JSON view (its lines carry the view's row class), as the backend gave it.
  await until(() => lineIn(first, 3)?.classList.contains("tf-xv-l") === true, "the JSON view drew the output");
  expect(own(first, ".tf-xv-lines")?.textContent).toContain('"kind": "order"');
  const renderer = () => [...first.querySelectorAll("select")].find((s) => [...s.options].some((o) => o.value === "json"))!;
  expect(renderer().value).toBe("json");

  await openWith(() => first, 3, "with-base64_decode");
  // The second level runs from the file: the first's Take and chain, then its own Take in the decoded output's bytes.
  expect(ran.at(-1)).toEqual([TAKE_1, { step: "base64_decode" }, { step: "take", ...bytesOf(INNER, b64(INNER_VALUE)), read: "json_string" }, { step: "base64_decode" }]);
  await until(() => dialogs().length === 2, "a second dialog");
  const second = dialogs()[1]!;
  await until(() => (second.textContent ?? "").includes('"x"'), "the second level decoded the value");
  expect(layers.open.filter((layer) => layer.kind === "dialog")).toHaveLength(2);

  second.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  await settle();
  expect(dialogs(), "Esc closed the second only").toEqual([first]);
  expect(first.isConnected).toBe(true);
  expect(renderer().value, "the first as it stood: its renderer").toBe("json");
  expect(own(first, ".tf-xv-lines")?.textContent, "and its text").toContain('"kind": "order"');
  expect(ran.filter((steps) => steps.length === 2), "the first did not run again").toHaveLength(1);
});

test("the second's head says the way down through both levels, and the first level's part closes the second", async () => {
  await drawMessage(MESSAGE);
  await openWith(() => target, 4, "with-p:decode");
  const first = dialogs()[0]!;
  await openWith(() => first, 3, "with-base64_decode");
  await until(() => dialogs().length === 2, "a second dialog");
  const second = dialogs()[1]!;
  const way = second.querySelector<HTMLElement>("header nav.tf-dway")!;
  expect(way.textContent?.replace(/\s+/g, " ").trim(), "a JSON part by its path, as the ticket's `data[0].value › base64 › details`").toBe("data[0].value › Decode payload › details");
  expect(own(first, "header nav.tf-dway"), "the first level has no way down: it says its file").toBeNull();
  const back = [...way.querySelectorAll("button")];
  expect(back.map((b) => b.textContent)).toEqual(["data[0].value"]);
  back[0]!.click();
  await settle();
  expect(dialogs()).toEqual([first]);
});

test("a one-line JSON output, laid out by the view, still gives the next level's Take the output's own bytes", async () => {
  const oneLine = `{"a":{"b":"${b64("hi there")}","c":[1,2]}}`;
  const message = `{\n  "data": [\n    {\n      "value": "${b64(oneLine)}"\n    }\n  ]\n}\n`;
  const ran = await drawMessage(message);
  await openWith(() => target, 4, "with-p:decode");
  const first = dialogs()[0]!;
  // Laid out: "b" stands on line 3 of the view, though the output is one line.
  await until(() => lineIn(first, 3)?.textContent?.includes('"b"') === true, "the view laid the output out");
  await openWith(() => first, 3, "with-other");
  expect(ran.at(-1)).toEqual([{ step: "take", ...bytesOf(message, b64(oneLine)), read: "json_string" }, { step: "base64_decode" }, { step: "take", ...bytesOf(oneLine, b64("hi there")), read: "json_string" }]);
});

test("a second level that fails says its own failing step, counted from its own Take", async () => {
  await drawMessage(MESSAGE);
  await openWith(() => target, 4, "with-p:decode");
  const first = dialogs()[0]!;
  await openWith(() => first, 3, "with-jwt");
  await until(() => dialogs().length === 2 && dialogs()[1]!.querySelector("[role=alert]") !== null, "the second level failed");
  expect(dialogs()[1]!.querySelector("[role=alert] b")?.textContent).toBe("Step 2, jwt, could not read what it was given.");
  expect(own(first, "[role=alert]"), "the first stands as it did").toBeNull();
});
