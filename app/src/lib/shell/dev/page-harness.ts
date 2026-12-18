/**
 * The harness for the adapter page over the fake backend (spec #2784, #2788): the app's own mount over the whole fake
 * IPC, the fixture installed and three sources of it added, so a test opens the fixture's page at an address, presses,
 * advances the watch under a fake clock, and reads what is drawn. Restored slim from the tests the purge of #2781
 * deleted (`0b9cf5861^:app/src/lib/shell/dev/adapter-page.test.svelte.ts`).
 *
 * A test file calls {@link usePageHarness} once at its top, so each test is unmounted and put back after it; each test
 * then opens the page with {@link openPage}, which installs the fake.
 * The page's data is the fake's (`fake/views/adapter-page.ts`); a test that needs other data passes its own handlers
 * to {@link openPage}.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, vi } from "vitest";

import App from "../../../App.svelte";
import type { NamedValue, PageAddress, SourceView, ValueColumn, ValueWrite, ViewBlock } from "../../ipc/entity";
import type { ValuesView } from "../../ipc/sources";
import { viewStateQuery } from "../../tf/adapter-page/address";
import { colourBlind } from "../../tf/colour-blind.svelte";
import { zoom } from "../../tf/zoom.svelte";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { pageSwitches } from "../../tf/adapter-page/page-switches.svelte";
import { until as waitUntil } from "../test-wait";
import { dialog } from "../test-dom";
import { demoHandlers, installFakeTauri, unfixedValues, type Handler } from "./fake-tauri";
import { attach as attachMoves } from "./fake/moves";

/** The fixture's page, as its nav entry addresses it. */
export const PAGE = "#/wasm-fixture.survey-desk";
/** The yard: the first address of the source whose config sets `"lanes": true`. */
export const YARD = `${PAGE}/a-yard`;
/** Noon on the fake's day, in the reader's own zone. */
export const NOON = new Date(2026, 11, 1, 12, 0, 0).getTime();

export type Handlers = Record<string, Handler>;

/** Every `page_view` the app sent since the page opened, as `<source> <path>`, and `?<view state>` when one is set. */
export const reads: string[] = [];
/** Every write the app queued since the page opened, as the payload `submit_write` or `submit_writes` was handed. */
export const writes: unknown[] = [];
/** Every `submit_writes` since the page opened (#2800): the payloads of one bulk, queued in one command. */
export const bulks: unknown[][] = [];

let target: HTMLDivElement | undefined;
let app: Record<string, unknown> | undefined;

/** The fake's commands with the fixture installed from its manifest and three sources of it: the yard, one with none, one down. */
export function withFixture(handlers: Handlers = demoHandlers()): Handlers {
  const manifest = "/releases/harbour/knobas-adapter.json";
  const preview = handlers["preview_install_adapter"]!({ manifest }) as { confirm_sha256: string };
  handlers["install_adapter"]!({ manifest, sha256: preview.confirm_sha256 });
  const add = (id: string, display_name: string, config: Record<string, unknown>) =>
    handlers["add_source"]!({
      input: { id, display_name, config, adapter_kind: "wasm-fixture", base_url: "https://yard.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
    });
  add("a-yard", "Harbour yard", { lanes: true });
  add("b-quay", "Quay", {});
  add("c-down", "Harbour down", { fault: "unreachable" });
  return handlers;
}

/** `handlers` with every `page_view` written to {@link reads}, and every write to {@link writes} and a bulk to {@link bulks}. */
function counted(handlers: Handlers): Handlers {
  const pageView = handlers["page_view"]!;
  const submit = handlers["submit_write"]!;
  const submitAll = handlers["submit_writes"]!;
  return {
    ...handlers,
    submit_write: (args) => {
      writes.push(args["payload"]);
      return submit(args);
    },
    submit_writes: async (args) => {
      const queued: unknown = await submitAll(args);
      const payloads = args["payloads"] as unknown[];
      writes.push(...payloads);
      bulks.push(payloads);
      return queued;
    },
    page_view: (args) => {
      const address = args["address"] as PageAddress;
      const state = viewStateQuery(address.state);
      reads.push(`${String(args["sourceId"])} ${address.path}${state === "" ? "" : `?${state}`}`);
      return pageView(args);
    },
  };
}

/**
 * Mounts the app at `hash` over the fake with the fixture installed and waits for the page's nav entry. `change` may
 * swap or wrap the fake's commands first (another `page_view` answer, a write that fails).
 */
export async function openPage(hash: string = YARD, change: (handlers: Handlers) => Handlers = (handlers) => handlers): Promise<void> {
  reads.length = 0;
  writes.length = 0;
  bulks.length = 0;
  // The fake queue tells a write's movement on the bridge, queued to sent, as the dev server attaches it.
  attachMoves(installFakeTauri(counted(change(withFixture()))));
  target = document.createElement("div");
  document.body.append(target);
  location.hash = hash;
  app = mount(App, { target, props: {} });
  await until(() => [...target!.querySelectorAll(".tf-nav a")].some((a) => a.firstChild?.textContent?.trim() === "Survey desk"), "the page's nav entry never came");
}

/** The yard under {@link fakeClock}, opened at its address and drawn: its 39 transfers. */
export async function openYard(change?: (handlers: Handlers) => Handlers): Promise<void> {
  fakeClock();
  await openPage(YARD, change);
  await until(() => drawnRows().length === 39, "the table never drew");
}

/** Unmounts the app and puts back what a test of the page dirties. */
export function closePage(): void {
  if (app) unmount(app);
  app = undefined;
  target?.remove();
  target = undefined;
  colourBlind.reset();
  zoom.reset();
  vi.useRealTimers();
  forgetWalk();
  pageSwitches.forget();
  unwatchScrolls();
  // This runner has no `localStorage` (`test-no-storage.ts`); a test that keeps something gives the window its own.
  Object.defineProperty(window, "localStorage", { value: undefined, configurable: true, writable: true });
  history.replaceState(null, "", location.pathname + location.search);
}

const drawnBox = Object.getOwnPropertyDescriptor(Element.prototype, "getBoundingClientRect")!;
const drawnScroll = Object.getOwnPropertyDescriptor(Element.prototype, "scrollIntoView");

/**
 * The list items the app scrolls into view from now on, in order (#2810); the top bar bringing its nav link into view
 * is left out. jsdom lays nothing out and has no
 * `scrollIntoView`, so this gives every element the box of an 800 px window from the top, and every list item one
 * below it (`inView: false`, the default: a trace too long to see whole) or inside it (`inView: true`). Put back by
 * {@link closePage}.
 */
export function watchScrolls({ inView = false }: { inView?: boolean } = {}): Element[] {
  const scrolled: Element[] = [];
  const box = (top: number, bottom: number) => ({ top, bottom, left: 0, right: 1000, x: 0, y: top, width: 1000, height: bottom - top, toJSON: () => ({}) }) as DOMRect;
  Object.defineProperty(Element.prototype, "getBoundingClientRect", {
    configurable: true,
    value(this: Element) {
      return this.tagName === "LI" && !inView ? box(2000, 2020) : this.tagName === "LI" ? box(300, 320) : box(0, 800);
    },
  });
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      if (this.tagName === "LI") scrolled.push(this);
    },
  });
  return scrolled;
}
function unwatchScrolls(): void {
  Object.defineProperty(Element.prototype, "getBoundingClientRect", drawnBox);
  if (drawnScroll) Object.defineProperty(Element.prototype, "scrollIntoView", drawnScroll);
  else delete (Element.prototype as Partial<Element>).scrollIntoView;
}

