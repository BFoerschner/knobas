/**
 * A table row's end over a mounted table (#3015, #2900): the buttons that fit and the *…* menu with the rest, the
 * echo as words or as a mark, and the columns that hold still while the reader is on the table. jsdom lays nothing
 * out, so the table is given a width and a letter 10 px; the shell's columns are read from `--tf-row-tracks`.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { TableRow, ViewAction, ViewBlock } from "../../ipc/entity";
import type { EchoSaid } from "../queued.svelte";
import TfBlocks, { type BlockHost } from "./TfBlocks.svelte";

const act = (label: string, fields: Partial<ViewAction> = {}): ViewAction => ({ write_op: "source_action", label, fields: [], confirm: null, primary: false, danger: false, entity: null, values: {}, disabled: null, with_settings: false, line_comments: "none", ...fields });
/** A waiting process's four, as the Orchestra adapter sends them: 148, 88, 68 and 78 px as buttons. */
const FOUR = [act("Skip the step…"), act("Recover"), act("Abort…", { disabled: "It ended a moment ago." }), act("Delete…", { danger: true, confirm: "Delete it?" })];
const row = (key: string, actions: ViewAction[], more: Partial<TableRow> = {}): TableRow => ({ key, path: `p/${key}`, cells: [{ type: "text", text: key }], actions, ...more });

let target: HTMLElement;
let drawn: ReturnType<typeof mount> | null = null;
let width = 0;
const pressed: string[] = [];
let resized: (() => void)[] = [];

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  pressed.length = 0;
  resized = [];
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => width);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation((() => ({ measureText: (text: string) => ({ width: text.length * 10 }) })) as never);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private readonly heard: () => void) {}
      observe(node: Element) {
        if (node.classList.contains("tf-vt")) resized.push(this.heard);
      }
      unobserve() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  if (drawn !== null) unmount(drawn);
  drawn = null;
  target.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Draws a table `px` wide of one 200 px column; the answer returned takes new rows and another address. */
function draw(px: number, rows: TableRow[], host: Partial<BlockHost> = {}) {
  width = px;
  const state = $state({ rows, at: "yard" });
  const props = {
    get blocks(): ViewBlock[] {
      return [{ type: "table", columns: [{ label: "Process", kind: "text", width: { type: "pixels", px: 200 } }], rows: state.rows, empty: "None.", no_match: null }];
    },
    host: {
      hrefOf: (id: string) => `#/entity/${id}`,
      hrefOfPath: (path: string) => `#/page/${path}`,
      place: null,
      viewState: null,
      openRow: () => {},
      leftRow: () => null,
      drawn: () => state.at,
      act: (action: ViewAction) => pressed.push(action.label),
      ...host,
    } as BlockHost,
  };
  drawn = mount(TfBlocks, { target, props });
  flushSync();
  return state;
}

const table = () => target.querySelector<HTMLElement>(".tf-vt")!;
/** The shell's columns after the adapter's, in pixels: the links' and the actions'. */
const ends = () => table().style.getPropertyValue("--tf-row-tracks").split("minmax(0, 1fr)")[1]!.trim();
const acts = (key: string) => target.querySelector<HTMLElement>(`[data-key="${key}"] .tf-vt-acts`)!;
const words = (key: string) => [...acts(key).querySelectorAll<HTMLElement>(".tf-btn")].map((one) => one.textContent);
const more = (key: string) => acts(key).querySelector<HTMLButtonElement>("[aria-haspopup=menu]");
const entries = () => [...document.querySelectorAll<HTMLElement>("[role=menu] [role=menuitem]")];
const key = (on: Element, name: string) => {
  on.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
  flushSync();
};
const pointer = (name: "pointerenter" | "pointerleave") => {
  table().dispatchEvent(new Event(name));
  flushSync();
};

/** What the four need: their buttons, three gaps and the cell's padding, 410 px; the echo *Skip the step queued* is narrower. */
const NEED = 148 + 88 + 68 + 78 + 18 + 20;

test("a row whose actions fit shows them all and no …, in a column no wider than they need", () => {
  draw(1600, [row("a", FOUR), row("b", [act("Recover")])]);
  expect(words("a")).toEqual(["Skip the step", "Recover", "Abort", "Delete"]);
  expect(more("a")).toBeNull();
  expect(ends()).toBe(`${NEED}px`);
});

