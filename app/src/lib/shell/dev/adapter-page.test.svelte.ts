/**
 * An adapter page (spec #2719, #2726) through the app's own mount over the whole fake IPC: the fixture installed and
 * three sources of it added, the nav has the page's entry after the built-in sections and before *Link sets* and
 * *Time*, and pressing it draws the fixture's first address read through `page_view`. An address the source could not
 * read draws the page's crumbs and a line that says why; an address the adapter does not know draws its own answer.
 * Crumbs, `Esc`, Back, the theme, the zoom and colour-blind mode work there as on any page. Under `dev/` because only
 * the harness may import the harness (`house-rules.test.ts`).
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { colourBlind } from "../../tf/colour-blind.svelte";
import { zoom } from "../../tf/zoom.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";

/** Every `page_view` the app sent, as `<source> <path>`. */
let read: string[] = [];
let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;

/** The fixture installed from its manifest, with three sources of it: the yard first by id, one with none, one down. */
function withFixture(handlers: Record<string, Handler>): Record<string, Handler> {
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
  const pageView = handlers["page_view"]!;
  return {
    ...handlers,
    page_view: (args) => {
      read.push(`${String(args["sourceId"])} ${(args["address"] as { path: string }).path}`);
      return pageView(args);
    },
  };
}

/** The fake's handlers with the fixture installed, as the test began. */
let installed: Record<string, Handler>;

beforeEach(() => {
  read = [];
  installFakeTauri((installed = withFixture(demoHandlers())));
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  target.remove();
  colourBlind.reset();
  zoom.reset();
  vi.useRealTimers();
  forgetWalk();
  history.replaceState(null, "", location.pathname + location.search);
});

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const shown = () => target.querySelector<HTMLElement>(".tf-kept:not([hidden])");
const navNames = () => [...target.querySelectorAll<HTMLAnchorElement>(".tf-nav a")].map((a) => a.firstChild?.textContent?.trim());
const navEntry = (name: string) => [...target.querySelectorAll<HTMLAnchorElement>(".tf-nav a")].find((a) => a.firstChild?.textContent?.trim() === name);
/** The shown page's breadcrumb, place by place. */
const trail = () => text(shown()?.querySelector("nav.tf-crumbs")).replace(/ Back to .*$/, "").split("›").map((part) => part.trim());
const title = () => text(shown()?.querySelector("h1"));
const escHint = () => text(shown()?.querySelector(".tf-esc"));

async function start(hash: string) {
  location.hash = hash;
  app = mount(App, { target, props: {} });
  await until(() => navEntry("Survey desk") !== undefined, "the page's nav entry never came");
}

test("the page's nav entry stands after the built-in sections and before Link sets and Time, and draws the first address", async () => {
  await start("#/inbox");
  expect(navNames()).toEqual(["Tickets", "Inbox", "Code", "Builds", "Docs", "Secrets", "Monitors", "Assets", "Survey desk", "Link sets", "Time"]);
  expect(navEntry("Survey desk")!.getAttribute("href")).toBe(PAGE);

  navEntry("Survey desk")!.click();
  await until(() => title() === "Yard Failed", "the yard never drew");
  expect(location.hash).toBe(PAGE);
  expect(read).toEqual(["a-yard "]);
  expect(trail()).toEqual(["Survey desk", "Harbour yard"]);
  expect(text(shown()?.querySelector(".tf-sub"))).toBe("39 transfers in 3 lanes over the last 30 minutes");
  expect([...shown()!.querySelectorAll(".tf-item-facts dt")].map(text)).toEqual(["running", "waiting", "failed", "paused", "done"]);
  const book = shown()!.querySelector<HTMLButtonElement>(".tf-acts button")!;
  expect(text(book)).toBe("Book repair");
  expect(book.title, "the adapter's reason for a write it draws disabled").toBe("Pick a transfer to book its repair.");
  expect(text(shown()?.querySelector(".tf-item-text"))).toContain("A transfer takes a step every 10 seconds.");
  expect(navEntry("Survey desk")!.getAttribute("aria-current")).toBe("page");
});

