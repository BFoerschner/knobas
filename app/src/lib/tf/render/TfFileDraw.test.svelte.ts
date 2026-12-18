/**
 * A file drawn with no repository (#2840): where the file came from fills what any bytes can do (the query, the value
 * viewer, a chain), and nothing that needs a repository is drawn. Settings' *Try it on* is that drawing with neither:
 * it still draws *Render as* and the pipeline bar, and nothing that opens a file.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { PipeRun, PipeStep } from "../../ipc/entity";
import { plainPort } from "../../render/port";
import { allRenderers } from "../../render/registry";
import { until } from "../../shell/test-wait";
import { docKindOf, type FileDrawFrom } from "./file-draw";

const jq = vi.hoisted(() => ({ asked: [] as [number, string][] }));
vi.mock("../../ipc/api", async (original) => ({
  ...(await original<typeof import("../../ipc/api")>()),
  jsonQuery: async (id: number, filter: string) => (jq.asked.push([id, filter]), { state: "answered", values: ["7"], count: 1, paths: [["orders", 0, "id"]], ms: 1 }),
  jsonQueryClose: async () => {},
}));

const { default: TfFileDraw } = await import("./TfFileDraw.svelte");
const { default: TfTryDraw } = await import("./TfTryDraw.svelte");

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  Element.prototype.scrollIntoView = function () {};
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

/** jsdom's render port: lines drawn plain, no engine. */
const render = plainPort;
const commands = { run: async () => ({ outcome: "drawn", output: "html", body: "" }) } as never;
const renderer = (id: string) => allRenderers().find((r) => r.id === id)!;
/** The links drawn that open something in the app. */
const inAppLinks = () => [...target.querySelectorAll("a[href^='#']")].map((a) => a.getAttribute("href"));

test("a loose file with no ending that holds a JSON value a line is read as JSON Lines; a name that has an ending says so itself (#2891)", () => {
  const lines = '{"a":1}\n{"a":2}\n';
  expect(docKindOf(renderer("json"), "Load/eventsOut", lines)).toBe("jsonl");
  expect(docKindOf(renderer("json"), "Load/statusIn", '{\n  "a": 1\n}')).toBe("json");
  expect(docKindOf(renderer("json"), "events.ndjson", lines)).toBe("jsonl");
  expect(docKindOf(renderer("json"), "events.json", lines)).toBe("json");
});

test("a file with no repository asks jq through where it came from, and opens no file", async () => {
  const drawn = { path: "orders.json", text: '{"orders": [{"id": 7}]}\n', binary: false };
  const queried: object[] = [];
  const from: FileDrawFrom = {
    id: "loose:fixture/m-1",
    sha: null,
    asRead: (d) => d === drawn,
    query: async (d) => (queried.push(d), 41),
    pipeline: () => {},
    values: null,
  };
  view = mount(TfFileDraw, { target, props: { drawn, renderer: renderer("json"), render, commands, frame: async () => "", from } });
  await settle();

  const field = () => target.querySelector<HTMLInputElement>("input[aria-label='jq filter']");
  // The XML and JSON view loads with the first document opened.
  await until(() => field() !== null, "the JSON view never drew its query", { timeout: 10_000 });
  field()!.value = ".orders[].id";
  field()!.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(queried, "the session opened on the file as read").toEqual([drawn]);
  expect(jq.asked).toEqual([[41, ".orders[].id"]]);
  expect(inAppLinks()).toEqual([]);
});