test("where two buttons' room is left, the first stands and … holds the others in the adapter's order", () => {
  // 200 px for the column, and 240 - 20 for the buttons: the first, and … beside it.
  draw(440, [row("a", FOUR)]);
  expect(words("a")).toEqual(["Skip the step"]);
  expect(more("a")!.getAttribute("aria-label")).toBe("3 more actions");
  more("a")!.click();
  flushSync();
  expect(entries().map((one) => one.firstChild!.textContent)).toEqual(["Recover", "Abort", "Delete"]);
});

test("at the column's least … holds them all, and the links keep their room", () => {
  draw(320, [row("a", FOUR, { links: [{ label: "Log", path: "p/a" }] })]);
  expect(words("a")).toEqual([]);
  expect(more("a")!.getAttribute("aria-label")).toBe("4 actions");
  expect(ends()).toBe("102px 46px");
});

test("a figure that doesn't stand whole isn't painted, in its header or a row, and a text is cut as it is", () => {
  const table = (kind: "duration" | "text"): ViewBlock => ({ type: "table", empty: "None.", no_match: null, rows: [{ key: "a", path: null, cells: [{ type: "text", text: "a" }, kind === "text" ? { type: "text", text: "Warehouse" } : { type: "duration", seconds: 115, since: null }] }], columns: [{ label: "Process", kind: "text", width: { type: "pixels", px: 200 } }, { label: "Took", kind, width: { type: "pixels", px: 68 } }] });
  const unpainted = (kind: "duration" | "text", px: number) => {
    width = px;
    const at = mount(TfBlocks, { target, props: { blocks: [table(kind)], host: { hrefOf: () => "", hrefOfPath: () => null, place: null, viewState: null, openRow: null, leftRow: () => null, act: () => {} } as BlockHost } });
    flushSync();
    const found = [...target.querySelectorAll(".tf-vt-unpainted")].map((cell) => cell.textContent!.trim());
    unmount(at);
    return found;
  };
  expect(unpainted("duration", 240)).toEqual(["Took", "1m 55s"]);
  expect(unpainted("duration", 268)).toEqual([]);
  expect(unpainted("text", 240)).toEqual([]);
  expect(unpainted("duration", 0), "nothing measured yet hides nothing").toEqual([]);
});

test("the menu opens on …, the arrows walk it, and Esc gives the focus back", async () => {
  draw(440, [row("a", FOUR)]);
  more("a")!.focus();
  more("a")!.click();
  flushSync();
  await Promise.resolve();
  expect(document.activeElement?.textContent).toBe("Recover");
  // *Abort* can't be taken now, so the arrow goes past it.
  key(document.activeElement!, "ArrowDown");
  expect(document.activeElement?.textContent).toBe("Delete");
  key(document.activeElement!, "Escape");
  expect(entries()).toEqual([]);
  expect(document.activeElement).toBe(more("a"));
});

test("an entry presses as its button does; one that can't be taken now is drawn off with its reason", () => {
  draw(440, [row("a", FOUR)]);
  more("a")!.click();
  flushSync();
  const [recover, abort, destroy] = entries();
  expect(abort!.getAttribute("aria-disabled")).toBe("true");
  expect(abort!.textContent).toContain("It ended a moment ago.");
  abort!.click();
  expect(pressed).toEqual([]);
  expect([recover, abort, destroy].map((one) => one!.classList.contains("tf-menu-danger"))).toEqual([false, false, true]);
  destroy!.click();
  flushSync();
  expect(pressed).toEqual(["Delete…"]);
  expect(entries(), "a pick closes the menu").toEqual([]);
});

test("a read that gives a row more actions under the pointer moves no column; the column widens as the pointer leaves", () => {
  const state = draw(1600, [row("a", [act("Recover")])]);
  const before = ends();
  pointer("pointerenter");
  state.rows = [row("a", FOUR)];
  flushSync();
  expect(ends()).toBe(before);
  expect(more("a")!.getAttribute("aria-label")).toBe("4 actions");
  pointer("pointerleave");
  expect(ends()).toBe(`${NEED}px`);
  expect(words("a")).toHaveLength(4);
});

test("the column neither narrows nor goes while the address stays drawn, and is reckoned anew at another", () => {
  const state = draw(1600, [row("a", FOUR)]);
  state.rows = [row("a", [])];
  flushSync();
  expect(ends()).toBe(`${NEED}px`);
  state.at = "yard?state=done";
  state.rows = [row("b", [act("Go")])];
  flushSync();
  // *Go queued* as a chip is 90 + 14 px.
  expect(ends()).toBe("124px");
});

