/**
 * Nothing moves under the reader (spec #2719, #2745, ADR-0067): an adapter page's table lands each read of the watch by
 * the app's own rule for its lists (`tf/held-order.svelte.ts`), without *Show N new*. Through the app's own mount over
 * the whole fake IPC, on fake timers, with the fixture's yard and an answer that moves between reads: a changed row is
 * redrawn in place and tinted once, new rows join at once while the reader is off the list and wait while the pointer
 * is on it or a row is picked, and a row that left the answer stays until the reader filters again: drawn in its new
 * state where the source still answers it by its key (`page_rows`, #2766), muted where the source no longer knows it.
 * Under `dev/` because only the harness may import the harness.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import type { SourceView, TableRow, ViewBlock } from "../../ipc/entity";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { forgetWatch } from "../../tf/adapter-page/watch.svelte";
import { forgetPaces } from "../../tf/adapter-page/paces.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const YARD = "#/wasm-fixture.survey-desk/a-yard";
const NOON = new Date("2026-12-01T12:00:00Z");
/** The fixture's pace for the yard: one read every 5 s after the last landed. */
const PACE = 5_100;

let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;
/** What the source answers next, from the fixture's own rows: the test moves it between reads. */
let moves: (rows: TableRow[]) => TableRow[] = (rows) => rows;
/** What the source answers by key (#2766), from the fixture's own rows: the test moves it too. */
let knows: (rows: TableRow[]) => TableRow[] = (rows) => rows;
/** The keys of each `page_rows` asked, in order. */
let askedByKey: string[][] = [];
/** The table each `page_rows` named (#2773), in order. */
let askedOfTable: string[] = [];
/** What becomes of the yard's table in each answer: a test may put a second table beside it (#2773). */
let shape: (table: ViewBlock) => ViewBlock = (table) => table;
/** While set, a `page_rows` answers only once it settles: the read by key is out. */
let rowsHeld: Promise<void> | null = null;
/** Whether the source reads no rows by key, as a component built before 1.9.0. */
let rowsNone = false;
/** The rows each `page_catch_up` handed over (#2746). */
let caught: { entity: string; state: string | null }[][] = [];

/** The newest rows the source answers: fewer than a table draws before it windows, so every one is in the DOM. */
const ROWS = 30;

/** Every table of `view` with its newest rows as `moves` says. */
function moved(view: SourceView): SourceView {
  const table = (block: ViewBlock): ViewBlock => (block.type === "table" ? shape({ ...block, rows: moves(block.rows.slice(0, ROWS)) }) : block);
  return { ...view, sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map(table) })) };
}