/** Runs {@link closePage} after each test of the calling file. */
export function usePageHarness(): void {
  afterEach(closePage);
}

/**
 * Fakes the clock from `now`: `Date`, the timeouts and the intervals, so the watch reads only when
 * {@link advanceWatch} moves time. Call it before {@link openPage}, and wait with this file's {@link until}.
 */
export function fakeClock(now: number = NOON): void {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"], now });
}

/** The real `setTimeout`, taken when this file loads, before any test fakes the clock. */
const realSetTimeout = globalThis.setTimeout;

/**
 * Waits for `condition` as `test-wait`'s `until` does, but under {@link fakeClock} the clock stands still while it
 * waits. Vitest's `waitFor`, which that `until` uses, moves a faked clock on by its poll interval at every look (5 ms),
 * so a draw slowed by a loaded machine would let the watch read and the running times count on between two
 * {@link advanceWatch} calls. Here each look runs only the timers already due and the wait itself is on the real clock.
 */
export async function until(
  condition: () => boolean,
  whatWasWaitedFor: string,
  { timeout = 3_000, interval = 5 }: { timeout?: number; interval?: number } = {},
): Promise<void> {
  // The timeouts faked, not only `Date`: `test-setup.ts` pins `Date` for every test, so `vi.isFakeTimers()` always says yes.
  if (globalThis.setTimeout === realSetTimeout) return waitUntil(condition, whatWasWaitedFor, { timeout, interval });
  const start = performance.now();
  for (;;) {
    vi.advanceTimersByTime(0);
    flushSync();
    if (condition()) return;
    if (performance.now() - start >= timeout) throw new Error(`${whatWasWaitedFor} (waited ${timeout} ms with the fake clock held at ${new Date().toISOString()})`);
    await new Promise<void>((resolve) => realSetTimeout(resolve, interval));
  }
}

