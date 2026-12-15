/**
 * *Open with ›* (#2983), through the real right-click menu over the real JSON, XML and Source views: what it lists, and
 * the `Take` the value viewer runs for the part chosen, a range of the file's UTF-8 bytes.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { NamedPipeline } from "../../ipc/app";
import type { PipeRun, PipeStep } from "../../ipc/entity";
import { openWithUsed, type Opens } from "../../render/open-with";
import { plainPort } from "../../render/port";
import { allRenderers } from "../../render/registry";
import { until } from "../../shell/test-wait";
import { keptValue } from "../kept-value";
import { layers } from "../layers.svelte";
import { createApps } from "../openin/apps.svelte";
import type { FileDrawFrom } from "../render/file-draw";
import TfContextMenu from "./TfContextMenu.svelte";
import type { MenuPorts } from "./ports";
import { opensArea } from "./thing";

vi.mock("../../ipc/api", async (original) => ({ ...(await original<typeof import("../../ipc/api")>()), jsonQueryClose: async () => {} }));
const { default: TfFileDraw } = await import("../render/TfFileDraw.svelte");

const pipe = (id: string, name: string, steps: PipeStep[] = [{ step: "base64_decode" }]): NamedPipeline => ({ id, name, steps, end: "json" });
const DECODE = pipe("decode", "Decode payload");
const TIDY = pipe("tidy", "Tidy", [{ step: "xpath", expression: "//item" }]);
const OTHERS = [pipe("a", "Read the token", [{ step: "jwt" }]), pipe("b", "Unzip", [{ step: "gunzip" } as PipeStep])];

const none = () => Promise.resolve(null);
const ports = { head: none, checkout: none, objectPage: none, sources: () => Promise.resolve([]), resolveUrl: none, copyText: none, copyLater: none, copySelection: () => true, openExternal: none, openWeb: () => {}, submitWrite: none, ackAlert: none, unackAlert: none, createLink: none, inboxAck: none, inboxDone: none, clone: none, go: () => {} } as unknown as MenuPorts;
const apps = createApps({ checkoutSettings: () => Promise.reject(new Error("none")), setCheckoutApplications: none, openCheckout: none, openFolder: none } as never);

let target: HTMLElement;
let views: ReturnType<typeof mount>[] = [];
let held: Map<string, string>;
beforeEach(() => {
  target = document.createElement("main");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
  held = new Map();
  location.hash = "#/inbox";
});
afterEach(() => {
  for (const view of views) unmount(view);
  views = [];
  target.remove();
  layers.reset();
  getSelection()?.removeAllRanges();
});

async function settle() {
  for (let round = 0; round < 8; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
  }
}

/** The menu, with `saved` as the saved pipelines and the picks kept in memory. */
async function menuOver(saved: readonly NamedPipeline[]) {
  const used = openWithUsed(keptValue(() => ({ getItem: (k) => held.get(k) ?? null, setItem: (k, v) => void held.set(k, v), removeItem: (k) => void held.delete(k) }), "knobas.openWith.used"));
  views.push(mount(TfContextMenu, { target: document.body, props: { onsearch: () => {}, apps, ports, layers, dev: false, pipelines: { list: saved }, used } }));
  await settle();
}

/** A file drawn as read, its value pipeline recorded: what the value viewer asks the backend to run. */
function drawFile(text: string, path: string, renderer: string | null) {
  const ran: PipeStep[][] = [];
  const drawn = { path, text, binary: false };
  const from: FileDrawFrom = {
    id: "loose:fixture/m-1",
    sha: null,
    asRead: (d) => d === drawn,
    query: async () => 0,
    pipeline: () => {},
    values: () => ({ run: async (steps) => (ran.push(steps), { outcome: "done", name: "x", output: { kind: "text", text: "{}" } }) as unknown as PipeRun, save: null }),
  };
  const r = renderer === null ? null : allRenderers().find((one) => one.id === renderer)!;
  views.push(mount(TfFileDraw, { target, props: { drawn, renderer: r, render: plainPort, commands: {} as never, frame: async () => "", room: "body", from } }));
  return ran;
}