test("an address knobas could not read draws the page's crumbs and a line that says why", async () => {
  await start(`${PAGE}/c-down`);
  await until(() => text(shown()?.querySelector(".tf-cfail")) !== "", "the failure never drew");
  expect(trail()).toEqual(["Survey desk", "Harbour down"]);
  expect(text(shown()?.querySelector(".tf-cfail"))).toBe("Harbour down could not be read: the fixture was told to be unreachable");
  expect(shown()?.querySelector("h1")).toBeNull();
});

test("an address the adapter does not know draws its own answer, and crumbs, Esc and Back walk the page", async () => {
  await start(`${PAGE}/b-quay`);
  await until(() => title() === "Yard Off", "the quay's answer never drew");
  expect(trail()).toEqual(["Survey desk", "Quay"]);

  location.hash = `${PAGE}/a-yard/lane/nowhere`;
  await until(() => title() === "No such place", "the fixture's own answer never drew");
  expect(read.at(-1)).toBe("a-yard lane/nowhere");
  expect(trail()).toEqual(["Survey desk", "Harbour yard", "lane/nowhere"]);
  expect(text(shown()?.querySelector(".tf-sub"))).toBe('The yard has nothing at "lane/nowhere".');
  const source = shown()!.querySelector<HTMLAnchorElement>("nav.tf-crumbs a.tf-crumb")!;
  expect(source.getAttribute("href"), "the source's crumb is its first address").toBe(`${PAGE}/a-yard`);
  expect(escHint()).toBe("Back to Survey desk Esc");

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  await until(() => location.hash === PAGE && title() === "Yard Failed", "Esc never went to the page's first address");

  history.back();
  await until(() => title() === "No such place", "Back never came to the address left");
  expect(location.hash).toBe(`${PAGE}/a-yard/lane/nowhere`);

  shown()!.querySelector<HTMLAnchorElement>("nav.tf-crumbs a.tf-crumb")!.click();
  await until(() => location.hash === `${PAGE}/a-yard` && title() === "Yard Failed", "the source's crumb never led to its first address");
});

test("the theme, the zoom and colour-blind mode reach the page, whose states are drawn in the five tones", async () => {
  await start(PAGE);
  navEntry("Survey desk")!.click();
  await until(() => title() === "Yard Failed", "the yard never drew");
  const chip = () => shown()!.querySelector("h1 .tf-chip")!;
  expect(chip().classList.contains("tf-err")).toBe(true);
  expect([...shown()!.querySelectorAll(".tf-item-facts dd")].map((dd) => [...dd.classList].filter((c) => /^tf-(ok|warn|err)$/.test(c)))).toEqual([[], ["tf-warn"], ["tf-err"], [], []]);
  // The only styles on the page are the lengths the shell sets through the CSSOM: the table's typed widths
  // (`blocks/size.ts`) and its window's room. No colour, and nothing an adapter wrote.
  const styled = new Set([...shown()!.querySelectorAll<HTMLElement>("[style]")].flatMap((el) => [...el.style]));
  expect([...styled].filter((property) => !["--tf-tracks", "padding-top", "padding-bottom"].includes(property)), "no style of the page's own").toEqual([]);

  const before = document.documentElement.getAttribute("data-theme");
  target.querySelector<HTMLButtonElement>("button[aria-label='Toggle colour theme']")!.click();
  await until(() => document.documentElement.getAttribute("data-theme") !== before, "the theme never moved");
  expect(chip().classList.contains("tf-err")).toBe(true);

  const level = zoom.level;
  chip().dispatchEvent(new KeyboardEvent("keydown", { key: "=", metaKey: true, ctrlKey: true, bubbles: true, cancelable: true }));
  await until(() => zoom.level > level, "the zoom key never reached the shell from the page");

  colourBlind.set(true);
  await until(() => colourBlind.on, "colour-blind mode never turned on");
  expect(title()).toBe("Yard Failed");
  expect(chip().classList.contains("tf-err"), "the tone colour-blind mode checks").toBe(true);
});

// -- The table (#2732).