/** Moves the fake clock on by `ms`, running the watch's reads and the counts on the way, then flushes the draw. */
export async function advanceWatch(ms: number): Promise<void> {
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

// -- Reading what is drawn.

/** An element's words, its whitespace folded. */
export const text = (el: Element | null | undefined): string => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
/** The shown page. */
export const shown = (): HTMLElement | null => target?.querySelector<HTMLElement>(".tf-kept:not([hidden])") ?? null;
/** The shown page's title. */
export const title = (): string => text(shown()?.querySelector("h1"));
/** The shown page's table. */
export const table = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-vt") ?? null;
/** The table's header, column by column, the pick box's left out (#2799). */
export const headers = (): string[] => [...(table()?.querySelectorAll("[role=columnheader]") ?? [])].filter((cell) => cell.querySelector("input[type=checkbox]") === null).map(text);
/** The table's drawn rows. */
export const drawnRows = (): HTMLElement[] => [...(table()?.querySelectorAll<HTMLElement>(".tf-vt-body > [role=row]") ?? [])];
/** A row's cells, its pick box's left out (#2799): the first is the table's first column. */
export const cells = (row: HTMLElement): HTMLElement[] => [...row.querySelectorAll<HTMLElement>("[role=gridcell]")].filter((cell) => cell.querySelector("input[type=checkbox]") === null);
/** A row's pick box (#2799), where its table draws one. */
export const box = (row: HTMLElement | undefined): HTMLInputElement | null => row?.querySelector<HTMLInputElement>("input[type=checkbox]") ?? null;
/** The table header's box, which picks every drawn row. */
export const headBox = (): HTMLInputElement | null => table()?.querySelector<HTMLInputElement>("[role=columnheader] input[type=checkbox]") ?? null;
/** The keys of the drawn rows whose box is ticked, in the table's order. */
export const picked = (): string[] => drawnRows().filter((row) => box(row)?.checked === true).map((row) => lines(cells(row)[1])[0]!);
/** An element's words piece by piece as drawn: each innermost element's words, the empty ones left out (a key cell reads `["reefer-89806319", "Reefer lane"]`). */
export const lines = (el: Element | null | undefined): string[] =>
  [...(el?.querySelectorAll("*") ?? [])].filter((one) => one.childElementCount === 0).map(text).filter((words) => words !== "");
/** The shown page's head: its title, the echo of a write to the address after it, and its actions. */
export const head = (): HTMLElement | null => shown()?.querySelector("h1")?.closest<HTMLElement>("header") ?? null;
/** A row's *Actions* cell, its last: its actions' buttons, or the echo of a write pressed there. */
export const actions = (row: HTMLElement | undefined): HTMLElement | undefined => (row === undefined ? undefined : cells(row).at(-1));
/** The drawn row whose key is `key`. */
export const rowOf = (key: string): HTMLElement | undefined => drawnRows().find((row) => lines(cells(row)[1])[0] === key);
/** The table's bulk bar (#2800), drawn while a row is picked. */
export const bar = (): HTMLElement | null => table()?.querySelector<HTMLElement>("[role=toolbar]") ?? null;
/** The bulk bar's actions, each as its button's words and the words beside it: `Pause 2 (1 left out: …)`. */
export const offers = (): string[] => [...(bar()?.querySelectorAll<HTMLElement>(".tf-vt-offer") ?? [])].map(text);
/** The bulk bar's button whose words start with `words`. */
export function barButton(words: string): HTMLButtonElement {
  const found = [...(bar()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b).startsWith(words));
  if (!found) throw new Error(`no button "${words}" in ${bar() === null ? "no bar" : `the bar: ${text(bar())}`}`);
  return found;
}
/** The shown page's notes (a banner over a table, #2802), each its words and its buttons' words, in page order. */
export const notes = (): { words: string; buttons: string[] }[] =>
  [...(shown()?.querySelectorAll<HTMLElement>(".tf-bnote") ?? [])].map((el) => ({ words: text(el.querySelector(".tf-bnote-t")), buttons: [...el.querySelectorAll("button")].map(text) }));
/** The shown page's problem block (#2793): its words, and its buttons' words; `null` where none is drawn. */
export const problem = (): { words: string; buttons: string[] } | null => {
  const el = shown()?.querySelector<HTMLElement>(".tf-problem");
  return el === null || el === undefined ? null : { words: text(el), buttons: [...el.querySelectorAll("button")].map(text) };
};
export { dialog };
/** The open dialog's paragraphs: what it says. */
export const dialogLines = (): string[] => [...(dialog()?.querySelectorAll("p") ?? [])].map(text);
/** The filter bar's pill buttons. */
const pillButtons = (): HTMLButtonElement[] => [...(shown()?.querySelectorAll<HTMLButtonElement>(".tf-vf .tf-fchips button") ?? [])];
/** The filter bar's pills, as their words and counts, a pressed one marked `*`. */
export const pills = (): string[] =>
  pillButtons().map((b) => `${text(b)}${b.getAttribute("aria-pressed") === "true" ? "*" : ""}`);

/**
 * The shown page's values by step grid (#2862) as a reader reads it: the words of its columns' headers, the one the item
 * stands in marked `*`, and each row as its name, its line where it is local, and the words of its cell in each column. Of
 * a grid wider than its box only the columns drawn are read (#2868), and a line's cell may run on past the last of them. A
 * cell that says the value holds says `holds`, one whose name is gone `gone`, and one before it was set nothing.
 */
export const valuesGrid = Object.assign(
  (): { columns: string[]; rows: { name: string; line: string; cells: string[] }[] } => {
    const grid = valuesGrid.element();
    const headers = [...(grid?.querySelectorAll("thead th") ?? [])];
    const rows = [...(grid?.querySelectorAll("tbody tr") ?? [])].filter((row) => row.querySelector("th")?.getAttribute("scope") === "row");
    return {
      columns: headers.map((header) => `${text(header)}${header.getAttribute("aria-current") === "step" ? "*" : ""}`),
      rows: rows.map((row) => {
        const [name, line] = [...row.querySelector("th")!.children].map(text);
        const cells = [...row.querySelectorAll<HTMLTableCellElement>("td:not([aria-hidden])")];
        return { name: name ?? "", line: line ?? "", cells: cells.flatMap((cell) => Array<string>(cell.colSpan).fill(text(cell))) };
      }),
    };
  },
  {
    element: (): HTMLTableElement | null => shown()?.querySelector<HTMLTableElement>('[aria-label="Values by step"] table') ?? null,
    /** The box that scrolls the grid sideways. */
    scroller: (): HTMLElement => {
      const found = shown()?.querySelector<HTMLElement>('[aria-label="Values by step"]');
      if (!found) throw new Error("no grid is drawn");
      return found;
    },
    /** How many columns the grid says it has to a screen reader, the names' too, however many are drawn (#2868). */
    count: (): number => Number(valuesGrid.element()?.getAttribute("aria-colcount")),
    /** The column each drawn header stands in, as a screen reader counts them. */
    places: (): number[] => [...(valuesGrid.element()?.querySelectorAll("thead th") ?? [])].map((header) => Number(header.getAttribute("aria-colindex"))),
    /** The row of `name`, and its cells' words. */
    row: (name: string): string[] => {
      const found = valuesGrid().rows.find((row) => row.name === name);
      if (found === undefined) throw new Error(`no row ${name} among ${valuesGrid().rows.map((row) => row.name).join(", ")}`);
      return found.cells;
    },
    /** The cell of `name` under the column headed `column`, as drawn. */
    cell: (name: string, column: string): HTMLTableCellElement => {
      const grid = valuesGrid.element();
      const at = Number([...(grid?.querySelectorAll("thead th") ?? [])].find((header) => text(header) === column)?.getAttribute("aria-colindex"));
      const row = [...(grid?.querySelectorAll("tbody tr") ?? [])].find((row) => text(row.querySelector("th")?.children[0]) === name);
      for (const cell of row?.querySelectorAll<HTMLTableCellElement>("td[aria-colindex]") ?? []) {
        const first = Number(cell.getAttribute("aria-colindex"));
        if (at >= first && at < first + cell.colSpan) return cell;
      }
      throw new Error(`no cell of ${name} under ${column}`);
    },
  },
);

/** The shown page's values by step views (#2863): its switch's choices, the pressed one marked `*`, and a press of one. */
export const valuesViews = Object.assign((): string[] => viewButtons().map((b) => `${text(b)}${b.getAttribute("aria-pressed") === "true" ? "*" : ""}`), {
  show: (words: string): void => {
    const found = viewButtons().find((b) => text(b) === words);
    if (!found) throw new Error(`no view "${words}" among ${JSON.stringify(valuesViews())}`);
    press(found);
  },
});
const viewButtons = (): HTMLButtonElement[] => [...(shown()?.querySelectorAll<HTMLButtonElement>('[role=group][aria-label="View"] button') ?? [])];
/** The cells of a table's body, row by row, as words; a group's heading is one cell. */
const tableRows = (table: Element | null | undefined): string[][] => [...(table?.querySelectorAll("tbody tr:not([aria-hidden])") ?? [])].map((row) => [...row.children].map(text));

/**
 * The *At a step* view as a reader reads it (#2863): the columns down its side, the picked one marked `*` and how many
 * writes each holds after it, the picked one's name over the table, and the table's rows under their groups' headings.
 */
export const atStep = Object.assign(
  (): { steps: string[]; title: string; rows: string[][] } => ({
    steps: stepButtons().map((b) => `${[...b.children].filter((part) => !part.matches(".tf-sr")).map(text).filter((words) => words !== "").join(" ")}${b.getAttribute("aria-current") === "true" ? "*" : ""}`),
    title: text(atStep.element()?.querySelector("h3")),
    rows: tableRows(atStep.element()?.querySelector("table")),
  }),
  {
    element: (): HTMLElement | null => stepList()?.parentElement ?? null,
    /** The column picked, as its side names it. */
    picked: (): string => text(stepButtons().find((b) => b.getAttribute("aria-current") === "true")?.children[1]),
    /** The column marked as the one the item stands in, as its side names it; `""` for none. */
    stands: (): string => text(stepButtons().find((b) => text(b).endsWith("where it stands"))?.children[1]),
    /** The side's column `words`, to press. */
    step: (words: string): HTMLButtonElement => {
      const found = stepButtons().find((b) => [...b.children].some((part) => text(part) === words));
      if (!found) throw new Error(`no step "${words}" among ${JSON.stringify(atStep().steps)}`);
      return found;
    },
    /** The box that scrolls the side. */
    side: (): HTMLElement => {
      const found = stepList();
      if (found === null) throw new Error("no step is listed");
      return found;
    },
  },
);
const stepList = (): HTMLElement | null => shown()?.querySelector<HTMLElement>('[role=group][aria-label="Pick a step"]') ?? null;
const stepButtons = (): HTMLButtonElement[] => [...(stepList()?.querySelectorAll<HTMLButtonElement>("button") ?? [])];

/** The folded *Changes* (spec #2939, #2948): a row per step that wrote something, and under an open one its writes. */
const changeRows = (): HTMLElement[] => [...(changes.element()?.querySelectorAll<HTMLElement>("tr.tf-chg-row") ?? [])];
/** What names a pass's row: its label, or where the adapter leaves it unnamed, what knobas says of it, *pass 6* (#2962). */
const passName = (row: HTMLElement): string => text(row.querySelector(".tf-sbs-label")) || text(row.querySelector(".tf-sbs-name"));
/** What names a row of *Changes*: a step's number, or a pass's label, as {@link stepByStep} names its rows; a step with no number by its label. */
const changeName = (row: HTMLElement): string => (row.classList.contains("tf-sbs-pass") ? passName(row) : text(row.children[1]) || text(row.querySelector(".tf-sbs-name")));
/**
 * The folded *Changes*' rows, each its number (the open ones marked `*`), its name with its kind, *Began*, *Took*, and
 * what it set with its counts: `["1*", "Pick Yard pick", "+0 ms", "8 ms", "status, statusIn → 1 = 2"]`.
 */
export const changes = Object.assign(
  (): string[][] => changeRows().map((row) => [...row.querySelectorAll<HTMLElement>(":scope > td, :scope > th")].slice(1).map((cell, at) => `${text(cell)}${at === 0 && row.classList.contains("tf-sbs-on") ? "*" : ""}`)),
  {
    element: (): HTMLTableElement | null => shown()?.querySelector<HTMLTableElement>('table[aria-label="Changes"]') ?? null,
    /** The names of the open rows, in order: a step's number, a pass's label. */
    open: (): string[] => changeRows().filter((row) => row.classList.contains("tf-sbs-on")).map(changeName),
    /** The name of the row the address holds open, where *Changes* lists one: the step or pass `J` and `K` stand on. */
    picked: (): string | null => changeRows().filter((row) => row.classList.contains("tf-chg-picked")).map(changeName)[0] ?? null,
    /** The row of the step numbered `name`, or of the pass labelled so. */
    row: (name: string): HTMLElement => {
      const found = changeRows().find((row) => changeName(row) === name);
      if (found === undefined) throw new Error(`no row ${name} among ${JSON.stringify(changeRows().map(changeName))}`);
      return found;
    },
    /** Presses the *Took* cell of the row named `name`, and waits for the rows open to change. */
    press: async (name: string): Promise<void> => {
      const was = changes.open().join();
      press(changes.row(name).querySelectorAll(":scope > td, :scope > th")[4]!);
      await waitUntil(() => changes.open().join() !== was, `the press on ${name} opened nothing`);
    },
    /**
     * The writes listed under the row named `name`, or under every open row, each its *At*, *What*, *Name*, *Value* and
     * *Before*.
     */
    writes: (name?: string): string[][] => {
      const lists = name === undefined ? [...(changes.element()?.querySelectorAll("tr.tf-chg-open") ?? [])] : [changes.row(name).nextElementSibling].filter((row) => row?.matches("tr.tf-chg-open"));
      return lists.flatMap((list) => [...list!.querySelectorAll("tr.tf-chg-w")].map((row) => [...row.children].map(text)));
    },
    /** Every write drawn, open or not, as a count: what the bar says it shows. */
    says: (): string => text(shown()?.querySelector(".tf-chg-count")),
    /** The switch called `words` on *Changes*' bar: a pill, or a choice of *Everything* and the item's values. */
    switch: (words: string): HTMLElement => {
      const found = [...(shown()?.querySelectorAll<HTMLElement>(".tf-chg-bar label, .tf-chg-bar button") ?? [])].find((one) => text(one) === words);
      if (!found) throw new Error(`no switch "${words}" on Changes`);
      return found;
    },
    /** The name filter's field. */
    field: (): HTMLInputElement => {
      const found = shown()?.querySelector<HTMLInputElement>('input[aria-label="Filter by name"]');
      if (!found) throw new Error("no name filter is drawn");
      return found;
    },
    /** Types `words` into the name filter, which keeps the focus as a reader's typing leaves it. */
    filter: (words: string): void => {
      const field = changes.field();
      field.focus();
      field.value = words;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
    },
  },
);
/** Opens transfer `id`'s *Changes* tab (#2948), `state` set beside its tab, once its rows are drawn. */
export async function openChanges(id: string, state = "", change?: (handlers: Handlers) => Handlers): Promise<void> {
  await openPage(`${YARD}/transfer/${id}?${state === "" ? "" : `${state}&`}tab=changes`, change);
  await waitUntil(() => changes().length > 0, "the changes never drew");
}

/** The shown page's *Step by step* (spec #2939, #2942): a values by step block drawn as a table of folded steps. */
const stepTable = (): HTMLElement | null => shown()?.querySelector<HTMLElement>(".tf-sbs") ?? null;
const stepRowsDrawn = (): HTMLElement[] => [...(stepTable()?.querySelectorAll<HTMLElement>("tr.tf-sbs-row") ?? [])];
/** The cells of a step's row that say it: its number, its name with its kind, *Began*, *Took*. */
const stepCells = (row: HTMLElement): HTMLElement[] => [...row.querySelectorAll<HTMLElement>(":scope > td, :scope > th")].slice(1, 5);
/** What names a row: a step's number, or a pass's label, which a pass's row says in place of a number (#2946). */
const rowName = (row: HTMLElement): string => {
  const number = text(stepCells(row)[0]);
  return row.classList.contains("tf-sbs-pass") ? passName(row) : number;
};
/**
 * *Step by step*'s rows, each its number, its name with its kind, *Began* and *Took*, the open one's number marked `*`.
 * A loop's passes (#2946) are rows too, with no number. The open step's groups ({@link stepByStep.groups}) follow it.
 */
/** A cell's words without the step's lines (#2945), which {@link stepLines} reads. */
const cellWords = (cell: HTMLElement): string => {
  if (cell.querySelector(".tf-sbs-lines") === null) return text(cell);
  const bare = cell.cloneNode(true) as HTMLElement;
  bare.querySelector(".tf-sbs-lines")?.remove();
  return text(bare);
};
export const stepByStep = Object.assign(
  (): string[][] => stepRowsDrawn().map((row) => stepCells(row).map((cell, at) => `${cellWords(cell)}${at === 0 && row.classList.contains("tf-sbs-on") ? "*" : ""}`)),
  {
    element: stepTable,
    /** The number of the open step, or the label of the open pass (#2946); `null` where none is open. */
    open: (): string | null => {
      const row = stepRowsDrawn().find((one) => one.classList.contains("tf-sbs-on"));
      return row === undefined ? null : rowName(row);
    },
    /** The row of the step numbered `number`, or of the pass labelled so (#2946). */
    row: (number: string): HTMLElement => {
      const found = stepRowsDrawn().find((row) => rowName(row) === number);
      if (found === undefined) throw new Error(`no step ${number} among ${JSON.stringify(stepRowsDrawn().map(rowName))}`);
      return found;
    },
    /** The labels of the passes drawn under the open loop, in order (#2946). */
    passes: (): string[] => stepRowsDrawn().filter((row) => row.classList.contains("tf-sbs-pass")).map(rowName),
    /** The names of the rows that show what is under them, as their names' buttons say (`aria-expanded`): open steps and passes. */
    unfolded: (): string[] => stepRowsDrawn().filter((row) => row.querySelector('.tf-sbs-name[aria-expanded="true"]') !== null).map(rowName),
    /**
     * The table's rows in order (#2947): each step by its number, each pass by its label, and what a loop wrote at its own
     * entries, on its row, as `own`. What an open row shows under it is not listed.
     */
    drawn: (): string[] =>
      [...(stepTable()?.querySelectorAll<HTMLElement>("tbody > tr") ?? [])].flatMap((row) => {
        if (row.classList.contains("tf-sbs-own")) return ["own"];
        return row.classList.contains("tf-sbs-row") ? [rowName(row)] : [];
      }),
    /**
     * Where each of the loop's own boxes (#2947) stands, in the order {@link stepByStep.kept} lists them: on the loop's row
     * (`loop`), or among an open pass's groups (`pass`).
     */
    boxes: (): ("loop" | "pass")[] =>
      [...(stepTable()?.querySelectorAll<HTMLElement>(".tf-sbs-kept") ?? [])].map((box) => (box.closest("tr")?.classList.contains("tf-sbs-own") ? "loop" : "pass")),
    /**
     * Presses cell `cell` of the step numbered `number` (1 its name, 2 *Began*, 3 *Took*, 4 its bar), and waits for the
     * address it writes to open or close a step.
     */
    press: async (number: string, cell = 2): Promise<void> => {
      const was = stepByStep.open();
      press(stepByStep.row(number).querySelectorAll(":scope > td, :scope > th")[cell + 1]!);
      await waitUntil(() => stepByStep.open() !== was, `the press on step ${number} opened nothing`);
    },
    /**
     * The loop's own boxes drawn (#2947), in order: on the loop's row before its passes, under an open pass's groups, on
     * the loop's row after its passes. Each its heading with its count, and each row its name and what it says.
     */
    kept: (): { heading: string; values: string[][] }[] =>
      [...(stepTable()?.querySelectorAll<HTMLElement>(".tf-sbs-kept") ?? [])].map((box) => ({
        heading: text(box.querySelector("h4")),
        values: [...box.querySelectorAll<HTMLElement>(".tf-sbs-w")].map((value) => [...value.querySelectorAll<HTMLElement>(":scope > *")].map(text).filter((words) => words !== "")),
      })),
    /** The names drawn lighter in the open step's groups (#2947), each with why: `unit (As in the pass before)`. */
    again: (): string[] => [...(stepTable()?.querySelectorAll<HTMLElement>(".tf-sbs-group .tf-sbs-again > dt") ?? [])].map((name) => `${text(name)} (${name.title})`),
    /**
     * The open step's groups, each its heading with its count, and each value of it as its name, its value and the
     * expression under it, where it has one: `["unit", "C-1", "= $container"]`. A group that holds nothing says so.
     * With `own`, those on an open loop's own row instead, what it wrote at its own entries (#2947).
     */
    groups: (own = false): { heading: string; values: string[][] }[] =>
      [...(stepTable()?.querySelectorAll<HTMLElement>(own ? "tr.tf-sbs-own .tf-sbs-group" : "tr:not(.tf-sbs-own) .tf-sbs-group") ?? [])].map((group) => ({
        heading: text(group.querySelector("h4")),
        values: [...group.querySelectorAll<HTMLElement>(".tf-sbs-w")].map((value) => [...value.querySelectorAll<HTMLElement>(":scope > *")].map(text).filter((words) => words !== "")),
      })),
  },
);

/**
 * *Step by step*'s panel (#2944), `null` where it is hidden: its heading, and each value as its name (with *key* where it
 * is one), what the panel says of it (*since 1 Pick*, *set here*, *not set yet*), its value, and what it was where it is
 * set here.
 */
export const stepPanel = (): { heading: string; values: string[][]; loop: string[][] | null } | null => {
  const panel = stepTable()?.querySelector<HTMLElement>(".tf-sbs-panel");
  if (panel === null || panel === undefined) return null;
  const said = (list: Iterable<HTMLElement>) => [...list].map((one) => [...one.children].map(text));
  const loop = panel.querySelector<HTMLElement>(".tf-sbs-pkept");
  return {
    heading: text(panel.querySelector("header")),
    values: said(panel.querySelectorAll<HTMLElement>(":scope > .tf-sbs-pvalues > li")),
    // The loop's own names, kept by the engine (#2947), after the item's; `null` where no such loop is open.
    loop: loop === null ? null : said(loop.querySelectorAll<HTMLElement>(".tf-sbs-pvalues > li")),
  };
};

/** The headings of *Step by step*'s panel's sections (#2944, #2947), in the order they stand: the item's values first. */
export const stepPanelSections = (): string[] => {
  const panel = shown()?.querySelector<HTMLElement>("aside.tf-sbs-panel");
  return [...(panel?.querySelectorAll<HTMLElement>("h3, h4") ?? [])].map(text);
};

/**
 * What *Step by step*'s row numbered `number` (or the pass labelled so) called (#2945): each chip's words, as its title
 * says them, `→ <href>` after one that leads somewhere.
 */
export const stepCalled = (number: string): string[] =>
  [...stepByStep.row(number).querySelectorAll<HTMLElement>(".tf-sbs-call .tf-cchip")].map((chip) => `${chip.getAttribute("title") ?? ""}${chip instanceof HTMLAnchorElement ? ` → ${chip.getAttribute("href") ?? ""}` : ""}`);

/** The row of *Step by step*'s step numbered `number`'s lines (#2945), a row of its own under it (#2976); `null` for none. */
export const stepLineRow = (number: string): HTMLElement | null => {
  const next = stepByStep.row(number).nextElementSibling;
  return next instanceof HTMLElement && next.classList.contains("tf-sbs-said") ? next : null;
};
/** The lines under *Step by step*'s row numbered `number` (#2945): each its tone and its words, its chips' titles after. */
export const stepLines = (number: string): string[] =>
  [...(stepLineRow(number)?.querySelectorAll<HTMLElement>(".tf-sbs-lines > li") ?? [])].map((line) => `${line.className.replace("tf-sbs-l-", "")}: ${text(line)}`);

/** *Step by step*'s switches (#2944): each pill's words, `*` after one that is on; `.press(words)` flips one. */
export const stepSwitches = Object.assign(
  (): string[] => [...(stepTable()?.querySelectorAll<HTMLElement>(".tf-sbs-bar .tf-fchips button") ?? [])].map((pill) => `${text(pill)}${pill.getAttribute("aria-pressed") === "true" ? "*" : ""}`),
  {
    press: (words: string): void => {
      const pill = [...(stepTable()?.querySelectorAll<HTMLElement>(".tf-sbs-bar .tf-fchips button") ?? [])].find((one) => text(one) === words);
      if (pill === undefined) throw new Error(`no switch ${words} among ${JSON.stringify(stepSwitches())}`);
      press(pill);
    },
  },
);

/**
 * The value dialog (#2973), `null` while it is shut: its title and sub line, its list's heading (`null` where it lists
 * one write and draws no list), each write in order as its step, its time where it has one, and what it says (a value's
 * first words, or how a message stands there), the picked one's step marked `*`, the path the viewer draws and its foot.
 */
export const valueDialog = Object.assign(
  (): { title: string; sub: string; heading: string | null; writes: string[][]; viewing: string | null; foot: string[] } | null => {
    const box = valueDialog.element();
    if (box === null) return null;
    const list = box.querySelector(".tf-vd-list");
    return {
      title: text(box.querySelector("h2")),
      sub: text(box.querySelector(".tf-dsub")),
      heading: list === null ? null : text(list.querySelector("h3")),
      writes: [...box.querySelectorAll<HTMLElement>(".tf-vd-row")].map((row) => {
        const [step, at] = [text(row.querySelector(".tf-vd-step")), row.querySelector(".tf-vd-at")];
        const marked = `${step}${row.getAttribute("aria-current") === "true" ? "*" : ""}`;
        return [marked, ...(at === null ? [] : [text(at)]), text(row.querySelector(".tf-vd-said"))];
      }),
      viewing: box.querySelector(".tf-vd-viewer .tf-fileview header .tf-p")?.textContent ?? null,
      foot: [...box.querySelectorAll<HTMLElement>(".tf-vd-foot > div")].map((fact) => `${text(fact.querySelector("dt"))}: ${text(fact.querySelector("dd"))}`),
    };
  },
  {
    element: (): HTMLElement | null => document.querySelector<HTMLElement>(".tf-dialog.tf-vd"),
    /** Picks the write whose step reads `step` (`*` left out), the `n`th of those that do. */
    pick: (step: string, n = 0): void => {
      const rows = [...(valueDialog.element()?.querySelectorAll<HTMLElement>(".tf-vd-row") ?? [])].filter((row) => text(row.querySelector(".tf-vd-step")) === step);
      if (rows[n] === undefined) throw new Error(`no write at ${step} among ${JSON.stringify(valueDialog()?.writes)}`);
      press(rows[n]);
    },
  },
);

/** The fake with `view` picked on the fixture's page before, and none on another. */
export const viewPicked = (view: ValuesView) => (handlers: Handlers): Handlers => ({
  ...handlers,
  page_values_view: (args: Record<string, unknown>) => (args["page"] === "wasm-fixture:survey-desk" ? view : null),
});
/**
 * `view` with every values by step block's `view` and `pick` dropped (#2942), and everything else 1.16.0 adds too: a
 * column's number, kind and instants, a loop's nested passes (#2946), a step's parameters and the panel's names (#2944), as an
 * adapter before 1.16.0 hands it.
 */
function withoutStepByStep<T>(view: T): T {
  if (view === null || typeof view !== "object") return view;
  for (const section of (unfixedValues(view) as { sections?: { blocks: ViewBlock[] }[] }).sections ?? []) {
    for (const block of section.blocks) {
      if (block.type !== "values_by_step") continue;
      // A loop's passes were columns of their own (#2946); the fixture's `Lash`, a loop of one pass, and its `Seal`, of
      // none, were steps.
      // A tally's unnamed pass (#2962) was labelled by its number.
      const named = (pass: ValueColumn): ValueColumn => {
        if (pass.label !== undefined) return pass;
        const { number, ...rest } = pass;
        return number === undefined ? rest : { ...rest, label: number };
      };
      const flat = block.columns.flatMap(({ loop: _l, passes, ...column }) => (passes === undefined || passes.length === 0 || column.label === "Lash" ? [column] : passes.map(named)));
      block.columns = flat.map(({ number: _n, kind: _k, began: _b, ended: _e, ...column }) => column);
      block.writes = block.writes.filter((write) => write.side === undefined).map(({ expression: _x, ...write }) => write);
      // The panel's names (#2944).
      delete block.keys;
      delete block.unset;
    }
  }
  return view;
}
/** The fake's page with `change` made to every view the page reads and draws held. */
const answering = (change: <T>(view: T) => T) => (handlers: Handlers): Handlers => ({
  ...handlers,
  page_view: async (args: Record<string, unknown>) => change(await handlers["page_view"]!(args)),
  page_held: async (args: Record<string, unknown>) => change(await handlers["page_held"]!(args)),
});
/**
 * The fake's page as an adapter before 1.16.0 draws it (#2942): every values by step block offers the reader's pick
 * among the grid, *At a step* and *Changes*, and carries no parameter, as an older build of the fixture draws *Variables*.
 */
export const pickedViews = answering(withoutStepByStep);
/** The fake's page with its values by step blocks naming no `view` nor `pick`, but all else 1.16.0 adds (#2942). */
export const unfixedViews = answering(unfixedValues);
/** Opens transfer `id`'s *Variables* tab in *Step by step* (#2942), `state` set beside its tab, once its steps are drawn. */
export async function openStepByStep(id: string, state = "", change?: (handlers: Handlers) => Handlers): Promise<void> {
  await openPage(`${YARD}/transfer/${id}?${state === "" ? "" : `${state}&`}tab=variables`, change);
  await waitUntil(() => stepByStep().length > 0, "the steps never drew");
}
/** Opens transfer `id`'s *Variables* tab (#2862) once its values are drawn, as an adapter before 1.16.0 draws it ({@link pickedViews}). */
export async function openVariables(id: string, change: (handlers: Handlers) => Handlers = (handlers) => handlers, older: (handlers: Handlers) => Handlers = pickedViews): Promise<void> {
  await openPage(`${YARD}/transfer/${id}?tab=variables`, (handlers) => change(older(handlers)));
  await waitUntil(() => valuesViews().length === 3, "the values never drew");
}
/** Opens the yard's address `sliding`, each read of it answered by `view`, with view state `state` (`step=2`) where given. */
export async function openSliding(view: () => SourceView, change: (handlers: Handlers) => Handlers = (handlers) => handlers, state = ""): Promise<void> {
  // The fixture's transfers it goes on to draw as before 1.16.0, as the sliding view itself does.
  await openPage(`${YARD}/sliding${state === "" ? "" : `?${state}`}`, (fake) => {
    const handlers = change(pickedViews(fake));
    return { ...handlers, page_view: (args: Record<string, unknown>) => ((args["address"] as { path: string }).path === "sliding" ? view() : handlers["page_view"]!(args)) };
  });
}
/** A write of `name` at `entry`, a second an entry. */
export const wrote = (name: string, entry: number, rest: Partial<ValueWrite>): ValueWrite => ({ name, entry, at: new Date(NOON + entry * 1_000).toISOString(), ...rest });
/** The text a value holds. */
export const said = (words: string) => ({ type: "text" as const, text: words });
/**
 * A running item's values over a window of `many` passes of `entries` entries each, the newest `last`: pass `n`, whose
 * first entry is `first`, wrote `writes(n, first)`, and `before` stood before them.
 */
export function slidingValues(last: number, many: number, entries: number, writes: (n: number, first: number) => ValueWrite[], before: NamedValue[] = []): SourceView {
  const passes = Array.from({ length: many }, (_, n) => last - many + 1 + n);
  const [first, end] = [passes[0]! * entries, (last + 1) * entries - 1];
  return {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "A long one", chip: "running", tone: "info", sub: null, facts: [], actions: [], pace: "2s" },
          {
            type: "values_by_step",
            columns: passes.map((n) => ({ label: String(n), tone: n === last ? "info" : "ok", first: n * entries, last: (n + 1) * entries - 1 })),
            writes: passes.flatMap((n) => writes(n, n * entries)),
            before: { label: `Before entry ${first}`, values: before },
            focus: end,
            window: { first, last: end, total: end + 1 },
          },
        ],
      },
    ],
  };
}
/** The values by step block of `view`, a {@link slidingValues}, with `change` in place of what it has. */
export function withValues(view: SourceView, change: Record<string, unknown>): SourceView {
  Object.assign(view.sections[0]!.blocks[1]!, change);
  return view;
}

