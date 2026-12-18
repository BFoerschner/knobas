/**
 * Table state cells with `below` (#3041, #3044): a row whose own tone is `ok` over a louder state draws a tick in the
 * mark's own colour (`tf-rg-below`, `--below`), whatever the tone under it, with the combined title and accessible
 * name; a non-`ok` row over a louder state keeps its own glyph with a corner dot in that colour; a quieter `below`
 * leaves the glyph shape and colour untouched.
 *
 * Its lengths and its instants since a start say hundredths of a second, and a length that runs whole seconds (#2992).
 * Its times are said in the zone the view names (#3002), and a text column stands at the right where it says so (#3014).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { TableColumn, TableRow, ViewBlock } from "../../ipc/entity";
import TfBlocks, { type BlockHost } from "./TfBlocks.svelte";

const HOST: BlockHost = {
  hrefOf: (id) => `#/entity/${id}`,
  hrefOfPath: (path) => `#/page/yard/${path}`,
  place: null,
  viewState: null,
  openRow: null,
  leftRow: () => null,
  act: () => {},
};

let target: HTMLElement;
let drawn: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (drawn !== null) unmount(drawn);
  drawn = null;
  target.remove();
});

const STATE_COLUMNS: TableColumn[] = [
  { label: "", kind: "state", width: { type: "pixels", px: 26 } },
  { label: "Process", kind: "text", width: { type: "fraction", fr: 1 } },
];

function draw(rows: TableRow[], columns = STATE_COLUMNS, host = HOST) {
  const block: ViewBlock = {
    type: "table",
    columns,
    rows,
    empty: "None.",
    no_match: null,
  };
  if (drawn !== null) unmount(drawn);
  drawn = mount(TfBlocks, { target, props: { blocks: [block], host } });
  flushSync();
}

const glyphOf = (key: string) => target.querySelector<SVGSVGElement>(`[data-key="${CSS.escape(key)}"] .tf-rg`)!;

test("a state cell with ok over a louder below draws a tick in the mark's one colour, not below's tone, with combined title and aria-label (#3041, #3044)", () => {
  draw([
    {
      key: "ok-over-err",
      path: "transfer/ok-over-err",
      cells: [
        { type: "state", word: "Completed", tone: "ok", below: { word: "1 aborted under it", tone: "err" } },
        { type: "text", text: "Order flow" },
      ],
      actions: [],
    },
    {
      key: "ok-over-warn",
      path: "transfer/ok-over-warn",
      cells: [
        { type: "state", word: "Completed", tone: "ok", below: { word: "waiting for recovery under it", tone: "warn" } },
        { type: "text", text: "Billing flow" },
      ],
      actions: [],
    },
    {
      key: "plain-ok",
      path: "transfer/plain-ok",
      cells: [
        { type: "state", word: "Completed", tone: "ok" },
        { type: "text", text: "Clean flow" },
      ],
      actions: [],
    },
  ]);

  const errTick = glyphOf("ok-over-err");
  expect([...errTick.classList]).toEqual(["tf-rg", "tf-rg-below"]);
  expect(errTick.querySelector(".tf-rg-line")).not.toBeNull();
  expect(errTick.querySelector(".tf-rg-x")).toBeNull();
  expect(errTick.querySelector(".tf-rg-below")).toBeNull();
  expect(errTick.getAttribute("aria-label")).toBe("Completed, 1 aborted under it");
  expect(errTick.querySelector("title")?.textContent).toBe("Completed, 1 aborted under it");

  const warnTick = glyphOf("ok-over-warn");
  expect([...warnTick.classList]).toEqual(["tf-rg", "tf-rg-below"]);
  expect(warnTick.querySelector(".tf-rg-line")).not.toBeNull();
  expect(warnTick.querySelector(".tf-rg-dot")).toBeNull();
  expect(warnTick.querySelector(".tf-rg-below")).toBeNull();
  expect(warnTick.getAttribute("aria-label")).toBe("Completed, waiting for recovery under it");
  expect(warnTick.querySelector("title")?.textContent).toBe("Completed, waiting for recovery under it");

  const plainOk = glyphOf("plain-ok");
  expect(plainOk.classList.contains("tf-rg-ok")).toBe(true);
  expect(plainOk.querySelector(".tf-rg-line")).not.toBeNull();
  expect(plainOk.getAttribute("aria-label")).toBe("Completed");
});

test("a non-ok state cell over a louder below keeps its own glyph with a corner dot in the mark's one colour, and a quieter below adds no mark (#3041, #3044)", () => {
  draw([
    {
      key: "paused-over-warn",
      path: "transfer/paused-over-warn",
      cells: [
        { type: "state", word: "paused", tone: "muted", below: { word: "1 waiting under it", tone: "warn" } },
        { type: "text", text: "Paused flow" },
      ],
      actions: [],
    },
    {
      key: "err-over-warn",
      path: "transfer/err-over-warn",
      cells: [
        { type: "state", word: "failed", tone: "err", below: { word: "1 waiting under it", tone: "warn" } },
        { type: "text", text: "Failed flow" },
      ],
      actions: [],
    },
  ]);

  const paused = glyphOf("paused-over-warn");
  expect(paused.classList.contains("tf-rg-muted")).toBe(true);
  expect([...paused.querySelector(".tf-rg-below")!.classList]).toEqual(["tf-rg-below"]);
  expect(paused.getAttribute("aria-label")).toBe("Paused, 1 waiting under it");
  expect(paused.querySelector("title")?.textContent).toBe("Paused, 1 waiting under it");

  const failed = glyphOf("err-over-warn");
  expect(failed.classList.contains("tf-rg-err")).toBe(true);
  expect(failed.querySelector(".tf-rg-below")).toBeNull();
  expect(failed.getAttribute("aria-label")).toBe("Failed, 1 waiting under it");
  expect(failed.querySelector("title")?.textContent).toBe("Failed, 1 waiting under it");
});

test("a length and an instant since a start say hundredths, and a length that still runs the whole seconds it has reached (#2992)", () => {
  const from = "2026-12-01T11:59:40.000Z";
  const columns: TableColumn[] = [
    { label: "Began", kind: "instant", width: { type: "pixels", px: 84 }, since: from },
    { label: "Took", kind: "length", width: { type: "pixels", px: 84 } },
  ];
  const row = (key: string, at: string, took: TableRow["cells"][number]): TableRow => ({ key, path: null, cells: [{ type: "instant", at }, took], actions: [] });
  const ago = (ms: number) => new Date(Date.now() - ms).toISOString();
  draw(
    [
      row("a", "2026-12-01T11:59:40.582Z", { type: "length", ms: 1_260 }),
      row("b", "2026-12-01T11:59:54.030Z", { type: "length", ms: 59_996 }),
      row("c", "2026-12-01T11:59:54.640Z", { type: "length", ms: 400, since: ago(400) }),
      row("d", "2026-12-01T12:00:52.000Z", { type: "length", ms: 2_500, since: ago(2_500) }),
    ],
    columns,
  );
  const said = [...target.querySelectorAll(".tf-vt-body > [role=row]")].map((one) => [...one.querySelectorAll("[role=gridcell]")].map((cell) => cell.textContent!.trim()));
  expect(said).toEqual([
    ["+582 ms", "1.26 s"],
    ["+14.03 s", "1 min"],
    ["+14.64 s", "0 s"],
    ["+1 min 12 s", "2 s"],
  ]);
});

test("a table's times and a span's words are said in the zone the view names, each grain, the reader's clock beside it (#3002)", () => {
  const columns: TableColumn[] = [
    { label: "At", kind: "instant", width: null },
    { label: "Logged", kind: "instant", width: null, grain: "second" },
    { label: "Ran", kind: "span", width: null },
  ];
  // 13:15 on 16 December in Berlin (`test-clock.ts`), 01:15 on the 17th in Auckland: 11:45Z is 00:45 there, 10:45Z yesterday.
  const row = (key: string, at: string, to: string | null): TableRow => ({ key, path: null, cells: [{ type: "instant", at }, { type: "instant", at }, { type: "span", from: at, to }], actions: [] });
  draw([row("a", "2026-12-16T11:45:10Z", "2026-12-16T11:50:00Z"), row("b", "2026-12-16T10:45:10Z", null)], columns, { ...HOST, zone: () => "Pacific/Auckland" });
  const said = [...target.querySelectorAll(".tf-vt-body > [role=row]")].map((one) => [...one.querySelectorAll("time")].map((time) => [time.textContent, time.title]));
  expect(said).toEqual([
    [["00:45", "today 00:45 Pacific/Auckland · today 12:45 here"], ["00:45:10", "today 00:45:10 Pacific/Auckland · today 12:45:10 here"]],
    [["yesterday 23:45", "yesterday 23:45 Pacific/Auckland · today 11:45 here"], ["yesterday 23:45:10", "yesterday 23:45:10 Pacific/Auckland · today 11:45:10 here"]],
  ]);
  expect([...target.querySelectorAll<HTMLElement>(".tf-span[title]")].map((one) => one.title)).toEqual([
    "00:45 to 00:50 Pacific/Auckland · 12:45 to 12:50 here",
    "yesterday 23:45 Pacific/Auckland · 11:45 here, to now, running",
  ]);
});

test("a text and a mono column stand at the right where they say so, header and cells, and at the left where not (#3014)", () => {
  const columns: TableColumn[] = [
    { label: "Flow", kind: "text", width: null },
    { label: "Step", kind: "text", width: null, align: "end" },
    { label: "Id", kind: "mono", width: null, align: "end" },
  ];
  draw([{ key: "a", path: null, cells: ["Load", "Lash", "c4"].map((text, n) => ({ type: n === 2 ? ("mono" as const) : ("text" as const), text })), actions: [] }], columns);
  const right = (selector: string) => [...target.querySelectorAll(selector)].map((cell) => cell.classList.contains("tf-vt-right"));
  expect(right("[role=columnheader]")).toEqual([false, true, true]);
  expect(right("[role=gridcell]")).toEqual([false, true, true]);
});
