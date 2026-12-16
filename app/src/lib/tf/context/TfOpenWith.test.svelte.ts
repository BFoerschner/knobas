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
import { menuFor } from "./items";
import type { MenuPorts } from "./ports";
import { opensArea, type Thing } from "./thing";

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

const SOAP_JSON = JSON.stringify(
  { cache_entry: { key: "order-2026-11-tidewater-freight", status: "ok", items: ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"] } },
  null,
  2,
);
const SOAP_B64 = Buffer.from(SOAP_JSON, "utf8")
  .toString("base64")
  .replace(/.{1,76}/g, "$&\n")
  .trimEnd();
const SOAP_XML = `<?xml version="1.0" encoding="UTF-8"?><ns1:Get xmlns:ns1="urn:x"><ns1:pErr>${SOAP_B64}</ns1:pErr></ns1:Get>`;

/** Stubs `document.caretRangeFromPoint` to point at `(node, offset)` for the length of `fn`, as a browser pointer press does. */
function withCaretAt<T>(node: Node, offset: number, fn: () => T): T {
  const doc = document as Document & { caretRangeFromPoint?: (x: number, y: number) => Range | null };
  const prev = doc.caretRangeFromPoint;
  doc.caretRangeFromPoint = () => {
    const r = document.createRange();
    r.setStart(node, offset);
    r.setEnd(node, offset);
    return r;
  };
  try {
    return fn();
  } finally {
    if (prev === undefined) Reflect.deleteProperty(doc, "caretRangeFromPoint");
    else doc.caretRangeFromPoint = prev;
  }
}

/** Finds the text node and offset within `row`'s `.tf-lt` corresponding to character column `col`. */
function textAtColumn(row: HTMLElement, col: number): { node: Text; offset: number } {
  const body = row.querySelector<HTMLElement>(":scope > .tf-lt")!;
  const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
  let left = col;
  let last: Text | null = null;
  for (let cur = walker.nextNode() as Text | null; cur !== null; cur = walker.nextNode() as Text | null) {
    last = cur;
    if (left <= cur.data.length) return { node: cur, offset: left };
    left -= cur.data.length;
  }
  return { node: last!, offset: last!.data.length };
}

test("menuFor: a selection's Open with wins over a value row's own parts", () => {
  const calls: string[] = [];
  const thing: Thing = {
    kind: "value",
    repoId: "",
    path: "msg.xml",
    line: 1,
    link: false,
    opens: [{ what: "ns1:Get", open: () => calls.push("element") }],
    does: { look: () => {}, copyXPath: () => {}, like: () => {} },
  };
  const area: Opens[] = [{ what: "the selection", open: () => calls.push("selection") }];
  const ctx = {
    job: null,
    canTime: false,
    apps: null,
    sourceName: () => null,
    mirrored: () => false,
    opensInside: () => false,
    own: false,
  };
  const entries = menuFor(thing, "ewog", ctx, {}, area);
  const openWith = entries.filter((e) => "id" in e && e.id.startsWith("open-with"));
  expect(openWith, "only one Open with entry, for the selection").toHaveLength(1);
  const first = openWith[0]!;
  expect("sub" in first && first.sub).toBeTruthy();
  const decode = ("sub" in first ? first.sub! : []).find((e) => "id" in e && e.id === "with-base64_decode");
  if (decode && "act" in decode && decode.act.do === "run") decode.act.run();
  expect(calls).toEqual(["selection"]);
});

test("SOAP XML view (#3021): press in base64 picks ns1:pErr for crumbs, Copy XPath, Space and Open with on every line", async () => {
  const copied: string[] = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: (s: string) => (copied.push(s), Promise.resolve()) },
  });
  await menuOver([]);
  const ran = drawFile(SOAP_XML, "messages/soap.xml", "xml");
  await until(() => line(4) !== null, "all 4 SOAP lines drawn", { timeout: 10_000 });
  // Line 1 shows the base64 chip.
  await until(() => line(1)!.querySelector(".tf-xv-chip") !== null, "line 1 base64 chip", { timeout: 5_000 });

  // Left-click in the base64 on line 1 -> way down is ns1:Get › ns1:pErr.
  const firstLine = SOAP_XML.split("\n")[0]!;
  const colGet = firstLine.indexOf("<ns1:Get") + 2;
  const colB64 = firstLine.indexOf("ewog") + 2;
  const atB64 = textAtColumn(line(1)!, colB64);
  withCaretAt(atB64.node, atB64.offset, () => {
    line(1)!.querySelector(".tf-lt")!.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: 80, clientY: 10 }));
    flushSync();
  });
  await until(() => target.querySelector(".tf-xv-crumbs")?.textContent?.includes("ns1:pErr") === true, "crumbs show ns1:pErr", { timeout: 5_000 });
  const crumbs = [...target.querySelectorAll(".tf-xv-crumbs button")].map((b) => b.textContent);
  expect(crumbs).toEqual(["ns1:Get", "ns1:pErr"]);

  // Right-click in base64 on each line 1..4 -> Copy XPath copies /ns1:Get/ns1:pErr; on ns1:Get tag -> /ns1:Get.
  const copyAt = async (n: number, col: number) => {
    const pos = textAtColumn(line(n)!, col);
    const before = copied.length;
    withCaretAt(pos.node, pos.offset, () => rightClick(line(n)!.querySelector(".tf-lt")!));
    item("copy-xpath", menus()[0]).click();
    await until(() => copied.length > before, `copied xpath on line ${n}`);
    return copied.at(-1)!;
  };
  expect(await copyAt(1, colB64)).toBe("/ns1:Get/ns1:pErr");
  expect(await copyAt(2, 4)).toBe("/ns1:Get/ns1:pErr");
  expect(await copyAt(3, 4)).toBe("/ns1:Get/ns1:pErr");
  expect(await copyAt(4, 2)).toBe("/ns1:Get/ns1:pErr");
  expect(await copyAt(1, colGet)).toBe("/ns1:Get");

  // Right-click in base64 on line 1 -> Query for elements like this puts //ns1:Get/ns1:pErr in the query field.
  withCaretAt(atB64.node, atB64.offset, () => rightClick(line(1)!.querySelector(".tf-lt")!));
  item("like", menus()[0]).click();
  await until(() => target.querySelector<HTMLInputElement>("[data-xv-query]")?.value === "//ns1:Get/ns1:pErr", "like query filled");

  // Right-click in base64 on line 1 -> Look at this value opens ns1:pErr's base64 value.
  withCaretAt(atB64.node, atB64.offset, () => rightClick(line(1)!.querySelector(".tf-lt")!));
  item("look", menus()[0]).click();
  await until(() => ran.length === 1, "look at value on line 1 ran");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(SOAP_XML, SOAP_B64), read: "xml_text" }, { step: "base64_decode" }]);
  document.querySelector<HTMLButtonElement>("[role=dialog] .tf-dclose")?.click();
  layers.reset();
  await settle();

  // Right-click on line 2 with nothing selected -> Open with › base64 decode opens ns1:pErr's full base64 value.
  const pos2 = textAtColumn(line(2)!, 4);
  withCaretAt(pos2.node, pos2.offset, () => rightClick(line(2)!.querySelector(".tf-lt")!));
  expect(ids(menus()[0]), "Open with offered on line 2").toContain("open-with");
  item("open-with", menus()[0]).click();
  await settle();
  item("with-base64_decode").click();
  await until(() => ran.length === 2, "line 2 open-with ran");
  expect(ran[1]).toEqual([{ step: "take", ...bytesOf(SOAP_XML, SOAP_B64), read: "xml_text" }, { step: "base64_decode" }]);
  document.querySelector<HTMLButtonElement>("[role=dialog] .tf-dclose")?.click();
  layers.reset();
  await settle();

  // Space on line 1 opens the decoded value.
  const box = target.querySelector<HTMLElement>(".tf-xv-lines pre")!;
  box.focus();
  key(box, " ");
  await until(() => ran.length === 3, "Space on line 1 opened value viewer");
  expect(ran[2]).toEqual([{ step: "take", ...bytesOf(SOAP_XML, SOAP_B64), read: "xml_text" }, { step: "base64_decode" }]);
});