/** The shown page's table: its header's words, and its drawn rows, cell by cell. */
const table = () => shown()!.querySelector<HTMLElement>(".tf-vt")!;
const headers = () => [...table().querySelectorAll("[role=columnheader]")].map(text);
const drawnRows = () => [...table().querySelectorAll<HTMLElement>(".tf-vt-body > [role=row]")];
const cells = (row: HTMLElement) => [...row.querySelectorAll<HTMLElement>("[role=gridcell]")];

/** Noon on the fake's day, in the reader's own zone. */
const NOON = new Date(2026, 11, 1, 12, 0, 0).getTime();

test("the yard lists its transfers in a table, each column said in the shell's words, and a running one counts on", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"], now: NOON });
  await start(PAGE);
  await until(() => shown()?.querySelector(".tf-vt-body [role=row]") != null, "the table never drew");
  expect(headers()).toEqual(["", "Transfer", "Container", "Flow", "Step", "At", "Bay", "Manifest", "Started", "Took"]);
  expect(drawnRows()).toHaveLength(39);
  expect(table().style.getPropertyValue("--tf-tracks"), "the widths are the adapter's typed sizes").toBe(
    "26px minmax(150px, 210px) 128px minmax(0, 1fr) 84px minmax(0, 1fr) 56px 84px 84px 84px",
  );

  const [state, key, container, flow, steps, at, bay, manifest, started, took] = cells(drawnRows()[0]!);
  expect(state!.querySelector("svg")!.getAttribute("aria-label"), "a state is its tone's mark, which says its word").toBe("Running");
  expect(state!.querySelector("svg")!.classList.contains("tf-rg-run")).toBe(true);
  expect([...key!.querySelectorAll(".tf-cut")].map(text), "a key and its second line").toEqual(["reefer-89806319", "Reefer lane"]);
  expect(key!.querySelector(".tf-vt-mono")).not.toBeNull();
  expect(text(container)).toBe("QWRU 1234567");
  expect(container!.querySelector(".tf-vt-mono")).not.toBeNull();
  expect(text(flow)).toBe("Discharge");
  expect(steps!.querySelector("[role=img]")!.getAttribute("aria-label")).toBe("Step 1 of 4");
  expect([...steps!.querySelectorAll("i")].map((i) => i.className), "a mark a step: at, then to come").toEqual(["tf-vt-pip-info", "tf-vt-pip-todo", "tf-vt-pip-todo", "tf-vt-pip-todo"]);
  expect(text(at)).toBe("Berth");
  expect(text(bay)).toBe("1");
  expect(text(manifest), "a size as an artifact's on Builds").toBe("800 B");
  expect(text(started), "an instant as a run's time on Builds").toBe("11:59");
  expect(text(took), "a duration as a run's length on Builds").toBe("20s");

  const right = (cell: HTMLElement | undefined) => cell!.classList.contains("tf-vt-right");
  expect([state, key, container, flow, steps, at, bay, manifest, started, took].map(right), "figures align right").toEqual([false, false, false, false, false, false, true, true, true, true]);
  expect([...table().querySelectorAll("[role=columnheader]")].map((h) => h.classList.contains("tf-vt-right"))).toEqual([false, false, false, false, false, false, true, true, true, true]);

  const done = drawnRows()[3]!;
  expect([...cells(done)[4]!.querySelectorAll("i")].map((i) => i.className), "a finished run's marks all passed").toEqual(["tf-vt-pip-ok", "tf-vt-pip-ok", "tf-vt-pip-ok", "tf-vt-pip-ok"]);
  expect(text(cells(done)[7]), "past a kilobyte").toBe("9.8 KB");
  expect(text(cells(done)[9])).toBe("40s");

  const reads = read.length;
  vi.advanceTimersByTime(65_000);
  await until(() => text(cells(drawnRows()[0]!)[9]) === "1m 25s", "the running transfer's time never counted on");
  expect(text(cells(drawnRows()[3]!)[9]), "an ended one's stays").toBe("40s");
  expect(read.length, "between reads").toBe(reads);
});

/** The fixture installed, its page answering `view` for every address. */
function answering(view: (address: { path: string }) => unknown) {
  installFakeTauri({ ...installed, page_view: (args) => view(args["address"] as { path: string }) });
}

