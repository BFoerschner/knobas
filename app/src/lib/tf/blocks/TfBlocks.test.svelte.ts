/**
 * The one renderer of a source view's blocks (#2723): given a list of blocks
 * and what a block may ask of where it stands (the address an entity row
 * opens, an action to start), it draws them, and knows nothing of the page it
 * stands on. The item detail is its first user; an adapter page is the next.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { ViewAction, ViewBlock } from "../../ipc/entity";
import TfBlocks, { type BlockHost } from "./TfBlocks.svelte";

const RESTOCK: ViewAction = {
  write_op: "source_action",
  label: "Restock…",
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  entity: null,
  values: { id: "restock" },
  disabled: null,
  with_settings: false,
  line_comments: "none",
};

let target: HTMLElement;
let drawn: ReturnType<typeof mount> | null = null;
/** The actions the blocks asked their host to start. */
let started: ViewAction[] = [];

const HOST: BlockHost = {
  hrefOf: (entityId) => `#/somewhere/${entityId}`,
  hrefOfPath: () => null,
  place: null,
  viewState: null,
  openRow: null,
  leftRow: () => null,
  act: (action) => started.push(action),
};

const HEAD = {
  type: "page_head",
  crumbs: [
    { name: "Reefer lane", path: "lane/reefer" },
    { name: "reefer-4", path: "lane/reefer/4" },
  ],
  title: "Discharge QWRU 1234567",
  chip: "running",
  tone: "info",
  sub: "Step 3 of 4",
  facts: [{ label: "Lane", value: "Reefer", tone: null }],
  actions: [RESTOCK],
} as const satisfies ViewBlock;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  started = [];
});

afterEach(() => {
  if (drawn !== null) unmount(drawn);
  drawn = null;
  target.remove();
});

function draw(blocks: ViewBlock[], host: BlockHost = HOST) {
  drawn = mount(TfBlocks, { target, props: { blocks, host } });
  flushSync();
}

test("every string of a block is text, never markup", () => {
  const evil = "<b>bold</b><img src=x>";
  draw([
    { type: "facts", facts: [{ label: evil, value: evil, tone: null }] },
    { type: "text", text: evil, markdown: false },
    { type: "entities", title: evil, rows: [{ entity_id: evil, title: evil, chip: evil, tone: null, meta: evil, url: null }] },
    { type: "log", text: evil, truncated: false },
    { type: "actions", actions: [{ ...RESTOCK, label: evil, disabled: evil }] },
    { ...HEAD, crumbs: [{ name: evil, path: null }], title: evil, chip: evil, sub: evil, facts: [{ label: evil, value: evil, tone: null }] },
  ]);

  expect(target.querySelector("b, img")).toBeNull();
  expect(target.textContent).toContain(evil);
});

test("a table draws a size as an artifact's, and a pairs cell as its names and values, an empty one said empty", () => {
  draw([
    {
      type: "table",
      columns: [
        { label: "Manifest", kind: "size", width: null },
        { label: "Keys", kind: "pairs", width: null },
      ],
      rows: [
        {
          key: "one",
          path: null,
          cells: [
            { type: "size", bytes: 3871 },
            { type: "pairs", pairs: [{ name: "orderNo", value: "RW-2026-004185" }, { name: "customer", value: "" }] },
          ],
        },
      ],
      empty: "None.",
      no_match: null,
    },
  ]);
  const cells = [...target.querySelectorAll("[role=gridcell]")];
  expect(cells[0]?.textContent?.trim()).toBe("3.8 KB");
  const pairs = cells[1]!.querySelector<HTMLElement>(".tf-vt-plist")!;
  expect([...pairs.querySelectorAll(".tf-vt-pair")].map((pair) => pair.textContent?.replace(/\s+/g, " ").trim())).toEqual(["orderNo RW-2026-004185", "customer empty"]);
  expect(pairs.querySelector(".tf-vt-pair-none")?.textContent).toBe("empty");
  expect(pairs.title).toBe("orderNo: RW-2026-004185, customer: empty");
  expect(target.querySelector(".tf-vt")?.classList.contains("tf-vt-two"), "two lines high, as a key column's").toBe(true);
});

test("a side_panel stacks when its box cannot leave its main block enough room (#2914)", () => {
  const originalClientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { value: 816, configurable: true });
  try {
    draw([
      {
        type: "side_panel",
        width: { type: "wrap", px: 440 },
        panel: { type: "text", text: "History", markdown: false },
        main: { type: "text", text: "Form", markdown: false },
      },
    ]);
    const side = target.querySelector<HTMLElement>(".tf-bside")!;
    expect(side.classList.contains("tf-bside-stacked")).toBe(true);
    expect(side.style.getPropertyValue("--tf-tracks")).toBe("minmax(0, 1fr)");
  } finally {
    if (originalClientWidth) Object.defineProperty(HTMLElement.prototype, "clientWidth", originalClientWidth);
    else delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
  }
});

test("on a detail, Step by step opens its first row, also of an item with a step in err, and a fold stays (#2978)", () => {
  draw([
    {
      type: "values_by_step",
      view: "step_by_step",
      pick: "step",
      columns: [
        { label: "Pick", tone: "ok", first: 0, last: 0, number: "1" },
        { label: "Lift", tone: "err", first: 1, last: 1, number: "2" },
        { label: "Lash", tone: "err", first: 2, last: 2, number: "3" },
      ],
      writes: [],
    },
  ]);
  const rows = () => [...target.querySelectorAll<HTMLElement>("tr.tf-sbs-row")];
  const open = () => rows().flatMap((row, n) => (row.classList.contains("tf-sbs-on") ? [n] : []));
  // A detail has no page head knobas reads, so no step failed there: the first row opens.
  expect(rows()).toHaveLength(3);
  expect(open()).toEqual([0]);
  rows()[0]!.click();
  flushSync();
  expect(open(), "folded, it stays folded while the block is drawn").toEqual([]);
});