const menus = () => [...document.querySelectorAll<HTMLElement>("[role=menu]")];
const ids = (at: HTMLElement | undefined) => [...(at?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])].map((row) => row.dataset["item"]);
const item = (id: string, at = menus().at(-1)) => at!.querySelector<HTMLButtonElement>(`[data-item="${id}"]`)!;
const line = (n: number) => target.querySelector<HTMLElement>(`.tf-l[data-n="${n}"]`);
const enc = (s: string) => new TextEncoder().encode(s).length;
/** Where `piece` stands in `text`, as UTF-8 bytes. */
const bytesOf = (text: string, piece: string) => ({ from: enc(text.slice(0, text.indexOf(piece))), to: enc(text.slice(0, text.indexOf(piece) + piece.length)) });

function rightClick(node: Element) {
  node.dispatchEvent(new PointerEvent("pointerdown", { button: 2, bubbles: true, cancelable: true }));
  node.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 40, clientY: 40, button: 2 }));
  flushSync();
}

/** Right-clicks line `n` of a document view until its parts are read and its menu offers *Open with ›*. */
async function openOnLine(n: number) {
  await until(() => line(n) !== null, `line ${n} drawn`, { timeout: 10_000 });
  await until(() => (rightClick(line(n)!), ids(menus()[0]).some((id) => id?.startsWith("open-with"))), `line ${n}'s Open with`, { timeout: 5_000 });
}

const key = (node: Element, k: string, init: KeyboardEventInit = {}) => node.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init }));

test("Open with lists the saved pipelines last used first, then the fixed steps and Another; past eight rows it has a filter", async () => {
  await menuOver([DECODE, TIDY, OTHERS[0]!]);
  const area = document.createElement("div");
  target.append(area);
  const opened: unknown[] = [];
  opensArea(() => [{ what: "the file", open: (how) => opened.push(how) } satisfies Opens])(area);
  rightClick(area);
  item("open-with").click();
  await settle();
  expect(ids(menus()[1])).toEqual(["with-p:decode", "with-p:tidy", "with-p:a", "with-base64_decode", "with-url_decode", "with-unescape", "with-jwt", "with-other"]);
  expect(menus()[1]!.querySelector(".tf-ctx-filter"), "eight rows: no filter").toBeNull();
  item("with-p:tidy").click();
  expect(opened).toEqual([{ named: TIDY }]);

  rightClick(area);
  item("open-with").click();
  await settle();
  expect(ids(menus()[1]).slice(0, 3), "the one picked comes first").toEqual(["with-p:tidy", "with-p:decode", "with-p:a"]);
  menus()[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

  views.splice(0).forEach((view) => unmount(view));
  await menuOver([DECODE, TIDY, ...OTHERS]);
  rightClick(area);
  item("open-with").click();
  await settle();
  expect(menus()[1]!.querySelector(".tf-ctx-filter input"), "nine rows: a filter").not.toBeNull();
});

const JSON_TEXT = '{\n  "name": "Zoë Ångström",\n  "payload": {\n    "a": 1\n  },\n  "details": "SGVsbG8gd29ybGQh"\n}\n';

test("a right-click on a JSON string's line opens it with a saved pipeline: Take of its text, then the pipeline's steps", async () => {
  await menuOver([DECODE, TIDY]);
  const ran = drawFile(JSON_TEXT, "orders/in.json", "json");
  await openOnLine(6);
  expect(item("open-with", menus()[0]).textContent).toBe("Open with");
  expect(ids(menus()[0])).not.toContain("through-base64");
  expect(ids(menus()[0])).toContain("look");
  item("open-with", menus()[0]).click();
  await settle();
  item("with-p:decode").click();
  await until(() => ran.length > 0, "the viewer ran the pipeline");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(JSON_TEXT, "SGVsbG8gd29ybGQh"), read: "json_string" }, { step: "base64_decode" }]);
  expect(document.querySelector("[role=dialog]"), "the value viewer").not.toBeNull();
});