test("the first link and the first action wait for the reader to leave, as new rows do", () => {
  const state = draw(1600, [row("a", [])]);
  pointer("pointerenter");
  state.rows = [row("a", [act("Go")], { links: [{ label: "Log", path: "p/a" }] })];
  flushSync();
  expect(ends()).toBe("");
  pointer("pointerleave");
  expect(ends()).toBe("102px 124px");
});

test("a menu that stands keeps the reader on the table, and goes with its row", () => {
  const state = draw(440, [row("a", FOUR), row("b", [act("Go")])]);
  more("a")!.click();
  flushSync();
  state.rows = [row("a", [...FOUR, act("Move")]), row("b", [act("Go")], { links: [{ label: "Log", path: "p/b" }] })];
  flushSync();
  expect(ends(), "no links' column comes under an open menu").toBe("240px");
  expect(entries(), "the menu follows the read").toHaveLength(4);
  key(entries()[0]!, "Escape");
  expect(ends()).toBe("102px 138px");
});

test("a menu closed with the pointer over the table still holds the columns, until the pointer is seen off it", () => {
  const state = draw(1600, [row("a", [act("Go")]), row("b", [act("Go")])]);
  width = 300;
  for (const heard of resized) heard();
  state.rows = [row("a", FOUR), row("b", [act("Go")])];
  flushSync();
  vi.spyOn(table(), "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 300, 200));
  pointer("pointerenter");
  more("a")!.click();
  flushSync();
  // Into the menu, which floats over the table: the table hears the pointer leave.
  table().dispatchEvent(new MouseEvent("pointerleave", { clientX: 150, clientY: 60 }));
  state.rows = [row("a", FOUR), row("b", [act("Go")], { links: [{ label: "Log", path: "p/b" }] })];
  flushSync();
  const before = ends();
  key(entries()[0]!, "Escape");
  expect(ends(), "the pointer is over the table still").toBe(before);
  document.body.dispatchEvent(new MouseEvent("pointermove", { bubbles: true, clientX: 900, clientY: 60 }));
  flushSync();
  expect(ends()).toContain("102px");
});

test("a table emptied by a read keeps its columns for the rows that come next", () => {
  // On an item's detail, whose rows land as they are answered.
  const state = draw(1600, [row("a", FOUR)], { drawn: undefined as never });
  state.rows = [];
  flushSync();
  state.rows = [row("b", [act("Go")])];
  flushSync();
  expect(ends()).toBe(`${NEED}px`);
});

test("a table whose first answer holds no row takes its columns from the first rows, whoever is on it", () => {
  const state = draw(1600, [], { drawn: undefined as never });
  pointer("pointerenter");
  state.rows = [row("b", [act("Go")])];
  flushSync();
  expect(ends()).toBe("124px");
});

test("a window made narrower gives the actions less at once", () => {
  draw(1600, [row("a", FOUR)]);
  width = 440;
  for (const heard of resized) heard();
  flushSync();
  expect(words("a")).toEqual(["Skip the step"]);
  // A page hidden has no width, and keeps the last.
  width = 0;
  for (const heard of resized) heard();
  flushSync();
  expect(words("a")).toEqual(["Skip the step"]);
});

test("an echo is its words where they fit, and else a mark that says them: a dashed ring queued, a whole one sent", () => {
  const said = $state<{ echo: EchoSaid | null }>({ echo: { text: "Recover", state: "queued" } });
  draw(1600, [row("a", FOUR)], { echo: () => said.echo });
  expect(acts("a").textContent?.trim()).toBe("Recover queued");
  expect(more("a")).toBeNull();
  width = 300;
  for (const heard of resized) heard();
  flushSync();
  const mark = () => acts("a").querySelector<HTMLElement>("[role=img]")!;
  expect(acts("a").textContent?.trim()).toBe("");
  expect([mark().title, mark().getAttribute("aria-label")]).toEqual(["Recover queued", "Recover queued"]);
  expect(mark().querySelector("circle")!.hasAttribute("stroke-dasharray")).toBe(true);
  said.echo = { text: "Recover", state: "sent" };
  flushSync();
  expect(mark().title).toBe("Recover sent");
  expect(mark().querySelector("circle")!.hasAttribute("stroke-dasharray")).toBe(false);
});