const yardOf = (block: Record<string, unknown>) => ({
  sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [block] }],
  actions: [],
});

const tableOf = (rows: unknown[], fields: Record<string, unknown> = {}) => ({
  type: "table",
  columns: [
    { label: "Transfer", kind: "mono", width: null },
    { label: "Step", kind: "steps", width: null },
  ],
  rows,
  empty: "No transfer started in the last 30 minutes.",
  no_match: null,
  ...fields,
});

test("an empty table and a table with no match each draw the adapter's line", async () => {
  await start(`${PAGE}/b-quay`);
  await until(() => text(shown()?.querySelector(".tf-vt-none")) !== "", "the empty line never drew");
  expect(text(shown()!.querySelector(".tf-vt-none"))).toBe('Its config does not set "lanes": true, so it syncs no lanes and no transfers.');
  expect(shown()!.querySelector(".tf-vt-body")).toBeNull();
  unmount(app!);
  app = undefined;

  answering(() => yardOf(tableOf([], { no_match: "No transfer is in that state right now." })));
  await start(PAGE);
  await until(() => text(shown()?.querySelector(".tf-vt-none")) !== "", "the no-match line never drew");
  expect(text(shown()!.querySelector(".tf-vt-none"))).toBe("No transfer is in that state right now.");
});

test("past ten steps a row draws a bar that fills, with the step it is at beside it", async () => {
  const row = (key: string, step: number, of: number) => ({ key, path: null, cells: [{ type: "mono", text: key }, { type: "steps", step, of, tone: "warn" }] });
  answering(() => yardOf(tableOf([row("ten", 4, 10), row("long", 21, 38)])));
  await start(PAGE);
  await until(() => drawnRows().length === 2, "the rows never drew");
  const [ten, long] = drawnRows().map((r) => cells(r)[1]!);
  expect(ten!.querySelectorAll("i")).toHaveLength(10);
  expect(ten!.querySelector("svg")).toBeNull();
  expect(long!.querySelectorAll("i")).toHaveLength(0);
  expect(text(long)).toBe("step 21 of 38");
  expect(long!.querySelector("svg.tf-vt-prog-warn rect.tf-vt-prog-v")!.getAttribute("width")).toBe(String((100 * 21) / 38));
});

test("with thousands of rows only those near the view are drawn", async () => {
  const rows = Array.from({ length: 5000 }, (_, i) => ({ key: `t-${i}`, path: null, cells: [{ type: "mono", text: `t-${i}` }, null] }));
  answering(() => yardOf(tableOf(rows)));
  await start(PAGE);
  await until(() => drawnRows().length > 0, "the rows never drew");
  expect(drawnRows().length).toBeGreaterThan(5);
  expect(drawnRows().length).toBeLessThan(100);
  expect(text(cells(drawnRows()[0]!)[0])).toBe("t-0");
  expect(table().querySelector<HTMLElement>(".tf-vt-body")!.style.getPropertyValue("padding-bottom"), "the rest hold their room").not.toBe("");
});

// -- A row's address, and J and K (#2733).