test("a JSON object's line opens the object as its own bytes, after characters of two bytes", async () => {
  await menuOver([DECODE]);
  const ran = drawFile(JSON_TEXT, "orders/in.json", "json");
  await openOnLine(3);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-other").click();
  await until(() => ran.length > 0, "the viewer ran");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(JSON_TEXT, '{\n    "a": 1\n  }'), read: "bytes" }]);
});

const XML_TEXT = '<?xml version="1.0"?>\n<order note="Größe">\n  <items>\n    <item>Ä</item>\n  </items>\n</order>\n';

test("by keyboard: Shift+F10 on the XML view's picked line, → to the submenu, its filter typed, Esc, ↓, Enter", async () => {
  await menuOver([DECODE, TIDY, ...OTHERS]);
  const ran = drawFile(XML_TEXT, "orders/in.xml", "xml");
  await openOnLine(3);
  menus()[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await settle();
  line(3)!.click();
  const box = target.querySelector<HTMLElement>(".tf-xv-lines pre")!;
  box.focus();
  await until(() => line(3)!.classList.contains("tf-xv-cur"), "line 3 picked");
  key(box, "F10", { shiftKey: true });
  await settle();
  expect(document.activeElement?.closest("[role=menu]"), "the menu took focus").toBe(menus()[0]);
  key(item("open-with", menus()[0]), "ArrowRight");
  await settle();
  const filter = menus()[1]!.querySelector<HTMLInputElement>(".tf-ctx-filter input")!;
  expect(document.activeElement, "typing goes to the filter").toBe(filter);
  const type = (words: string) => ((filter.value = words), filter.dispatchEvent(new Event("input", { bubbles: true })), flushSync());
  type("zzz");
  expect(ids(menus()[1])).toEqual([]);
  expect(menus()[1]!.textContent).toContain("Nothing by that name");
  key(filter, "Escape");
  flushSync();
  expect(filter.value, "Esc clears the words first").toBe("");
  expect(ids(menus()[1])).toHaveLength(9);
  key(filter, "ArrowDown");
  expect(document.activeElement, "↓ goes to the rows").toBe(item("with-p:decode"));
  key(document.activeElement!, "t");
  flushSync();
  expect([document.activeElement, filter.value], "a letter on a row goes to the filter").toEqual([filter, "t"]);
  type("tid");
  expect(ids(menus()[1])).toEqual(["with-p:tidy"]);
  key(filter, "Enter");
  await until(() => ran.length > 0, "the viewer ran");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(XML_TEXT, "<items>\n    <item>Ä</item>\n  </items>"), read: "bytes" }, ...TIDY.steps]);
});

const SOURCE = "alpha\nZoë says hi\nomega\n";

test("Source: a selection opens as its bytes; with none, the line pressed", async () => {
  await menuOver([]);
  const ran = drawFile(SOURCE, "notes/readme.txt", null);
  await until(() => line(2) !== null, "Source drew");
  const text = line(2)!.lastElementChild!.firstChild!;
  const range = document.createRange();
  range.setStart(text, 4);
  range.setEnd(text, 8);
  getSelection()!.addRange(range);
  rightClick(line(2)!);
  expect(ids(menus()[0]), "Copy, then Open with").toContain("copy-sel");
  item("open-with", menus()[0]).click();
  await settle();
  item("with-other").click();
  await until(() => ran.length === 1, "the viewer ran");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(SOURCE, "says"), read: "bytes" }]);
  document.querySelector<HTMLButtonElement>("[role=dialog] [aria-label=Close], [role=dialog] .tf-dclose")?.click();
  layers.reset();
  getSelection()!.removeAllRanges();
  await settle();

  rightClick(line(2)!);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-jwt").click();
  await until(() => ran.length === 2, "the viewer ran again");
  expect(ran[1]).toEqual([{ step: "take", ...bytesOf(SOURCE, "Zoë says hi"), read: "bytes" }, { step: "jwt" }]);
});

