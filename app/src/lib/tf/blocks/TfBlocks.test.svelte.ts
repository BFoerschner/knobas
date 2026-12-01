/**
 * The one renderer of a source view's blocks (#2723): given a list of blocks
 * and what a block may ask of where it stands (the address an entity row
 * opens, an action to start), it draws them, and knows nothing of the page it
 * stands on. The item detail is its first user; an adapter page is the next.
 */
import { flushSync, mount, tick, unmount } from "svelte";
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

/** A host on an adapter page (#2726): the page's and the source's names lead, and a path links on the page. */
const ON_PAGE: BlockHost = {
  ...HOST,
  hrefOfPath: (path) => `#/page/yard/${path}`,
  place: { lead: [{ name: "Survey desk" }, { name: "Harbour yard", href: "#/page/yard" }], back: null },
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

/** The breadcrumb's places, in order. */
const trail = () => (target.querySelector("nav.tf-crumbs")?.textContent ?? "").split("›").map((part) => part.trim());

function draw(blocks: ViewBlock[], host: BlockHost = HOST) {
  drawn = mount(TfBlocks, { target, props: { blocks, host } });
  flushSync();
}

test("facts, text, entity rows and a log are drawn in the order given", () => {
  draw([
    { type: "facts", facts: [{ label: "Berth", value: "4", tone: "warn" }] },
    { type: "text", text: "Hoist brake worn.", markdown: false },
    { type: "entities", title: "Cranes", rows: [{ entity_id: null, title: "Crane 4", chip: "Down", tone: "err", meta: "since Monday", url: null }] },
    { type: "log", text: "line 1\nline 2", truncated: false },
  ]);

  expect(target.querySelector("dl dt")?.textContent).toBe("Berth");
  expect(target.querySelector("dl dd")?.textContent).toBe("4");
  expect(target.querySelector("dl dd")?.classList.contains("tf-warn")).toBe(true);
  expect(target.querySelector(".tf-item-text")?.textContent).toBe("Hoist brake worn.");
  expect(target.querySelector("h3")?.textContent).toBe("Cranes");
  expect(target.querySelector("li")?.textContent).toContain("Crane 4");
  expect(target.querySelector("li")?.textContent).toContain("Down");
  expect(target.querySelector("li")?.textContent).toContain("since Monday");
  expect(target.querySelector("pre")?.textContent).toBe("line 1\nline 2");
  const order = [...target.children].map((child) => child.tagName);
  expect(order).toEqual(["DL", "DIV", "H3", "UL", "PRE"]);
});

test("an entity row links to the address its host names for it", () => {
  draw([{ type: "entities", title: null, rows: [{ entity_id: "cranes:4", title: "Crane 4", chip: null, tone: null, meta: null, url: null }] }]);

  expect(target.querySelector("a")?.getAttribute("href")).toBe("#/somewhere/cranes:4");
});

test("pressing an action asks the host to start it, and a disabled one asks nothing", () => {
  const refused = { ...RESTOCK, label: "Scrap", disabled: "Not while in use." };
  draw([{ type: "actions", actions: [RESTOCK, refused] }]);

  const [restock, scrap] = [...target.querySelectorAll<HTMLButtonElement>("button")];
  expect(restock!.textContent?.trim()).toBe("Restock");
  expect(restock!.classList.contains("tf-sm")).toBe(true);
  restock!.click();
  scrap!.click();

  expect(started).toEqual([RESTOCK]);
  expect(scrap!.title).toBe("Not while in use.");
});

test("a page head's crumbs follow its host's place, each linked by its path but the last", () => {
  draw([HEAD], ON_PAGE);

  const crumbs = target.querySelector("nav.tf-crumbs")!;
  expect(trail()).toEqual(["Survey desk", "Harbour yard", "Reefer lane", "reefer-4"]);
  expect([...crumbs.querySelectorAll("a")].map((a) => a.getAttribute("href"))).toEqual(["#/page/yard", "#/page/yard/lane/reefer"]);
  expect(target.querySelector("h1")?.textContent?.replace(/\s+/g, " ").trim()).toBe("Discharge QWRU 1234567 Running");
  expect(target.querySelector("h1 .tf-chip")?.classList.contains("tf-info")).toBe(true);
  expect(target.querySelector(".tf-sub")?.textContent).toBe("Step 3 of 4");
  target.querySelector<HTMLButtonElement>(".tf-acts button")!.click();
  expect(started).toEqual([RESTOCK]);
});

test("on a detail, a page head's places draw unlinked and lead with nothing", () => {
  draw([HEAD]);

  expect(trail()).toEqual(["Reefer lane", "reefer-4"]);
  expect(target.querySelector("nav.tf-crumbs a")).toBeNull();
});

test("a block type it has no drawing for draws the line naming it", () => {
  draw([{ type: "log", text: "x", truncated: false }, { type: "settings", title: null, entity: "e", write_op: "w", values: [] }]);

  expect(target.textContent).toContain("A settings block is drawn on its role's page, not here.");
});

test("on a detail a table draws as on a page, and a filters block, which sets keys a detail has none of, says where it is drawn (#2770, user story 84)", () => {
  draw([
    { type: "table", columns: [{ label: "Key", kind: "mono", width: null }], rows: [{ key: "a", path: null, cells: [{ type: "mono", text: "reefer-1" }] }], empty: "Nothing.", no_match: null },
    { type: "filters", pills: [{ label: "Failed", key: "state", value: "failed", count: 1, tone: "err" }], search: null, range: null, note: null },
  ]);

  expect([...target.querySelectorAll("[role=row][data-key]")].map((row) => row.textContent?.trim())).toEqual(["reefer-1"]);
  expect(target.textContent).toContain("A filters block is drawn on an adapter's page, not here.");
});

test("on a detail a page head's tabs, which set keys a detail has none of, say where they are drawn (#2770, user story 84)", () => {
  draw([{ ...HEAD, tabs: [{ name: "Transfers", key: "tab", value: null }] }]);

  expect(target.querySelector("nav.tf-tabs")).toBeNull();
  expect(target.textContent).toContain("Its tabs are drawn on an adapter's page, not here.");
});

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

test("a table picks the row its host says was left once, as it draws, and a later read keeps the reader's pick", async () => {
  const table = (): ViewBlock => ({
    type: "table",
    columns: [{ label: "Key", kind: "mono", width: null }],
    rows: ["a", "b", "c"].map((key) => ({ key, path: `t/${key}`, cells: [{ type: "mono", text: key }] })),
    empty: "Nothing.",
    no_match: null,
  });
  const props = $state({ blocks: [table()], host: { ...ON_PAGE, openRow: () => {}, leftRow: () => "b" } satisfies BlockHost });
  drawn = mount(TfBlocks, { target, props });
  flushSync();
  await tick();
  const picked = () => [...target.querySelectorAll("[role=row][aria-selected=true]")].map((row) => (row as HTMLElement).dataset["key"]);
  expect(picked(), "the row left").toEqual(["b"]);
  target.querySelector<HTMLElement>("[data-key=b]")!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  flushSync();
  expect(picked()).toEqual(["c"]);

  props.blocks = [table()];
  flushSync();
  await tick();
  expect(picked(), "a new read of the list moves no pick").toEqual(["c"]);
});

test("two tables of one view are each their own (#2773): rows read past the mirror, the rows left out and the row left are asked by the table's `id`", async () => {
  const table = (id: string | undefined, keys: string[]): ViewBlock => ({
    type: "table",
    ...(id === undefined ? {} : { id }),
    columns: [{ label: "Key", kind: "mono", width: null }],
    rows: keys.map((key) => ({ key, path: `t/${key}`, cells: [{ type: "mono", text: key }] })),
    empty: "Nothing.",
    no_match: null,
    older: { more: "Older", start: "The start." },
  });
  const joined: string[] = [];
  const opened: string[] = [];
  const host: BlockHost = {
    ...ON_PAGE,
    drawn: () => "read",
    openRow: (_rows, _at, table) => opened.push(table),
    leftRow: (table) => (table === "steps" ? "b" : null),
    leftOut: { join: (table) => (joined.push(table), () => {}), of: () => undefined },
    older: {
      rows: (table) => [{ key: `${table || "main"}-old`, path: null, cells: [{ type: "mono", text: "old" }] }],
      state: () => "end",
      more: () => {},
    },
  };
  draw([{ type: "side_panel", width: null, panel: table("steps", ["a", "b"]), main: table(undefined, ["b", "c"]) }], host);
  await tick();
  const [panel, main] = [...target.querySelectorAll<HTMLElement>("[role=grid]")];
  const keys = (grid: HTMLElement | undefined) => [...(grid?.querySelectorAll<HTMLElement>("[role=row][data-key]") ?? [])].map((row) => row.dataset["key"]);
  expect(keys(panel), "the panel's own rows, then its older ones").toEqual(["a", "b", "steps-old"]);
  expect(keys(main), "the main table's, then its own older ones").toEqual(["b", "c", "main-old"]);
  expect(joined.sort(), "each table joins by its id").toEqual(["", "steps"]);
  const picked = (grid: HTMLElement | undefined) => [...(grid?.querySelectorAll<HTMLElement>("[role=row][aria-selected=true]") ?? [])].map((row) => row.dataset["key"]);
  expect([picked(panel), picked(main)], "the row left is picked in the table the walk started from, though both hold `b`").toEqual([["b"], []]);
  main!.querySelector<HTMLElement>("[data-key=c]")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  panel!.querySelector<HTMLElement>("[data-key=a]")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  expect(opened, "a row opens naming its table").toEqual(["", "steps"]);
});