test("SOAP XML view (#3021): a selection wins for Open with on line 1 and later lines, and a partial selection opens only that part", async () => {
  await menuOver([]);
  const ran = drawFile(SOAP_XML, "messages/soap.xml", "xml");
  await until(() => line(4) !== null, "all 4 SOAP lines drawn", { timeout: 10_000 });
  await until(() => line(1)!.querySelector(".tf-xv-chip") !== null, "line 1 parts loaded", { timeout: 5_000 });

  const firstLine = SOAP_XML.split("\n")[0]!;
  const lastLine = SOAP_XML.split("\n")[3]!;
  const start = textAtColumn(line(1)!, firstLine.indexOf("ewog"));
  const end = textAtColumn(line(4)!, lastLine.indexOf("</ns1:pErr>"));
  const selectRange = (a: { node: Text; offset: number }, b: { node: Text; offset: number }) => {
    const sel = getSelection()!;
    sel.removeAllRanges();
    const r = document.createRange();
    r.setStart(a.node, a.offset);
    r.setEnd(b.node, b.offset);
    sel.addRange(r);
  };

  // Full base64 selected over all 4 lines, right-click on line 1, then on line 3.
  for (const [idx, clickLine] of [1, 3].entries()) {
    selectRange(start, end);
    rightClick(line(clickLine)!.querySelector(".tf-lt")!);
    expect(ids(menus()[0])).toContain("copy-sel");
    item("open-with", menus()[0]).click();
    await settle();
    item("with-base64_decode").click();
    await until(() => ran.length === idx + 1, `selection open-with on line ${clickLine} ran`);
    expect(ran[idx]).toEqual([{ step: "take", ...bytesOf(SOAP_XML, SOAP_B64), read: "bytes" }, { step: "base64_decode" }]);
    expect(document.querySelector("[role=dialog] h2")?.textContent).toBe("the selection");
    document.querySelector<HTMLButtonElement>("[role=dialog] .tf-dclose")?.click();
    layers.reset();
    await settle();
  }

  // Partial selection inside line 2 -> opens only that substring.
  const sub = SOAP_XML.split("\n")[1]!.slice(10, 34);
  const subA = textAtColumn(line(2)!, 10);
  const subB = textAtColumn(line(2)!, 34);
  selectRange(subA, subB);
  rightClick(line(2)!.querySelector(".tf-lt")!);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-other").click();
  await until(() => ran.length === 3, "partial selection open-with ran");
  expect(ran[2]).toEqual([{ step: "take", ...bytesOf(SOAP_XML, sub), read: "bytes" }]);
});