test("a whole message from its head: all of its bytes after a byte-order mark", async () => {
  await menuOver([DECODE]);
  const { default: TfLooseDraw } = await import("../render/TfLooseDraw.svelte");
  const { createSaved } = await import("../../render/pipelines.svelte");
  const bytes = new Uint8Array([0xef, 0xbb, 0xbf, ...new TextEncoder().encode('{"a":"é"}')]);
  const ran: PipeStep[][] = [];
  const reads = {
    id: "loose:fixture",
    page: "messages",
    bytes: async () => ({ read: { outcome: "read" as const }, bytes }),
    piped: async (_file: unknown, steps: PipeStep[]) => (ran.push(steps), { outcome: "done", name: "x", output: { kind: "text", text: "{}" } }) as unknown as PipeRun,
  };
  const empty = () => createSaved({ read: async () => [], save: async () => [] });
  views.push(mount(TfLooseDraw, { target, props: { file: { key: "m-1", path: "Shipping/invoiceOut" }, reads, defaults: empty() as never, pipelines: empty() as never, stepCommands: empty() as never, commands: {} as never, render: plainPort } }));
  const head = () => target.querySelector<HTMLElement>(".tf-loose > header");
  await until(() => head() !== null && target.querySelector(".tf-loose")?.getAttribute("data-shows") !== "reading", "the message read", { timeout: 10_000 });
  await settle();
  rightClick(head()!.querySelector(".tf-p")!);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-p:decode").click();
  await until(() => ran.length > 0, "the viewer ran");
  expect(ran[0]).toEqual([{ step: "take", from: 0, to: bytes.length - 3, read: "bytes" }, { step: "base64_decode" }]);
});

test("a message a pattern's default pipeline runs on still opens whole from its head: Take cuts the message, not what the bar made", async () => {
  await menuOver([DECODE]);
  const { default: TfLooseDraw } = await import("../render/TfLooseDraw.svelte");
  const { createSaved } = await import("../../render/pipelines.svelte");
  const bytes = new TextEncoder().encode('{"a":"é"}');
  const ran: PipeStep[][] = [];
  const reads = {
    id: "loose:fixture",
    page: "messages",
    bytes: async () => ({ read: { outcome: "read" as const }, bytes }),
    piped: async (_file: unknown, steps: PipeStep[]) => (ran.push(steps), { outcome: "done", name: "x", output: { kind: "text", text: "{}" } }) as unknown as PipeRun,
  };
  const empty = () => createSaved({ read: async () => [], save: async () => [] });
  const defaults = createSaved({ read: async () => [], save: async () => [] });
  defaults.hold([{ pattern: "*/invoiceOut", renderer: "", pipeline: "tidy" }] as never);
  const pipelines = createSaved({ read: async () => [], save: async () => [] });
  pipelines.hold([TIDY] as never);
  views.push(mount(TfLooseDraw, { target, props: { file: { key: "m-2", path: "Shipping/invoiceOut" }, reads, defaults: defaults as never, pipelines: pipelines as never, stepCommands: empty() as never, commands: {} as never, render: plainPort } }));
  const head = () => target.querySelector<HTMLElement>(".tf-loose > header");
  await until(() => ran.some((steps) => steps[0]?.step === "xpath"), "the default pipeline ran on the message", { timeout: 10_000 });
  await until(() => head() !== null, "the head");
  await settle();
  rightClick(head()!.querySelector(".tf-p")!);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-p:decode").click();
  await until(() => ran.some((steps) => steps[0]?.step === "take"), "the viewer ran");
  expect(ran.find((steps) => steps[0]?.step === "take")).toEqual([{ step: "take", from: 0, to: bytes.length, read: "bytes" }, { step: "base64_decode" }]);
});