/** The fixture installed, with the yard's source; `page_view` answers what `moves` makes of the fixture's answer. */
function withFixture(handlers: Record<string, Handler>): Record<string, Handler> {
  const manifest = "/releases/harbour/knobas-adapter.json";
  const preview = handlers["preview_install_adapter"]!({ manifest }) as { confirm_sha256: string };
  handlers["install_adapter"]!({ manifest, sha256: preview.confirm_sha256 });
  handlers["add_source"]!({
    input: { id: "a-yard", display_name: "Harbour yard", config: { lanes: true }, adapter_kind: "wasm-fixture", base_url: "https://yard.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
  });
  const pageView = handlers["page_view"]!;
  const pageHeld = handlers["page_held"]!;
  const pageRows = handlers["page_rows"]!;
  return {
    ...handlers,
    // What knobas holds, or the mirror's draw, has moved with the source.
    page_held: (args) => {
      const held = pageHeld(args) as SourceView | null;
      return held === null ? null : moved(held);
    },
    page_view: (args) => {
      const answer = pageView(args);
      return answer instanceof Promise ? answer.then((view) => moved(view as SourceView)) : moved(answer as SourceView);
    },
    page_rows: (args) => {
      askedByKey.push([...(args["keys"] as string[])]);
      askedOfTable.push(String(args["table"]));
      const answer = () => {
        const rows = rowsNone ? null : (pageRows(args) as TableRow[] | null);
        return rows === null ? null : knows(rows);
      };
      return rowsHeld === null ? answer() : rowsHeld.then(answer);
    },
    page_catch_up: (args) => {
      caught.push(args["rows"] as (typeof caught)[number]);
      return { asked: [], run_in_flight: false };
    },
  };
}

beforeEach(() => {
  moves = (rows) => rows;
  knows = (rows) => rows;
  askedByKey = [];
  askedOfTable = [];
  caught = [];
  shape = (table) => table;
  rowsHeld = null;
  rowsNone = false;
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  target.remove();
  vi.useRealTimers();
  forgetWalk();
  forgetWatch();
  forgetPaces();
  history.replaceState(null, "", location.pathname + location.search);
});

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const shown = () => target.querySelector<HTMLElement>(".tf-kept:not([hidden])");
const table = () => shown()!.querySelector<HTMLElement>(".tf-vt")!;
const drawnRows = () => [...table().querySelectorAll<HTMLElement>(".tf-vt-body > [role=row]")];
const rowKeys = () => drawnRows().map((row) => row.dataset["key"]!);
const rowOf = (key: string) => drawnRows().find((row) => row.dataset["key"] === key)!;
/** The rows drawn tinted: changed or new since the read before. */
const lit = () => drawnRows().filter((row) => /\btf-vt-lit-\d\b/.test(row.className)).map((row) => row.dataset["key"]!);
/** The rows drawn muted: no longer in the source's answer. */
const gone = () => drawnRows().filter((row) => row.classList.contains("tf-vt-gone")).map((row) => row.dataset["key"]!);
const pill = (name: string) => [...shown()!.querySelectorAll<HTMLButtonElement>(".tf-vf .tf-fchips button")].find((b) => text(b).startsWith(name))!;

/** Let `ms` pass on the fake clock, every timer and answer under it run. */
async function pass(ms: number) {
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

/** The source's answer for the yard drawn: every row the fixture answers, none from the mirror's draw left. */
async function start(hash = YARD) {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"], now: NOON });
  installFakeTauri(withFixture(demoHandlers()));
  location.hash = hash;
  app = mount(App, { target, props: {} });
  await until(() => shown()?.querySelector(".tf-vt-body") != null && text(shown()?.querySelector(".tf-heldnote")) === "", "the source's answer never drew");
  await pass(0);
}

/** A row like `like` under another key: a transfer the source did not answer before. */
const fresh = (like: TableRow, key: string): TableRow => ({ ...like, key, path: `transfer/${key}`, entity: `a-yard:${key}` });

function pointer(on: boolean) {
  table().dispatchEvent(new Event(on ? "pointerenter" : "pointerleave"));
  flushSync();
}

test("a row that changed is redrawn in place and tinted once; the rows that did not change are left as drawn", async () => {
  await start();
  const before = rowKeys();
  const changed = before[3]!;
  const node = rowOf(changed);
  expect(lit(), "nothing is tinted on the first draw").toEqual([]);
  moves = (rows) => rows.map((row) => (row.key === changed ? { ...row, cells: row.cells.map((cell) => (cell?.type === "number" ? { type: "number", number: cell.number + 7 } : cell)) } : row));
  await pass(PACE);
  expect(rowKeys(), "no row moved").toEqual(before);
  expect(rowOf(changed), "the same row, redrawn in place").toBe(node);
  expect(lit()).toEqual([changed]);
  const tint = rowOf(changed).className;
  await pass(PACE);
  expect(lit(), "the same answer again tints nothing new").toEqual([changed]);
  expect(rowOf(changed).className, "and does not play the tint again").toBe(tint);
  // jsdom plays no animation, so no tint here ends: as a row windowed out before its tint ended, it is not left to play late.
  await pass(PACE);
  expect(lit(), "a tint unplayed at the read after next is dropped").toEqual([]);
});

test("a read says each row once, and the table says again only the rows it changed: thousands land every few seconds (#2771)", async () => {
  await start();
  const keys = rowKeys();
  const changed = keys[3]!;
  /** Each row's container, a cell no other read or ask carries: a JSON that holds it said that row's cells. */
  const containers = new Map(keys.map((key) => [key, text(rowOf(key).querySelector(".tf-vt-cell.tf-vt-mono"))]));
  expect(new Set(containers.values()).size, "a container names its row").toBe(keys.length);
  // Every answer's rows are new objects, as the bridge hands them.
  const anew = (rows: TableRow[]) => structuredClone(rows);
  moves = anew;
  await pass(PACE);
  const stringify = vi.spyOn(JSON, "stringify");
  /** How many times the landing said each row: the JSONs that hold its container. */
  const saidTimes = () => keys.map((key) => stringify.mock.results.filter((one) => String(one.value ?? "").includes(containers.get(key)!)).length);
  // A transfer still under way counts its seconds on in every answer: the table tells whether that is all that moved.
  const counting = keys.filter((key) => rowOf(key).querySelector(".tf-vt-running") !== null);
  expect(counting.length, "some rows count on, most do not").toBeGreaterThan(0);
  expect(counting).not.toContain(changed);
  const once = (but: string[]) => keys.map((key, n) => (but.includes(key) ? saidTimes()[n]! : 1));
  try {
    await pass(PACE);
    expect(lit(), "the read changed nothing").toEqual([]);
    expect(saidTimes(), "the answer's rows are said once each, to find them unchanged; only the rows counting on again").toEqual(once(counting));
    stringify.mockClear();
    moves = (rows) => anew(rows).map((row) => (row.key === changed ? { ...row, cells: row.cells.map((cell) => (cell?.type === "number" ? { type: "number", number: cell.number + 7 } : cell)) } : row));
    await pass(PACE);
    expect(lit()).toEqual([changed]);
    expect(saidTimes(), "and the changed row again").toEqual(once([...counting, changed]));
    expect(saidTimes()[3], "the table said the changed row to tint it").toBeGreaterThan(1);
  } finally {
    stringify.mockRestore();
  }
});

test("new rows join at once while the pointer is off the list and no row is picked, where they sort, and are tinted", async () => {
  await start();
  const before = rowKeys();
  moves = (rows) => [fresh(rows[0]!, "NEW-1"), fresh(rows[0]!, "NEW-2"), ...rows];
  await pass(PACE);
  expect(rowKeys()).toEqual(["NEW-1", "NEW-2", ...before]);
  expect(lit()).toEqual(["NEW-1", "NEW-2"]);
  expect(shown()!.textContent, "there is nothing to press").not.toMatch(/Show \d+ new|Sort again/);
});

test("while the pointer is on the list new rows wait, and join the moment it leaves; nothing drawn moves meanwhile", async () => {
  await start();
  const before = rowKeys();
  pointer(true);
  moves = (rows) => [fresh(rows[0]!, "NEW-1"), ...rows];
  await pass(PACE);
  await pass(PACE);
  expect(rowKeys(), "they wait").toEqual(before);
  expect(shown()!.textContent).not.toMatch(/Show \d+ new/);
  pointer(false);
  expect(rowKeys(), "off the list, they join").toEqual(["NEW-1", ...before]);
});

test("while a row is picked new rows wait, and join once the reader leaves the list", async () => {
  await start();
  const before = rowKeys();
  const first = drawnRows()[0]!;
  first.focus();
  first.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  flushSync();
  expect(drawnRows()[1]!.getAttribute("aria-selected")).toBe("true");
  moves = (rows) => [fresh(rows[0]!, "NEW-1"), ...rows];
  await pass(PACE);
  expect(rowKeys(), "they wait while a row is picked").toEqual(before);
  pill("Running").focus();
  flushSync();
  expect(rowKeys(), "the reader is off the list: they join").toEqual(["NEW-1", ...before]);
});

test("a pick holds nothing once its page is hidden: back on the page, new rows join while the reader is off the list", async () => {
  await start();
  const before = rowKeys();
  const first = drawnRows()[0]!;
  first.focus();
  first.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  flushSync();
  expect(drawnRows()[1]!.getAttribute("aria-selected")).toBe("true");
  // Away and back by the address, which moves no focus: the browser hides the focused row and sends no `focusout`.
  const page = shown()!;
  location.hash = "#/time";
  await until(() => page.hidden, "the page was never hidden");
  moves = (rows) => [fresh(rows[0]!, "NEW-1"), ...rows];
  location.hash = YARD;
  await until(() => shown() === page, "the page never came back");
  await pass(PACE);
  await pass(PACE);
  expect(rowKeys(), "the reader is off the list: they join").toEqual(["NEW-1", ...before]);
});

test("a row the source no longer knows stays drawn, muted, until the reader filters again; one that comes back is drawn as answered", async () => {
  await start();
  const before = rowKeys();
  const left = before[2]!;
  moves = (rows) => rows.filter((row) => row.key !== left);
  knows = (rows) => rows.filter((row) => row.key !== left);
  await pass(PACE);
  expect(rowKeys(), "it stays where it was").toEqual(before);
  expect(gone()).toEqual([left]);
  await pass(PACE);
  expect(gone(), "read after read").toEqual([left]);

  moves = (rows) => rows;
  await pass(PACE);
  expect(gone(), "answered again: no longer muted").toEqual([]);

  moves = (rows) => rows.filter((row) => row.key !== left);
  await pass(PACE);
  expect(gone()).toEqual([left]);
  pill("Done").click();
  await until(() => location.hash.endsWith("?state=done") && !rowKeys().includes(left), "the filter never sorted again");
  expect(gone()).toEqual([]);
});

/** `row` as a finished transfer: done, its steps all taken, its time no longer counting. */
const done = (row: TableRow): TableRow => ({
  ...row,
  cells: row.cells.map((cell) => (cell?.type === "state" ? { type: "state", word: "done", tone: "ok" } : cell?.type === "duration" ? { ...cell, since: null } : cell)),
});
const stateOf = (key: string) => rowOf(key).querySelector(".tf-vt-state [aria-label]")?.getAttribute("aria-label");

test("a row that stopped matching the filter is drawn in its new state where it was until the reader filters again", async () => {
  await start(`${YARD}?state=running`);
  const before = rowKeys();
  expect(before.length).toBeGreaterThan(1);
  const finished = before[0]!;
  expect(stateOf(finished)).toBe("Running");
  expect(askedByKey, "nothing left out: nothing asked").toEqual([]);
  // The transfer finished: the source's answer under *running* leaves it out, and by its key it is done.
  moves = (rows) => rows.filter((row) => row.key !== finished);
  knows = (rows) => rows.map((row) => (row.key === finished ? done(row) : row));
  await pass(PACE);
  expect(askedByKey, "the rows the answer left out, by key, on the same read").toEqual([[finished]]);
  expect(rowKeys(), "it stays where it was").toEqual(before);
  expect(stateOf(finished), "in its new state").toBe("Done");
  expect(gone(), "the source still knows it: not muted").toEqual([]);
  expect(lit(), "tinted once: the read by key changed it").toEqual([finished]);
  await pass(PACE);
  expect(askedByKey, "asked again each read").toEqual([[finished], [finished]]);
  expect(stateOf(finished)).toBe("Done");
  expect(gone()).toEqual([]);
  // Let go by the source since: muted, as last answered.
  knows = (rows) => rows.filter((row) => row.key !== finished);
  await pass(PACE);
  expect(gone()).toEqual([finished]);
  expect(stateOf(finished), "as the source last answered it").toBe("Done");
  pill("Running").click();
  await until(() => !location.hash.includes("state=") && rowKeys().length > before.length, "unfiltering never drew");
  expect(rowKeys()).not.toContain(finished);
});

test("two tables of one view hold their rows left out apart (#2773): each is asked for by its `id`, and lands in its own table", async () => {
  // A second table under the yard's, named apart, holding the yard's first rows: the fixture knows no table `copy`.
  shape = (table) => {
    if (table.type !== "table") return table;
    const { older: _, ...plain } = table;
    return { type: "stack", blocks: [table, { ...plain, id: "copy", rows: table.rows.slice(0, 3) }] };
  };
  await start(`${YARD}?state=running`);
  const finished = rowKeys()[0]!;
  const copy = () => shown()!.querySelectorAll<HTMLElement>(".tf-vt")[1]!;
  const inCopy = () => copy().querySelector<HTMLElement>(`.tf-vt-body > [role=row][data-key="${CSS.escape(finished)}"]`)!;
  moves = (rows) => rows.filter((row) => row.key !== finished);
  knows = (rows) => rows.map((row) => (row.key === finished ? done(row) : row));
  await pass(PACE);
  expect(askedOfTable.slice().sort(), "one read by key a table, naming it").toEqual(["", "copy"]);
  expect(askedByKey).toEqual([[finished], [finished]]);
  expect(stateOf(finished), "the yard's table: in its new state").toBe("Done");
  expect(gone(), "the yard's table: not muted").toEqual([]);
  expect(inCopy().classList.contains("tf-vt-gone"), "the copy, which the source reads no rows of: muted, as it was").toBe(true);
  expect(inCopy().querySelector(".tf-vt-state [aria-label]")?.getAttribute("aria-label"), "not the yard's answer").toBe("Running");
});

test("a row read by its key goes to the catch-up in its new state, so the mirror, the launcher and the counts follow (#2773, S1)", async () => {
  await start(`${YARD}?state=running`);
  const finished = rowKeys()[0]!;
  const entity = `a-yard:${finished}`;
  await pass(PACE);
  expect(caught.flat(), "drawn by the answer: handed over as running").toContainEqual({ entity, state: "running" });
  moves = (rows) => rows.filter((row) => row.key !== finished);
  knows = (rows) => rows.map((row) => (row.key === finished ? done(row) : row));
  caught = [];
  await pass(PACE);
  expect(stateOf(finished), "read by its key, in its new state").toBe("Done");
  expect(caught.flat(), "and handed over in it, though the answer left it out").toContainEqual({ entity, state: "done" });
});

test("while the read by key is out, a row the answer left out is drawn as it was, not muted", async () => {
  await start(`${YARD}?state=running`);
  const finished = rowKeys()[0]!;
  let answer!: () => void;
  rowsHeld = new Promise((resolve) => (answer = resolve));
  moves = (rows) => rows.filter((row) => row.key !== finished);
  knows = (rows) => rows.map((row) => (row.key === finished ? done(row) : row));
  await pass(PACE);
  expect(askedByKey, "asked, not answered").toEqual([[finished]]);
  expect(gone(), "no muted flash while it is out").toEqual([]);
  expect(stateOf(finished), "drawn as it was").toBe("Running");
  answer();
  await pass(0);
  expect(stateOf(finished), "then in its new state").toBe("Done");
  expect(gone()).toEqual([]);
});

test("a source with no rows by key is asked once: the row left out is muted, and the next one left out at once", async () => {
  await start(`${YARD}?state=running`);
  const [first, second] = rowKeys();
  expect(second).toBeDefined();
  rowsNone = true;
  moves = (rows) => rows.filter((row) => row.key !== first);
  await pass(PACE);
  expect(askedByKey).toEqual([[first]]);
  expect(gone(), "muted, as last answered").toEqual([first]);
  moves = (rows) => rows.filter((row) => row.key !== first && row.key !== second);
  await pass(PACE);
  expect(askedByKey, "not asked again").toEqual([[first]]);
  expect(gone()).toEqual([first, second]);
});
