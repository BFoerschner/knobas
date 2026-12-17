/**
 * Table state cells with `below` (#3041, #3044): a row whose own tone is `ok` over a louder state draws a tick in the
 * mark's own colour (`tf-rg-below`, `--below`), whatever the tone under it, with the combined title and accessible
 * name; a non-`ok` row over a louder state keeps its own glyph with a corner dot in that colour; a quieter `below`
 * leaves the glyph shape and colour untouched.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { TableRow, ViewBlock } from "../../ipc/entity";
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

function draw(rows: TableRow[]) {
  const block: ViewBlock = {
    type: "table",
    columns: [
      { label: "", kind: "state", width: { type: "pixels", px: 26 } },
      { label: "Process", kind: "text", width: { type: "fraction", fr: 1 } },
    ],
    rows,
    empty: "None.",
    no_match: null,
  };
  if (drawn !== null) unmount(drawn);
  drawn = mount(TfBlocks, { target, props: { blocks: [block], host: HOST } });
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