const key = (name: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
const rowAddress = (key: string) => `${PAGE}/a-yard/transfer/${key}`;
/** The transfers' keys as the yard's table draws them. */
const KEYS = ["reefer-89806319", "feeder-89806318", "rail-89806317"];

test("a row opens its address on a press and on Enter, J and K step through the list and stop at its ends, and Esc goes back with the row left picked", async () => {
  // The list at the source's own first address, which is not where `Esc` goes from a deeper address of the page.
  const LIST = `${PAGE}/a-yard`;
  await start(LIST);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(drawnRows()[0]!.classList.contains("tf-row"), "a row with an address answers the pointer").toBe(true);

  drawnRows()[0]!.click();
  await until(() => location.hash === rowAddress(KEYS[0]!) && title() === "Discharge QWRU 1234567 Running", "the row's address never opened");
  expect(trail()).toEqual(["Survey desk", "Harbour yard", KEYS[0]]);
  expect([...shown()!.querySelectorAll(".tf-item-facts dt")].map(text)).toEqual(["Lane", "Flow", "Container", "Bay"]);
  expect(escHint(), "Esc goes back to the list").toBe("Back to Survey desk Esc");

  key("k");
  await Promise.resolve();
  expect(location.hash, "K stops at the list's first row").toBe(rowAddress(KEYS[0]!));
  key("j");
  await until(() => location.hash === rowAddress(KEYS[1]!) && title().startsWith("Load "), "J never went to the next row");
  key("j");
  await until(() => location.hash === rowAddress(KEYS[2]!) && title().startsWith("Restow "), "J never went on");
  key("k");
  await until(() => location.hash === rowAddress(KEYS[1]!) && title().startsWith("Load "), "K never went back");
  expect(escHint(), "the list, called as it was when it opened the first row").toBe("Back to Survey desk Esc");

  key("Escape");
  await until(() => location.hash === LIST && drawnRows().length === 39, "Esc never went back to the list");
  await until(() => drawnRows()[1]!.getAttribute("aria-selected") === "true", "the row left was never picked");
  expect(drawnRows().filter((row) => row.getAttribute("aria-selected") === "true")).toHaveLength(1);
  expect(document.activeElement, "the row left holds focus, so the arrows go on from it").toBe(drawnRows()[1]);

  drawnRows()[1]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => location.hash === rowAddress(KEYS[1]!), "Enter never opened the picked row");

  // At the list's last row J stops.
  history.back();
  await until(() => location.hash === LIST && drawnRows().length === 39, "Back never came to the list");
  drawnRows()[38]!.click();
  const last = drawnRows()[38]!.dataset["key"]!;
  await until(() => location.hash === rowAddress(last), "the last row never opened");
  key("j");
  await Promise.resolve();
  expect(location.hash, "J stops at the list's last row").toBe(rowAddress(last));
});

test("the arrows pick a row in the frame after the key, and call nobody", async () => {
  await start(PAGE);
  await until(() => drawnRows().length === 39, "the table never drew");
  const reads = read.length;
  const hash = location.hash;
  expect(drawnRows()[0]!.tabIndex, "Tab reaches the first row").toBe(0);
  drawnRows()[0]!.focus();
  drawnRows()[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  flushSync();
  expect(drawnRows()[1]!.getAttribute("aria-selected")).toBe("true");
  expect(drawnRows()[1]!.classList.contains("tf-vt-picked")).toBe(true);
  expect(document.activeElement).toBe(drawnRows()[1]);
  drawnRows()[1]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true }));
  drawnRows()[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true }));
  flushSync();
  expect(drawnRows()[0]!.getAttribute("aria-selected"), "the first row stops the arrow").toBe("true");
  expect(read.length, "picking reads nothing").toBe(reads);
  expect(location.hash, "picking opens nothing").toBe(hash);
});

test("an address opened another way has no list: J and K do nothing, and Esc goes to the page's first address", async () => {
  await start(rowAddress(KEYS[1]!));
  await until(() => title().startsWith("Load "), "the transfer's address never drew");
  const reads = read.length;
  for (const name of ["j", "k", "b"]) key(name);
  await Promise.resolve();
  expect(location.hash).toBe(rowAddress(KEYS[1]!));
  expect(read.length, "no key reads or opens anything").toBe(reads);
  expect(escHint()).toBe("Back to Survey desk Esc");
});

test("an address left a walk for, reached another way, has no list either", async () => {
  await start(`${PAGE}/a-yard`);
  await until(() => drawnRows().length === 39, "the table never drew");
  drawnRows()[0]!.click();
  await until(() => title() === "Discharge QWRU 1234567 Running", "the row's address never opened");
  // As the launcher or a link opens it: the address of a row on the list, but not by the list.
  location.hash = rowAddress(KEYS[2]!);
  await until(() => title().startsWith("Restow "), "the other address never drew");
  key("k");
  await Promise.resolve();
  expect(location.hash, "K does nothing off the walk").toBe(rowAddress(KEYS[2]!));
  key("Escape");
  await until(() => location.hash === PAGE, "Esc never went to the page's first address, which an address off a walk goes to");
});

