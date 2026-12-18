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

test("a side_panel pairing a table panel with a form draws the form first and folds the table under it with its count (#3003)", () => {
  draw([
    {
      type: "side_panel",
      width: { type: "wrap", px: 440 },
      panel: {
        type: "table",
        columns: [{ label: "Version", kind: "key", width: null }],
        rows: [
          { key: "v2", path: null, cells: [{ type: "key", key: "Version 2", second: "current" }] },
          { key: "v1", path: null, cells: [{ type: "key", key: "Version 1", second: null }] },
        ],
        empty: "No version kept.",
        no_match: null,
      },
      main: {
        type: "form",
        title: "Lane settings",
        fields: [{ id: "name", label: "Name", kind: { type: "text", value: "Reefer" } }],
        save: { id: "save" },
      },
    },
  ]);

  const folded = target.querySelector<HTMLElement>(".tf-bside-folded");
  expect(folded).not.toBeNull();
  expect(target.querySelector(".tf-bside")).toBeNull();
  const main = folded!.querySelector<HTMLElement>(".tf-bside-main[data-block='1']")!;
  const details = folded!.querySelector<HTMLDetailsElement>("details.tf-collapse.tf-bside-fold")!;
  expect(details.open, "folded by default").toBe(false);
  expect(details.querySelector("summary")?.textContent?.replace(/\s+/g, " ").trim()).toBe("History 2");
  expect(details.querySelector("summary .tf-count")?.textContent?.trim()).toBe("2");
  expect(main.compareDocumentPosition(details) & Node.DOCUMENT_POSITION_FOLLOWING, "the form stands before the folded history").toBeTruthy();
  const panel = details.querySelector<HTMLElement>(".tf-bside-panel[data-block='0']");
  expect(panel).not.toBeNull();
  expect(panel!.querySelectorAll("[role=row]").length).toBeGreaterThan(0);
});

test("a side_panel with a panel-wrapped table beside a form uses its heading and total in the fold summary (#3003)", () => {
  draw([
    {
      type: "side_panel",
      width: null,
      panel: {
        type: "panel",
        heading: "Versions",
        block: {
          type: "table",
          columns: [{ label: "Version", kind: "key", width: null }],
          rows: [{ key: "v1", path: null, cells: [{ type: "key", key: "Version 1", second: null }] }],
          total: 5,
          empty: "None.",
          no_match: null,
        },
      },
      main: {
        type: "form",
        title: "Lane settings",
        fields: [{ id: "name", label: "Name", kind: { type: "text", value: "Reefer" } }],
        save: { id: "save" },
      },
    },
  ]);
  const wrapped = target.querySelector<HTMLDetailsElement>("details.tf-collapse.tf-bside-fold")!;
  expect(wrapped.querySelector("summary")?.textContent?.replace(/\s+/g, " ").trim()).toBe("Versions 5");
  expect(wrapped.querySelector(".tf-bpanel")).toBeNull();
});

test("a page_head draws its facts in tf-facts-flow rather than a tall single column (#3003)", () => {
  draw([
    {
      ...HEAD,
      facts: [
        { label: "running", value: "3", tone: null },
        { label: "failed", value: "1", tone: "err" },
      ],
    },
  ]);

  const flow = target.querySelector<HTMLElement>(".tf-fhead + dl.tf-facts-flow");
  expect(flow).not.toBeNull();
  expect(target.querySelector(".tf-fhead + dl.tf-item-facts")).toBeNull();
  const pairs = [...flow!.querySelectorAll(".tf-fact")].map((one) => [one.querySelector("dt")?.textContent, one.querySelector("dd")?.textContent]);
  expect(pairs).toEqual([
    ["running", "3"],
    ["failed", "1"],
  ]);
  expect(flow!.querySelectorAll("dd")[1]?.classList.contains("tf-err")).toBe(true);
});

/**
 * A values by step block fixed to `lives` (#2972): a row a name, its values in the order written with the step under
 * each, a list as one row of its entries, and a life of more than five writes cut in its middle, how many between.
 */
test("a values by step block fixed to lives draws each name's life, a list as one row, a long life cut in its middle", () => {
  const text = (value: string) => ({ type: "text", text: value }) as const;
  const step = (number: string, label: string, first: number, last: number) => ({ label, number, tone: "ok", first, last }) as const;
  const write = (name: string, entry: number, after: string) => ({ name, entry, at: `2026-12-01T12:00:${String(entry).padStart(2, "0")}Z`, after: text(after) });
  const block: ViewBlock = {
    type: "values_by_step",
    view: "lives",
    columns: [step("1", "Order received", 0, 0), step("2", "Count", 1, 9)],
    writes: [write("status", 0, "open"), ...[1, 2, 3, 4, 5, 6, 7].map((n) => write("count", n, String(n))), write("lines[0]", 8, "A"), write("lines[1]", 9, "B")],
    before: { label: "At the start", values: [{ name: "status", value: text("new") }] },
  };
  drawn = mount(TfBlocks, { target, props: { blocks: [block], host: HOST } });
  flushSync();
  const lives = [...target.querySelectorAll(".tf-lives > .tf-life")];
  const said = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
  expect(lives.map((life) => said(life.querySelector("dt")))).toEqual(["status", "count", "lines"]);
  // Its values in order, an arrow between two, the step that wrote each under it.
  expect([...lives[0]!.querySelectorAll(".tf-life-v")].map((v) => [said(v.querySelector(".tf-life-held")), said(v.querySelector(".tf-life-by"))])).toEqual([
    ["new", "At the start"],
    ["open", "1 Order received"],
  ]);
  expect(lives[0]!.querySelectorAll(".tf-life-to")).toHaveLength(1);
  // Seven writes: the first two, how many between, the last two.
  expect([...lives[1]!.querySelectorAll(".tf-life-held")].map(said)).toEqual(["1", "2", "6", "7"]);
  expect(said(lives[1]!.querySelector(".tf-life-more"))).toBe("3 more writes");
  // A list: one row of its entries.
  expect(said(lives[2]!.querySelector("dd"))).toBe("2 entries [0] A [1] B");
});