/** The segments of the shown page's steps bar (#2792), each its tip and whether a press reaches it (a link, or a step drawn with none). */
export const steps = Object.assign(
  (): { tip: string; pressable: boolean }[] =>
    segments().map((segment) => ({ tip: segment.getAttribute("aria-label") ?? "", pressable: segment.tagName.toLowerCase() === "a" })),
  {
    /** The state each segment is drawn in, from its `tf-<state>` class: `ok`, `err`, `run`, `warn` or `muted`. */
    drawn: (): string[] =>
      segments().map((segment) => [...(segment.querySelector(".tf-sbseg")?.classList ?? [])].find((name) => name !== "tf-sbseg")?.replace(/^tf-/, "") ?? ""),
    /** The steps bar's segment `at`, to press. */
    segment: (at: number): Element => {
      const found = segments()[at];
      if (!found) throw new Error(`no step ${at} among ${JSON.stringify(steps())}`);
      return found;
    },
    /** The words drawn in each segment: the step's name, a loop's with how many passes ran. */
    names: (): string[] => segments().map((segment) => text(segment.querySelector("text"))),
    /** The ticks of the loop drawn as segment `at` (#2865), each what it says, its state as {@link steps.drawn}, and its address (`null`: not pressable). */
    passes: (at: number): { says: string; drawn: string; opens: string | null }[] =>
      passes(at).map((pass) => ({
        says: pass.getAttribute("aria-label") ?? "",
        drawn: [...(pass.querySelector(".tf-sbtick")?.classList ?? [])].find((name) => name !== "tf-sbtick")?.replace(/^tf-/, "") ?? "",
        opens: pass.getAttribute("href"),
      })),
    /** The tick of pass `pass` (from 0) on segment `at`, to press. */
    pass: (at: number, pass: number): Element => {
      const found = passes(at)[pass];
      if (!found) throw new Error(`no pass ${pass} among ${JSON.stringify(steps.passes(at))}`);
      return found;
    },
  },
);
const segments = (): Element[] => [...(shown()?.querySelectorAll('[aria-label="Steps"] > :is(a, [role=img])') ?? [])];
/** A loop's ticks, in the group drawn over its segment. */
const passes = (at: number): Element[] => {
  const over = segments()[at]?.nextElementSibling;
  return over?.getAttribute("role") === "group" ? [...over.querySelectorAll(":scope > :is(a, [role=img])")] : [];
};