test("a row with no address is plain", async () => {
  answering(() => yardOf(tableOf([{ key: "plain", path: null, cells: [{ type: "mono", text: "plain" }, null] }])));
  await start(PAGE);
  await until(() => drawnRows().length === 1, "the row never drew");
  const hash = location.hash;
  expect(drawnRows()[0]!.classList.contains("tf-row")).toBe(false);
  drawnRows()[0]!.click();
  drawnRows()[0]!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await Promise.resolve();
  expect(location.hash).toBe(hash);
});

test("Back and Forward through a walk keep its list, and J and K go on from the row history stepped to", async () => {
  const LIST = `${PAGE}/a-yard`;
  await start(LIST);
  await until(() => drawnRows().length === 39, "the table never drew");
  drawnRows()[0]!.click();
  await until(() => title() === "Discharge QWRU 1234567 Running", "the row's address never opened");
  key("j");
  await until(() => location.hash === rowAddress(KEYS[1]!) && title().startsWith("Load "), "J never went to the next row");

  history.back();
  await until(() => location.hash === rowAddress(KEYS[0]!) && title().startsWith("Discharge "), "Back never came to the first row");
  expect(escHint(), "the first row is still on the list").toBe("Back to Survey desk Esc");
  key("j");
  await until(() => location.hash === rowAddress(KEYS[1]!) && title().startsWith("Load "), "J never went on from the row Back came to");
  key("j");
  await until(() => location.hash === rowAddress(KEYS[2]!) && title().startsWith("Restow "), "J never went on");
});

test("a row's address reached again another way after the walk was left has no list, and the list reached so picks nothing", async () => {
  const LIST = `${PAGE}/a-yard`;
  await start(LIST);
  await until(() => drawnRows().length === 39, "the table never drew");
  drawnRows()[0]!.click();
  await until(() => title() === "Discharge QWRU 1234567 Running", "the row's address never opened");

  // Away from the page, then back to the very row the walk stood at, as the launcher or a link opens it.
  location.hash = "#/inbox";
  await until(() => navEntry("Inbox")?.getAttribute("aria-current") === "page", "the inbox never showed");
  location.hash = rowAddress(KEYS[0]!);
  await until(() => title() === "Discharge QWRU 1234567 Running", "the row's address never drew again");
  key("j");
  await Promise.resolve();
  expect(location.hash, "J does nothing off the walk").toBe(rowAddress(KEYS[0]!));
  expect(escHint(), "Esc goes to the page's first address").toBe("Back to Survey desk Esc");

  location.hash = LIST;
  await until(() => drawnRows().length === 39, "the list never drew again");
  await Promise.resolve();
  flushSync();
  expect(drawnRows().filter((row) => row.getAttribute("aria-selected") === "true"), "nothing picked on a list reached anew").toHaveLength(0);
  expect(document.activeElement === drawnRows()[0], "focus stays where it was").toBe(false);
});

test("the table is a grid that counts all its rows, drawn or not", async () => {
  const rows = Array.from({ length: 5000 }, (_, i) => ({ key: `t-${i}`, path: null, cells: [{ type: "mono", text: `t-${i}` }, null] }));
  answering(() => yardOf(tableOf(rows)));
  await start(PAGE);
  await until(() => drawnRows().length > 0, "the rows never drew");
  expect(table().querySelector("[role=grid]")!.getAttribute("aria-rowcount"), "the header and every row").toBe("5001");
  expect(drawnRows()[0]!.getAttribute("aria-rowindex"), "the first row after the header").toBe("2");
});

test("the list reached by its nav entry from a walk's row ends the walk and picks nothing", async () => {
  await start(PAGE);
  await until(() => drawnRows().length === 39, "the table never drew");
  drawnRows()[2]!.click();
  await until(() => title().startsWith("Restow "), "the row's address never opened");
  navEntry("Survey desk")!.click();
  await until(() => location.hash === PAGE && drawnRows().length === 39, "the nav entry never drew the list");
  await Promise.resolve();
  flushSync();
  expect(drawnRows().filter((row) => row.getAttribute("aria-selected") === "true"), "a nav press is no return to the row").toHaveLength(0);
  expect(document.activeElement === drawnRows()[2]).toBe(false);
});