test("laid-out XML document (#3021): selecting the base64 opens the same bytes of the file as written", async () => {
  const pad = "x".repeat(2100);
  const big = `<?xml version="1.0"?><ns1:Get xmlns:ns1="urn:x" note="Größe"><ns1:pad>${pad}</ns1:pad><ns1:pErr>${SOAP_B64}</ns1:pErr></ns1:Get>`;
  await menuOver([]);
  const ran = drawFile(big, "messages/big.xml", "xml");
  await until(() => target.querySelector(".tf-xv-laid") !== null && line(7) !== null, "laid-out document drawn", { timeout: 10_000 });

  // Find which lines hold the start and end of SOAP_B64 in the layout.
  const rows = [...target.querySelectorAll<HTMLElement>(".tf-l[data-n]")];
  const startRow = rows.find((r) => r.querySelector(".tf-lt")?.textContent?.includes("ewog"))!;
  const endRow = rows.find((r) => r.querySelector(".tf-lt")?.textContent?.includes("</ns1:pErr>"))!;
  const startCol = startRow.querySelector(".tf-lt")!.textContent!.indexOf("ewog");
  const endCol = endRow.querySelector(".tf-lt")!.textContent!.indexOf("</ns1:pErr>");
  const a = textAtColumn(startRow, startCol);
  const b = textAtColumn(endRow, endCol);
  const sel = getSelection()!;
  sel.removeAllRanges();
  const r = document.createRange();
  r.setStart(a.node, a.offset);
  r.setEnd(b.node, b.offset);
  sel.addRange(r);

  rightClick(startRow.querySelector(".tf-lt")!);
  item("open-with", menus()[0]).click();
  await settle();
  item("with-base64_decode").click();
  await until(() => ran.length === 1, "laid-out selection open-with ran");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(big, SOAP_B64), read: "bytes" }, { step: "base64_decode" }]);
});

test("multi-element XML line (#3021): clicking the second element makes Space open that element's value", async () => {
  const xml = `<root><a>first-value</a><b>second-value</b></root>`;
  await menuOver([]);
  const ran = drawFile(xml, "messages/two.xml", "xml");
  await until(() => line(1) !== null, "line drawn", { timeout: 10_000 });
  const colB = xml.indexOf("second-value") + 2;
  const posB = textAtColumn(line(1)!, colB);
  withCaretAt(posB.node, posB.offset, () => {
    line(1)!.querySelector(".tf-lt")!.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, clientX: 80, clientY: 10 }));
    flushSync();
  });
  await until(() => target.querySelector(".tf-xv-crumbs")?.textContent?.includes("b") === true, "crumbs show b", { timeout: 5_000 });

  const box = target.querySelector<HTMLElement>(".tf-xv-lines pre")!;
  box.focus();
  key(box, " ");
  await until(() => ran.length === 1, "Space opened second element's value");
  expect(ran[0]).toEqual([{ step: "take", ...bytesOf(xml, "second-value"), read: "xml_text" }]);
});