/**
 * A row on the address its table stands on (#2972) opens there with the view state pressed, as a tab does, and starts
 * no walk: a press on the row opens its own state, and one on a chip of the row on the same path opens the chip's.
 */
test("a row on its table's own address opens the state pressed, its own or its chip's, and starts no walk", () => {
  const opened: Record<string, string[]>[] = [];
  const walks: unknown[] = [];
  const href = (path: string, state: Record<string, string[]> = {}) => `#/p/${path}?${new URLSearchParams(Object.entries(state).map(([k, v]) => [k, v.join(",")])).toString()}`;
  const host: BlockHost = {
    ...HOST,
    hrefOfPath: href,
    openRow: (...args) => walks.push(args),
    viewState: {
      values: () => [],
      href: () => "#",
      go: () => {},
      enter: () => {},
      hrefAt: (state) => href("transfer/1", state),
      openAt: (state) => opened.push(state),
    },
  };
  draw(
    [
      {
        type: "table",
        columns: [
          { label: "Step", kind: "text", width: null },
          { label: "It called", kind: "chip", width: null },
        ],
        rows: [
          {
            key: "step-1",
            path: "transfer/1",
            state: { tab: ["trace"], entry: ["4"] },
            tone: "err",
            cells: [
              { type: "text", text: "Lift" },
              { type: "chip", context: "Yard", name: "Changes", count: null, path: "transfer/1", state: { tab: ["changes"] } },
            ],
          },
        ],
        empty: "None.",
        no_match: null,
      },
    ],
    host,
  );
  const row = target.querySelector<HTMLElement>(".tf-vt-body > [role=row]")!;
  expect(row.classList.contains("tf-vt-tone-err")).toBe(true);
  row.querySelector<HTMLElement>("[role=gridcell]")!.click();
  row.querySelector<HTMLElement>("a.tf-cchip")!.click();
  expect(opened).toEqual([{ tab: ["trace"], entry: ["4"] }, { tab: ["changes"] }]);
  expect(walks).toEqual([]);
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

// -- A panel that holds a stack, and its quiet line (#3014).

const PICKER: ViewBlock = {
  type: "filters",
  pills: [{ label: "This scenario", key: "scope", value: "same", count: null, tone: null }],
  search: null,
  range: null,
  note: null,
};
const SAME_KEY: ViewBlock = {
  type: "table",
  columns: [{ label: "Process", kind: "text", width: null }],
  rows: [{ key: "one", path: null, cells: [{ type: "text", text: "Create order" }] }],
  empty: "None.",
  no_match: null,
};
const LOGGED: ViewBlock = { type: "timeline", entries: [{ at: "2026-12-01T12:00:00Z", tone: "info", label: "step 1", text: "Opened" }], total: 40 };

test("a stack that is a panel's block is the panel's own content: each block stands in the panel's box, parted, at its place (#3014)", () => {
  const went: [string, readonly string[]][] = [];
  const host: BlockHost = {
    ...HOST,
    viewState: { values: () => [], href: () => "#", hrefAt: () => "#", enter: () => {}, go: (key, values) => went.push([key, values]) },
  };
  draw([{ type: "panel", heading: "With the same ORDER_NUMBER", block: { type: "stack", blocks: [PICKER, SAME_KEY, LOGGED, { type: "facts", facts: [{ label: "Lane", value: "Reefer", tone: null }] }] } }], host);
  const box = target.querySelector<HTMLElement>(".tf-bpanel > .tf-bpanel-box")!;
  const parts = [...box.children] as HTMLElement[];
  expect(parts.map((part) => part.dataset["block"])).toEqual(["0", "1", "2", "3"]);
  expect(box.dataset["block"], "a held field's way up names the panel's block, then the stack's").toBe("0");
  // Each is drawn as alone in a panel: the table and the filters in a panel's box of their own, the log with no bar, the facts flowing.
  expect(parts.every((part) => part.matches(".tf-bpanel-box"))).toBe(true);
  expect(parts.map((part) => part.firstElementChild?.classList[0])).toEqual(["tf-fbar", "tf-vt", "tf-tl", "tf-facts-flow"]);
  expect(parts[2]!.querySelector(".tf-tl-bar")).toBeNull();
  // The count line the log draws no bar for is the panel's foot, as alone.
  expect(target.querySelector(".tf-bpanel-foot")?.textContent).toBe("Showing the first 1 of 40 entries.");
  // And the pill works as anywhere.
  parts[0]!.querySelector<HTMLButtonElement>(".tf-fchips button")!.click();
  expect(went).toEqual([["scope", ["same"]]]);
});

test("a stack deeper in a panel is drawn as a stack is anywhere (#3014)", () => {
  draw([{ type: "panel", heading: "Two sides", block: { type: "columns", columns: [{ width: null, block: { type: "stack", blocks: [SAME_KEY, SAME_KEY] } }] } }]);
  expect(target.querySelectorAll(".tf-bcol > .tf-bstack > .tf-blk > .tf-vt")).toHaveLength(2);
});