/**
 * The shown page's timeline (#2794): its entries as drawn, each its time as said, whether it is a heading, its words
 * (label, text, then each chip's), its chips' addresses, what it changed (#2860: a line each, a local one marked `~`
 * before its name) and whether it is marked as the one the address leads to (`aria-current`, #2810); and its filter
 * (`Show`) with the line beside it.
 */
export const timeline = Object.assign(
  (): { at: string; heading: boolean; words: string[]; opens: (string | null)[]; changes: string[]; marked: boolean }[] =>
    timelineEntries().map((entry) => ({
      at: text(entry.querySelector("time")),
      heading: entry.querySelector("h1, h2, h3, h4, [role=heading]") !== null,
      words: entryWords(entry),
      opens: [...(entry.children[3]?.children ?? [])].map((chip) => chip.getAttribute("href")),
      changes: changesOf(entry).map((change) => `${change.classList.contains("tf-tl-local") ? "~" : ""}${text(change)}`),
      marked: entry.hasAttribute("aria-current") && entry.getAttribute("aria-current") !== "false",
    })),
  {
    /** The words of each entry marked as the one the address leads to (#2810). */
    marked: (): string[][] => timeline().flatMap((entry) => (entry.marked ? [entry.words] : [])),
    /** The filter's choices, the pressed one marked `*`. */
    shows: (): string[] => showButtons().map((b) => `${text(b)}${b.getAttribute("aria-pressed") === "true" ? "*" : ""}`),
    /** The filter's choice `words`, to press. */
    show: (words: string): HTMLButtonElement => {
      const found = showButtons().find((b) => text(b) === words);
      if (!found) throw new Error(`no choice "${words}" among ${JSON.stringify(timeline.shows())}`);
      return found;
    },
    /** The quiet line beside the filter. */
    line: (): string => text(showGroup()?.nextElementSibling),
    /** The drawn entries, as elements: what a read that adds entries must leave in place. */
    elements: (): Element[] => timelineEntries(),
  },
);
/** An entry's label, its own text and each chip's words: its last two parts, the text's chips apart from its words. */
function entryWords(entry: Element): string[] {
  const [label, words] = [entry.children[2], entry.children[3]];
  const own = [...(words?.childNodes ?? [])].filter((node) => node.nodeType === Node.TEXT_NODE).map((node) => node.textContent ?? "");
  return [text(label), own.join("").replace(/\s+/g, " ").trim(), ...[...(words?.children ?? [])].map(text)];
}
/** The lines of what `entry` changed (#2860), as drawn under it. */
export const changesOf = (entry: Element | undefined): HTMLElement[] => [...(entry?.querySelectorAll<HTMLElement>(":scope > ul > li") ?? [])];
const showGroup = (): Element | null => shown()?.querySelector('[role=group][aria-label="Show"]') ?? null;
const showButtons = (): HTMLButtonElement[] => [...(showGroup()?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
const timelineEntries = (): Element[] => [...(showGroup()?.parentElement?.parentElement?.querySelectorAll(":scope > ol > li:not([aria-hidden])") ?? [])];

// -- Pressing.

/** The pill whose words start with `name`. */
export function pill(name: string): HTMLButtonElement {
  const found = pillButtons().find((b) => text(b).startsWith(name));
  if (!found) throw new Error(`no pill "${name}" among ${JSON.stringify(pills())}`);
  return found;
}

/** The shown page's button whose words are `words`. */
export function button(words: string): HTMLButtonElement {
  const found = [...(shown()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === words);
  if (!found) throw new Error(`no button "${words}" on the shown page`);
  return found;
}

/** The open dialog's button whose words are `words`. */
export function dialogButton(words: string): HTMLButtonElement {
  const found = [...(dialog()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b) === words);
  if (!found) throw new Error(`no button "${words}" in ${dialog() === null ? "no dialog" : `the dialog: ${text(dialog())}`}`);
  return found;
}

/**
 * A click on `el`, then the draw flushed. An SVG element (a steps bar's segment) has no `click()`: it gets the event,
 * and an SVG link that nothing cancelled is followed as a browser follows it, which jsdom does not.
 */
export function press(el: Element): void {
  if (el instanceof HTMLElement) el.click();
  else {
    const followed = el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0 }));
    const href = el.tagName.toLowerCase() === "a" ? el.getAttribute("href") : null;
    if (followed && href !== null) location.hash = href;
  }
  flushSync();
}