test.each([
  ["a loose file", "Shipping/invoiceOut", "loose:fixture/m-3", null],
  ["a repository's file", "messages/invoice.xml", "live-gitea:tidewater/ledger-api", "4f1c2e0"],
] as const)("Use as this file's pipeline in the XML view adds the query as an XPath step, on %s (#2901)", async (_on, path, id, sha) => {
  const drawn = { path, text: '<invoice><attachment type="application/pdf">SGVsbG8=</attachment></invoice>', binary: false };
  const added: [string, PipeStep][] = [];
  const from: FileDrawFrom = {
    id,
    sha,
    asRead: (d) => d === drawn,
    query: async () => 0,
    pipeline: (path, step) => added.push([path, step]),
    values: null,
  };
  view = mount(TfFileDraw, { target, props: { drawn, renderer: renderer("xml"), render, commands, frame: async () => "", from } });
  await settle();

  const field = () => target.querySelector<HTMLInputElement>("input[aria-label='XPath query']");
  await until(() => field() !== null, "the XML view never drew its query", { timeout: 10_000 });
  field()!.value = "//attachment/text()";
  field()!.dispatchEvent(new Event("input", { bubbles: true }));
  const copy = () => [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Copy ▾");
  await until(() => copy() !== undefined, "the query found nothing to copy", { timeout: 10_000 });
  copy()!.click();
  await settle();
  const use = [...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find((b) => b.textContent === "Use as this file's pipeline");
  expect(use, "the XML view offers the query as the file's pipeline").toBeDefined();
  use!.click();
  await settle();
  expect(added).toEqual([[path, { step: "xpath", expression: "//attachment/text()" }]]);
});

/** The XML view's own height in px (`--xv-tall`), up to which its box takes the room it stands in. */
const tall = () => target.querySelector<HTMLElement>(".tf-xv")?.style.getPropertyValue("--xv-tall");
const viewed = (path: string, id: string, text: string) => {
  view = mount(TfFileDraw, { target, props: { drawn: { path, text, binary: false }, renderer: renderer(id), render, commands, frame: async () => "" } });
};

test("an XML file is as tall as its bars and its lines, and a fold changes no height (#3005)", async () => {
  viewed("orders/ten.xml", "xml", `<order>\n${"  <line>1</line>\n".repeat(8)}</order>\n`);
  // The way down's bar 32, the query's 42, ten rows of 22, the padding round them 18 and the bar under them 8.
  await until(() => tall() === "320px", "ten lines were not ten rows high", { timeout: 10_000 });
  const fold = () => target.querySelector<HTMLButtonElement>("button[data-xv-caret]");
  await until(() => fold() !== null, "the outline never landed", { timeout: 10_000 });
  fold()!.click();
  await until(() => target.querySelectorAll(".tf-xv .tf-l[data-n]").length === 1, "the order never folded");
  expect(tall()).toBe("320px");
});

test("a JSON file that asks no query has no query's bar in its height", async () => {
  viewed("two.json", "json", '{\n  "a": 1\n}');
  await until(() => tall() === "124px", "three lines were not three rows high", { timeout: 10_000 });
});

test("a Markdown file with no repository draws its relative links as text", async () => {
  const drawn = { path: "docs/runbook.md", text: "# Runbook\n\n[Back](../README.md), [the retry](../src/retry.rs#L3).\n", binary: false };
  view = mount(TfFileDraw, { target, props: { drawn, renderer: renderer("markdown"), render, commands, frame: async () => "" } });
  await settle();

  expect(target.querySelector(".tf-md")?.textContent).toContain("Back");
  expect(inAppLinks()).toEqual([]);
});

test("Try it on, with no repository, draws Render as and the pipeline bar, and nothing that opens a file", async () => {
  const text = "# Notes\n\nSee [the runbook](docs/runbook.md).\n";
  const ran: PipeStep[][] = [];
  view = mount(TfTryDraw, {
    target,
    props: {
      on: { kind: "text", text, name: "notes.md" },
      pipeline: "p1",
      defaults: [],
      pipelines: [{ id: "p1", name: "Tidy", steps: [{ step: "url_decode" }] }],
      render,
      ports: {
        bytes: async () => new TextEncoder().encode(text),
        piped: async (_on, steps): Promise<PipeRun> => (ran.push(steps), { outcome: "done", name: "notes.md", output: { kind: "text", text } }) as PipeRun,
        commands,
        frame: async () => "",
      },
    },
  });
  await settle();

  expect(ran).toEqual([[{ step: "url_decode" }]]);
  expect(target.querySelector(".tf-rsw-face"), "Render as").not.toBeNull();
  expect(target.querySelector(".tf-pipe"), "the pipeline bar").not.toBeNull();
  expect(target.querySelector(".tf-md")?.textContent).toContain("the runbook");
  expect(inAppLinks()).toEqual([]);
});