/** The shown page's select named `name` (its `aria-label`). Throws with the names there when none is. */
function selectNamed(name: string): HTMLSelectElement {
  const all = [...(shown()?.querySelectorAll<HTMLSelectElement>("select") ?? [])];
  const found = all.find((one) => one.getAttribute("aria-label") === name);
  if (!found) throw new Error(`no select "${name}" among ${JSON.stringify(all.map((one) => one.getAttribute("aria-label")))}`);
  return found;
}

/** The words of the shown page's select named `name`: its options, the chosen one marked `*` (#2824). */
export function choice(name: string): string[] {
  const select = selectNamed(name);
  return [...select.options].map((option) => `${text(option)}${option.selected ? "*" : ""}`);
}

/**
 * Picks the option with exactly the words `option` in the shown page's select named `name`, as a reader does (#2824):
 * the select keeps the focus, and fires `input` then `change`, as a browser's does (#2913).
 */
export function choose(name: string, option: string): void {
  const select = selectNamed(name);
  const found = [...select.options].find((one) => text(one) === option);
  if (!found) throw new Error(`no option "${option}" in "${name}": ${JSON.stringify(choice(name))}`);
  select.focus();
  select.value = found.value;
  select.dispatchEvent(new Event("input", { bubbles: true }));
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

/** The shown page's search field: the filter bar's text field (#2824). */
export const searchField = (): HTMLInputElement | null => shown()?.querySelector<HTMLInputElement>(".tf-fbar .tf-fsearch input") ?? null;

/**
 * Types `words` into the shown page's search field in one go (#2824). The field sets its key after its pause
 * (`SEARCH_PAUSE_MS`): under {@link fakeClock}, `advanceWatch` past it. `Enter` would open the one row that matches.
 */
export function typeSearch(words: string): void {
  const field = searchField();
  if (field === null) throw new Error("no search field on the shown page");
  field.focus();
  field.value = words;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

/** A shift-click on `el` (a range of rows' boxes, #2799), then the draw flushed. */
export function shiftPress(el: HTMLElement): void {
  el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, shiftKey: true }));
  flushSync();
}

/** A key pressed on `el`, which has the focus (a row's `x`, #2799): it bubbles to the window as a typed key does. */
export function keyOn(el: HTMLElement, name: string, mods: KeyboardEventInit = {}): void {
  el.focus();
  el.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...mods }));
  flushSync();
}

/** A key pressed on the window, as the shell's keys hear it. */
export function key(name: string, mods: KeyboardEventInit = {}): void {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...mods }));
  flushSync();
}
