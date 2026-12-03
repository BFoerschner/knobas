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
import type { PageAddress, PageRail, ShownView, SourceView } from "../../ipc/entity";
import { viewStateQuery } from "../../tf/adapter-page/address";
import { holdAhead } from "../../tf/kept-pages.svelte";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { unanswered } from "../../tf/adapter-page/watch.svelte";
import { colourBlind } from "../../tf/colour-blind.svelte";
import { zoom } from "../../tf/zoom.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";

/** Every `page_view` the app sent, as `<source> <path>`, and `?<view state>` after it when one is set. */
let read: string[] = [];
/** Every `page_rail` the app sent, by source. */
let railed: string[] = [];
let target: HTMLDivElement;
/** The fake's commands as each test starts: the fixture installed, `page_view` counted. */
let installed: Record<string, Handler>;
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
  const pageRail = handlers["page_rail"]!;
  return {
    ...handlers,
    page_rail: (args) => {
      railed.push(String(args["sourceId"]));
      return pageRail(args);
    },
    page_view: (args) => {
      const address = args["address"] as PageAddress;
      const state = viewStateQuery(address.state);
      read.push(`${String(args["sourceId"])} ${address.path}${state === "" ? "" : `?${state}`}`);
      return pageView(args);
    },
  };
}

beforeEach(() => {
  read = [];
  railed = [];
  installed = withFixture(demoHandlers());
  installFakeTauri(installed);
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
  // This runner has no `localStorage` (`test-no-storage.ts`); a test that keeps something gives the window its own.
  Object.defineProperty(window, "localStorage", { value: undefined, configurable: true, writable: true });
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
  expect([...shown()!.querySelectorAll(".tf-item-facts dt")].map(text)).toEqual(["running", "waiting", "failed", "paused", "done", "gate"]);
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
  expect([...shown()!.querySelectorAll(".tf-item-facts dd")].map((dd) => [...dd.classList].filter((c) => /^tf-(ok|warn|err)$/.test(c)))).toEqual([[], ["tf-warn"], ["tf-err"], [], [], []]);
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

/** The shown page's tabs, as names, the open one marked `*`. */
const tabs = () => [...(shown()?.querySelectorAll<HTMLAnchorElement>("nav.tf-tabs a") ?? [])].map((a) => `${text(a)}${a.getAttribute("aria-current") === "page" ? "*" : ""}`);
const lanesDrawn = () => [...(shown()?.querySelectorAll(".tf-item-text") ?? [])].some((one) => text(one) === "Reefer lane: a transfer starts every 20 seconds.");
const LANES = `${PAGE}/a-yard?tab=lanes`;

test("a tab is an address: a press changes the address and reads, and Back, a reload and a pasted address restore it (#2729)", async () => {
  await start(PAGE);
  await until(() => title() === "Yard Failed", "the yard never drew");
  expect(tabs()).toEqual(["Transfers*", "Lanes"]);

  shown()!.querySelector<HTMLAnchorElement>("nav.tf-tabs a:nth-child(2)")!.click();
  await until(lanesDrawn, "the Lanes tab never drew");
  expect(location.hash).toBe(LANES);
  expect(read).toEqual(["a-yard ", "a-yard ?tab=lanes"]);
  expect(tabs()).toEqual(["Transfers", "Lanes*"]);

  history.back();
  await until(() => tabs()[0] === "Transfers*" && !lanesDrawn(), "Back never restored the first tab");
  expect(location.hash).toBe(PAGE);

  history.forward();
  await until(lanesDrawn, "Forward never came back to the Lanes tab");
  unmount(app!);
  app = undefined;
  read = [];
  await start(LANES);
  await until(lanesDrawn, "a reload never restored the Lanes tab");
  expect(read).toEqual(["a-yard ?tab=lanes"]);

  location.hash = `${PAGE}/a-yard/nowhere?zz=1&tab=lanes`;
  await until(() => title() === "No such place", "the pasted address never drew");
  expect(read.at(-1), "the shell hands the state as the address holds it").toBe("a-yard nowhere?tab=lanes&zz=1");
  expect([...shown()!.querySelectorAll(".tf-item-facts dt")].map(text), "the source is handed only the key its page names").toEqual(["tab"]);
});

/**
 * The window at `width`, as `(max-width: 900px)` answers it, and every listener told when it crosses: what the shell's
 * arrangements stack below. Put back after each test.
 */
function windowAt(width: number): { resize: (to: number) => void; restore: () => void } {
  const real = window.matchMedia;
  const listeners = new Set<(event: MediaQueryListEvent) => void>();
  let now = width;
  const narrow = () => now <= 900;
  window.matchMedia = ((query: string) => ({
    get matches() {
      return query === "(max-width: 900px)" && narrow();
    },
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: (_: string, listener: (event: MediaQueryListEvent) => void) => query === "(max-width: 900px)" && listeners.add(listener),
    removeEventListener: (_: string, listener: (event: MediaQueryListEvent) => void) => listeners.delete(listener),
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
  return {
    resize: (to) => {
      now = to;
      for (const listener of [...listeners]) listener({ matches: narrow(), media: "(max-width: 900px)" } as MediaQueryListEvent);
    },
    restore: () => (window.matchMedia = real),
  };
}

test("the Lanes tab arranges its blocks on the adapter's typed tracks, and stacks them in reading order on a narrow window (#2731)", async () => {
  const at = windowAt(1440);
  try {
    await start(LANES);
    await until(lanesDrawn, "the Lanes tab never drew");
    const side = shown()!.querySelector<HTMLElement>(".tf-bside")!;
    const columns = shown()!.querySelector<HTMLElement>(".tf-bcols")!;
    expect(side.style.getPropertyValue("--tf-tracks"), "the panel's least and most, then the main block's share").toBe("minmax(180px, 240px) minmax(0, 1fr)");
    expect(columns.style.getPropertyValue("--tf-tracks"), "a fraction, pixels and a wrap width").toBe("minmax(0, 2fr) 180px minmax(160px, 1fr)");
    // Reading order: the panel before the main block, the note over the lanes, the lanes left to right.
    expect([...side.children].map((one) => one.className)).toEqual(["tf-bside-panel", "tf-bside-main"]);
    expect(text(side.querySelector(".tf-bside-panel .tf-item-text"))).toBe("A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes.");
    expect([...columns.querySelectorAll(".tf-bcol")].map((column) => text(column.querySelector(".tf-item-text")).split(":")[0])).toEqual(["Reefer lane", "Feeder lane", "Rail lane"]);
    expect([...columns.querySelectorAll(".tf-bcol")].map((column) => [...column.querySelectorAll(".tf-item-facts dt")].map(text))).toEqual([
      ["running", "waiting", "failed"],
      ["running", "waiting", "failed"],
      ["running", "waiting", "failed"],
    ]);

    // The note: a line in its tone, with the action that answers it, pressed as any of the page's.
    const note = side.querySelector<HTMLElement>(".tf-bside-main .tf-bnote")!;
    expect(text(note.querySelector(".tf-bnote-t"))).toBe("The gate is open: each lane starts a transfer at its own pace.");
    expect([...note.classList].filter((one) => /^tf-(ok|info|warn|err|muted)$/.test(one))).toEqual(["tf-info"]);
    const close = note.querySelector<HTMLButtonElement>(".tf-trail button")!;
    expect(text(close)).toBe("Close the gate");
    close.click();
    flushSync();
    expect(text(target.ownerDocument.querySelector(".tf-pr-dialog"))).toContain("Close the yard's gate? No transfer starts until it is opened again.");
    target.ownerDocument.querySelector<HTMLElement>(".tf-pr-dialog")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    flushSync();

    at.resize(800);
    expect(side.style.getPropertyValue("--tf-tracks"), "narrow: the panel above the main block").toBe("minmax(0, 1fr)");
    expect(columns.style.getPropertyValue("--tf-tracks"), "narrow: the lanes under each other").toBe("minmax(0, 1fr)");
    at.resize(1200);
    expect(columns.style.getPropertyValue("--tf-tracks"), "wide again").toBe("minmax(0, 2fr) 180px minmax(160px, 1fr)");
  } finally {
    at.restore();
  }
});

test("a page opened on a narrow window draws its arrangements stacked from the first frame (#2731)", async () => {
  const at = windowAt(720);
  try {
    await start(LANES);
    await until(lanesDrawn, "the Lanes tab never drew");
    expect([...shown()!.querySelectorAll<HTMLElement>(".tf-bside, .tf-bcols")].map((one) => one.style.getPropertyValue("--tf-tracks"))).toEqual(["minmax(0, 1fr)", "minmax(0, 1fr)"]);
  } finally {
    at.restore();
  }
});

test("a block the renderer does not know draws its fallback line, beside the blocks it knows (#2731)", async () => {
  answering(() => ({
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "Yard", chip: null, tone: null, sub: null, facts: [], actions: [] },
          { type: "stack", blocks: [{ type: "sparkline", points: [1, 2, 3] }, { type: "text", text: "Still drawn.", markdown: false }] },
        ],
      },
    ],
    actions: [],
  }));
  await start(PAGE);
  await until(() => text(shown()?.querySelector(".tf-item-text")) === "Still drawn.", "the page never drew");
  expect(text(shown()!.querySelector(".tf-bstack .tf-item-meta"))).toBe("A sparkline block is drawn on its role's page, not here.");
});

test("the nav entry comes back to the address last stood on, and pressed on the page goes to its first address (#2729)", async () => {
  await start(LANES);
  await until(lanesDrawn, "the Lanes tab never drew");
  const page = shown();

  navEntry("Inbox")!.click();
  await until(() => navEntry("Inbox")!.getAttribute("aria-current") === "page", "Inbox never opened");
  expect(navEntry("Survey desk")!.getAttribute("href")).toBe(LANES);
  navEntry("Survey desk")!.click();
  await until(() => location.hash === LANES && shown() === page, "the entry never came back to the address left");
  expect(lanesDrawn(), "the page was kept open, as it was drawn").toBe(true);
  // Shown again within the pace, the watch's count goes on (#2742): it reads on the return only when the last read is
  // older than the pace (`adapter-watch.test.svelte.ts`).
  expect(read, "shown again within the pace, nothing more is read").toEqual(["a-yard ?tab=lanes"]);

  expect(navEntry("Survey desk")!.getAttribute("href")).toBe(PAGE);
  navEntry("Survey desk")!.click();
  await until(() => location.hash === PAGE && tabs()[0] === "Transfers*", "the entry on the page never went to its first address");
  expect(read.at(-1)).toBe("a-yard ");
});

test("opened ahead of its first press, the page reads only the mirror and sends no request until it is shown (#2729, #2738)", async () => {
  await start("#/inbox");
  holdAhead(PAGE);
  await until(() => target.querySelectorAll(".tf-kept[hidden]").length > 0, "the page was never opened ahead");
  const ahead = () => text(target.querySelector(".tf-kept[hidden] h1"));
  await until(() => ahead() === "Yard Failed", "hidden, the page never drew its address from the mirror");
  expect(text(target.querySelector(".tf-kept[hidden] .tf-heldnote"))).toMatch(/^As of the last sync, /);
  expect(read, "hidden, it asks the source nothing").toEqual([]);

  navEntry("Survey desk")!.click();
  await until(() => title() === "Yard Failed", "the yard never drew");
  expect(read).toEqual(["a-yard "]);
});

/** A read the test lets land when it says, and the address it was asked for. */
interface Held {
  release: () => void;
  fail: () => void;
}

/**
 * The fake with `page_view` held back until the test lets it land (or fail), and `page_held` answering what an earlier
 * session read `hoursAgo` hours ago.
 */
function withHeldBack(hoursAgo: number, change: (view: SourceView) => SourceView = (view) => view, mirror = true) {
  const handlers = installed;
  const pageView = handlers["page_view"]!;
  const pageHeld = handlers["page_held"]!;
  const waiting: Held[] = [];
  installFakeTauri({
    ...handlers,
    page_view: (args) =>
      new Promise((resolve, reject) =>
        waiting.push({
          release: () => resolve(change(pageView(args) as SourceView)),
          fail: () => reject({ code: "unreachable", message: "the fixture was told to be unreachable", source_id: args["sourceId"] }),
        }),
      ),
    page_held: (args) => {
      const held = pageHeld(args) as ShownView | null;
      // `mirror` off: an adapter that draws nothing from the mirror (#2738), so only a read made before is drawn.
      if (held === null || (!mirror && held.drawn === true)) return null;
      return { ...held, held_at: new Date(Date.now() - hoursAgo * 3_600_000).toISOString() };
    },
  });
  // The earlier session's read, which the fake holds.
  pageView({ sourceId: "a-yard", address: { page: "wasm-fixture:survey-desk", path: "", state: { tab: ["lanes"] } } });
  return waiting;
}

const heldNote = () => text(shown()?.querySelector(".tf-heldnote"));

test("an address read before draws at once from its last answer under the held line, and the new one lands where it differs (#2730)", async () => {
  const waiting = withHeldBack(2, (view) => {
    const blocks = view.sections[0]!.blocks.map((block) => (block.type === "page_head" ? { ...block, sub: "40 transfers in 3 lanes over the last 30 minutes" } : block));
    return { ...view, sections: [{ ...view.sections[0]!, blocks }] };
  });
  await start(LANES);
  await until(lanesDrawn, "the held answer never drew while the source was out");
  expect(heldNote()).toBe("As knobas read it 2 h ago. Checking Harbour yard…");
  expect(text(shown()?.querySelector(".tf-sub"))).toBe("39 transfers in 3 lanes over the last 30 minutes");
  const lane = shown()!.querySelector(".tf-item-text")!;
  const touched: MutationRecord[] = [];
  const watch = new MutationObserver((records) => touched.push(...records));
  watch.observe(lane.closest(".tf-panel")!, { subtree: true, childList: true, characterData: true, attributes: true });

  waiting.shift()!.release();
  await until(() => text(shown()?.querySelector(".tf-sub")) === "40 transfers in 3 lanes over the last 30 minutes", "the source's answer never landed");
  touched.push(...watch.takeRecords());
  watch.disconnect();
  expect(shown()!.querySelector(".tf-item-text"), "a block that did not change is the element it was").toBe(lane);
  expect(touched, "and nothing in it was written").toEqual([]);
  expect(heldNote(), "the line's words go, its room stays").toBe("");
  expect(shown()!.querySelector(".tf-heldnote")).not.toBeNull();
});

test("a read that fails behind a held answer keeps the answer and says the failure in the held line (#2730)", async () => {
  const waiting = withHeldBack(3);
  await start(LANES);
  await until(lanesDrawn, "the held answer never drew");
  waiting.shift()!.fail();
  await until(() => heldNote().includes("did not answer"), "the failure was never said");
  expect(heldNote()).toBe("As knobas read it 3 h ago. Harbour yard did not answer: the fixture was told to be unreachable");
  expect(lanesDrawn(), "the answer stays drawn").toBe(true);
  expect(shown()?.querySelector(".tf-cfail")).toBeNull();
});

test("an address never read whose adapter draws nothing from the mirror waits for the source, as before (#2730, #2738)", async () => {
  const waiting = withHeldBack(2, undefined, false);
  await start(PAGE);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(title(), "nothing is held or drawn for the first tab").toBe("");
  waiting.shift()!.release();
  await until(() => title() === "Yard Failed", "the yard never drew");
  expect(heldNote()).toBe("");
});

test("an address never read opens from the mirror at once, as of the last sync, and the source's answer lands over it (#2738)", async () => {
  const waiting = withHeldBack(2);
  await start(PAGE);
  await until(() => title() === "Yard Failed", "the mirror's draw never drew while the source was out");
  expect(heldNote()).toBe("As of the last sync, 2 h ago. Checking Harbour yard…");
  // The fake's mirror keeps every transfer not done and the newest five: fewer rows than the yard holds.
  expect(drawnRows().length).toBeGreaterThan(0);
  expect(drawnRows().length).toBeLessThan(39);
  expect(waiting, "the source is read behind it").toHaveLength(1);

  waiting.shift()!.release();
  await until(() => drawnRows().length === 39, "the source's answer never landed over the draw");
  expect(heldNote(), "the line's words go").toBe("");
});

test("a filter is drawn from the mirror first, then asked of the source (#2738)", async () => {
  await start(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  const waiting = withHeldBack(1);
  pill("Waiting").click();
  await until(() => location.hash === `${YARD}?state=waiting` && waiting.length === 1, "the pill never asked the source");
  await until(() => heldNote().startsWith("As of the last sync"), "the mirror's draw of the pill never drew");
  const words = () => drawnRows().map((row) => row.querySelector("[role=gridcell] svg")?.getAttribute("aria-label"));
  expect(words(), "the mirror's waiting transfers, before the source answers").toEqual(["Waiting", "Waiting"]);
  waiting.shift()!.release();
  await until(() => heldNote() === "", "the source's answer never landed");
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
  // The rows' actions (#2748) take a column of their own at the end, of a fixed width, named for a screen reader only.
  expect(headers()).toEqual(["", "Transfer", "Container", "Flow", "Step", "At", "Bay", "Manifest", "Started", "Took", "Actions"]);
  expect(drawnRows()).toHaveLength(39);
  expect(table().style.getPropertyValue("--tf-tracks"), "the widths are the adapter's typed sizes, then the actions'").toBe(
    "26px minmax(150px, 210px) 128px minmax(0, 1fr) 84px minmax(0, 1fr) 56px 84px 84px 84px 156px",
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
  expect([...table().querySelectorAll("[role=columnheader]")].map((h) => h.classList.contains("tf-vt-right"))).toEqual([false, false, false, false, false, false, true, true, true, true, false]);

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

// -- The filters (#2734).

const YARD = `${PAGE}/a-yard`;
const fbar = () => shown()!.querySelector<HTMLElement>(".tf-vf")!;
/** The pills, as their words and counts, a pressed one marked `*`. */
const pills = () => [...fbar().querySelectorAll<HTMLButtonElement>(".tf-fchips button")].map((b) => `${text(b)}${b.getAttribute("aria-pressed") === "true" ? "*" : ""}`);
const pill = (name: string) => [...fbar().querySelectorAll<HTMLButtonElement>(".tf-fchips button")].find((b) => text(b).startsWith(name))!;
const searchBox = () => fbar().querySelector<HTMLInputElement>(".tf-fsearch input")!;
const rangeBox = () => fbar().querySelector<HTMLSelectElement>(".tf-fsel select")!;
const rowKeys = () => drawnRows().map((row) => row.dataset["key"]);

function typeInto(box: HTMLInputElement, words: string) {
  box.value = words;
  box.dispatchEvent(new Event("input", { bubbles: true }));
}

test("a pill, the search and the range each change the address and read, the fixture answers the narrowed table, and Back and a reload restore it", async () => {
  await start(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  expect(pills()).toEqual(["Running 3", "Waiting 2", "Failed 1", "Paused 1", "Done 32"]);
  expect(searchBox().placeholder).toBe("Find a transfer by its key");
  expect([...rangeBox().options].map((o) => o.text)).toEqual(["Last 30 minutes", "Last 10 minutes", "Last 5 minutes", "Last 2 hours"]);
  expect(text(fbar().querySelector(".tf-vf-note"))).toBe("The search matches a part of a transfer's key.");

  pill("Failed").click();
  await until(() => drawnRows().length === 1, "the failed pill never narrowed the table");
  expect(location.hash).toBe(`${YARD}?state=failed`);
  expect(read.at(-1), "the read is handed the pill's key").toBe("a-yard ?state=failed");
  expect(rowKeys()).toEqual(["rail-89806311"]);
  pill("Waiting").click();
  await until(() => drawnRows().length === 3, "a second pill never joined the first");
  expect(location.hash, "several pills are on at once").toBe(`${YARD}?state=failed&state=waiting`);
  expect(pills().filter((one) => one.endsWith("*"))).toEqual(["Waiting 2*", "Failed 1*"]);

  rangeBox().value = "5m";
  rangeBox().dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => location.hash === `${YARD}?range=5m&state=failed&state=waiting`, "the range never changed the address");
  await until(() => drawnRows().length === 1, "the range never narrowed the table");
  expect(read.at(-1)).toBe("a-yard ?range=5m&state=failed&state=waiting");
  expect(pills(), "the pills count what the range holds").toEqual(["Running 3", "Waiting 1*", "Failed 0*", "Paused 0", "Done 3"]);

  history.back();
  await until(() => drawnRows().length === 3 && rangeBox().value === "" && pills()[1] === "Waiting 2*", "Back never restored the range");
  history.back();
  await until(() => location.hash === `${YARD}?state=failed` && pills().filter((one) => one.endsWith("*")).join() === "Failed 1*", "Back never restored one pill");
  expect(drawnRows()).toHaveLength(1);

  typeInto(searchBox(), "reefer");
  await until(() => location.hash === `${YARD}?q=reefer&state=failed`, "the search never changed the address after its pause");
  await until(() => text(shown()?.querySelector(".tf-vt-none")) !== "", "the narrowed answer never drew");
  expect(read.at(-1)).toBe("a-yard ?q=reefer&state=failed");
  expect(text(shown()!.querySelector(".tf-vt-none")), "the adapter's words: the whole range was searched").toBe(
    "Searched every transfer of the last 30 minutes: none matches.",
  );

  unmount(app!);
  app = undefined;
  read = [];
  await start(`${YARD}?q=reefer&state=failed`);
  await until(() => text(shown()?.querySelector(".tf-vt-none")) !== "", "a reload never restored the narrowed table");
  expect(read).toEqual(["a-yard ?q=reefer&state=failed"]);
  expect(searchBox().value).toBe("reefer");
  expect(pills().filter((one) => one.endsWith("*")), "the pills count the reefer transfers").toEqual(["Failed 0*"]);
});

test("the words typed in one go are one step back, and Back puts the field's words back", async () => {
  await start(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  searchBox().focus();
  typeInto(searchBox(), "ree");
  await until(() => location.hash === `${YARD}?q=ree`, "the first words never reached the address");
  typeInto(searchBox(), "reefer-8980631");
  await until(() => location.hash === `${YARD}?q=reefer-8980631`, "the later words never reached the address");
  await until(() => drawnRows().length === 4, "the search never narrowed the table");
  expect(document.activeElement, "the field keeps focus while the answers land").toBe(searchBox());
  history.back();
  await until(() => location.hash === YARD && drawnRows().length === 39, "Back never left the search");
  expect(searchBox().value, "the field says what the address holds").toBe("");
});

test("/ outside a field goes to the search; Enter with one match opens it, and with several picks the first", async () => {
  await start(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  (document.activeElement as HTMLElement | null)?.blur();
  const slash = new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true });
  document.body.dispatchEvent(slash);
  expect(slash.defaultPrevented, "the page took the key, so the launcher does not open").toBe(true);
  expect(document.activeElement).toBe(searchBox());
  expect(target.querySelector(".tf-launcher, [role=dialog]"), "no launcher over the page").toBeNull();

  typeInto(searchBox(), "reefer");
  searchBox().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => location.hash === `${YARD}?q=reefer` && drawnRows().length === 13, "Enter never searched");
  await until(() => drawnRows()[0]!.getAttribute("aria-selected") === "true", "the first of several was never picked");
  expect(document.activeElement, "the arrows go on from it").toBe(drawnRows()[0]);
  expect(location.hash, "several rows: nothing opens").toBe(`${YARD}?q=reefer`);

  searchBox().focus();
  typeInto(searchBox(), "89806311");
  searchBox().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => location.hash === rowAddress("rail-89806311"), "Enter never opened the one match");
  await until(() => title().startsWith("Discharge") || title().startsWith("Load") || title().startsWith("Restow"), "the match never drew");
});

test("an Enter whose answer never drew before another address was read acts on no later visit of its address", async () => {
  await start(YARD);
  await until(() => drawnRows().length === 39, "the table never drew");
  // An adapter that draws nothing from the mirror: Enter's address has nothing drawn until the source answers.
  const waiting = withHeldBack(1, undefined, false);
  searchBox().focus();
  typeInto(searchBox(), "reefer");
  searchBox().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => location.hash === `${YARD}?q=reefer` && waiting.length === 1, "Enter never asked");
  pill("Failed").click();
  await until(() => location.hash === `${YARD}?q=reefer&state=failed` && waiting.length === 2, "the pill never asked");
  while (waiting.length > 0) waiting.shift()!.release();
  await until(() => text(shown()).includes("none matches"), "the pill's answer never drew");
  (document.activeElement as HTMLElement | null)?.blur();

  history.back();
  await until(() => location.hash === `${YARD}?q=reefer` && waiting.length > 0, "Back never asked");
  while (waiting.length > 0) waiting.shift()!.release();
  await until(() => drawnRows().length === 13, "the words' answer never drew");
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(drawnRows().some((row) => row.getAttribute("aria-selected") === "true"), "no row picked for an Enter left behind").toBe(false);
  expect(location.hash).toBe(`${YARD}?q=reefer`);
});

// -- Rows past what the mirror keeps (#2747).

/** How many rows the shown table holds, drawn or not: its grid's row count less the header's. */
const tableRows = () => Number(table().querySelector("[role=grid]")!.getAttribute("aria-rowcount")) - 1;
const olderLine = () => text(table().querySelector(".tf-older"));

test("rows past the table are read from the source a page at a time as the reader reaches its end, until the start of its history (#2747)", async () => {
  const asked: string[] = [];
  const pageOlder = installed["page_older"]!;
  installFakeTauri({
    ...installed,
    page_older: (args) => {
      asked.push(String(args["before"]));
      return pageOlder(args);
    },
  });
  await start(`${YARD}?range=2h`);
  await until(() => tableRows() === 39 && olderLine() === "Older transfers", "the table never offered its older rows");
  const last = rowKeys().at(-1);
  table().querySelector<HTMLButtonElement>(".tf-older button")!.click();
  await until(() => tableRows() === 89, "the next rows never joined");
  expect(asked, "read before the table's last row").toEqual([last]);
  table().querySelector<HTMLButtonElement>(".tf-older button")!.click();
  await until(() => tableRows() === 139, "the rows after them never joined");
  table().querySelector<HTMLButtonElement>(".tf-older button")!.click();
  await until(() => olderLine() === "The start of the yard's log.", "the start of the history was never said");
  expect(tableRows(), "the yard's 39 and the log's 121 older").toBe(160);
  expect(asked).toHaveLength(3);
});

test("rows past the table join it on an address with no held answer, whose table draws first from the source's answer (#2775)", async () => {
  // The table's first draw is the source's answer: the table reads its older rows before any were asked for, and the
  // rows read later must reach it all the same.
  installFakeTauri({ ...installed, page_held: () => null });
  await start(`${YARD}?range=2h`);
  await until(() => tableRows() === 39 && olderLine() === "Older transfers", "the table never offered its older rows");
  table().querySelector<HTMLButtonElement>(".tf-older button")!.click();
  await until(() => tableRows() === 89, "the next rows never joined");
});

/** A browser's observer, whose every mark is in view as soon as it is watched; the real one back when called. */
function inView(): () => void {
  const real = globalThis.IntersectionObserver;
  class InView {
    constructor(private readonly seen: IntersectionObserverCallback) {}
    observe(target: Element) {
      this.seen([{ isIntersecting: true, target } as IntersectionObserverEntry], this as unknown as IntersectionObserver);
    }
    unobserve() {}
    disconnect() {}
    takeRecords() {
      return [];
    }
  }
  Object.defineProperty(globalThis, "IntersectionObserver", { value: InView, configurable: true, writable: true });
  return () => Object.defineProperty(globalThis, "IntersectionObserver", { value: real, configurable: true, writable: true });
}

test("a table drawn from the mirror reads nothing past it until the source's answer has landed (#2738, #2747)", async () => {
  const asked: string[] = [];
  const pageOlder = installed["page_older"]!;
  installed = {
    ...installed,
    page_older: (args) => {
      asked.push(String(args["before"]));
      return pageOlder(args);
    },
  };
  const waiting = withHeldBack(2);
  const restore = inView();
  try {
    await start(`${YARD}?range=2h`);
    await until(() => heldNote().startsWith("As of the last sync"), "the mirror's draw never drew");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(asked, "nothing read past the mirror's few rows").toEqual([]);
    expect(olderLine(), "no press offered under a draw").toBe("");
    waiting.shift()!.release();
    await until(() => asked.length === 1, "the source's table never read past its end");
  } finally {
    restore();
  }
});

test("a search reaching past the yard asks the source as its end comes into view, and its rows join under the table's and open their address (#2747)", async () => {
  const restore = inView();
  try {
    await start(`${YARD}?q=rail&range=2h&state=failed`);
    await until(() => olderLine() === "The start of the yard's log.", "the search was never asked of the source");
    const keys = rowKeys();
    expect(keys.length, "the yard's failed rail transfer and the log's").toBeGreaterThan(1);
    expect(keys.every((key) => key?.startsWith("rail-")), "narrowed as the table is").toBe(true);
    const fromLog = drawnRows().at(-1)!;
    fromLog.click();
    await until(() => location.hash === `${YARD}/transfer/${fromLog.dataset["key"]}`, "the row never opened its address");
    await until(() => title() !== "", "the transfer never drew");
    expect(title()).not.toMatch(/^No such transfer/);
  } finally {
    restore();
  }
});

// -- The rail (#2735).

/** The shown page's rail, line by line, indented by depth, the picked row marked `*`. */
const railText = () =>
  [...(shown()?.querySelectorAll<HTMLElement>(".tf-prl .tf-pl-rows > *") ?? [])].map((line) => {
    if (line.tagName === "P") return `  (${text(line)})`;
    const depth = Number(/tf-d(\d)/.exec(line.className)?.[1] ?? 0);
    return `${"  ".repeat(depth)}${text(line.querySelector(".tf-prl-nm"))}${line.getAttribute("aria-current") === "true" ? "*" : ""}`;
  });
const railRow = (name: string) => [...shown()!.querySelectorAll<HTMLElement>(".tf-prl-row")].find((row) => text(row.querySelector(".tf-prl-nm")) === name)!;

test("the rail stacks every source into one tree, named from Settings, and a row picks the scope the table lists", async () => {
  await start(YARD);
  await until(() => railText().includes("    Rail lane"), "the rail never drew");
  await until(() => railText().length === 8, "every source's rail never landed");
  expect(railText()).toEqual([
    "Harbour yard*",
    "  Lanes",
    "    Reefer lane",
    "    Feeder lane",
    "    Rail lane",
    "Quay",
    "Harbour down",
    "  (Did not answer: the fixture was told to be unreachable)",
  ]);
  expect(railed.sort(), "each source's rail is its own read").toEqual(["a-yard", "b-quay", "c-down"]);
  expect(shown()!.querySelector(".tf-prl")!.getAttribute("aria-label")).toBe("Survey desk");

  railRow("Rail lane").querySelector<HTMLAnchorElement>("a")!.click();
  await until(() => location.hash === `${YARD}?scope=rail`, "the row never changed the address");
  await until(() => drawnRows().length === 13, "the table never listed the scope");
  expect(read.at(-1), "the scope is handed to the read").toBe("a-yard ?scope=rail");
  expect(rowKeys().every((key) => key!.startsWith("rail-")), "only the lane's transfers").toBe(true);
  expect(railText().filter((line) => line.endsWith("*"))).toEqual(["    Rail lane*"]);

  railRow("Lanes").querySelector<HTMLAnchorElement>("a")!.click();
  await until(() => lanesDrawn(), "the group never opened its address");
  expect(railText().filter((line) => line.endsWith("*"))).toEqual(["  Lanes*"]);

  railRow("Quay").querySelector<HTMLAnchorElement>("a")!.click();
  await until(() => location.hash === `${PAGE}/b-quay` && title() === "Yard Off", "a source's row never opened its first address");
  expect(railText().filter((line) => line.endsWith("*"))).toEqual(["Quay*"]);
});

test("a source shuts and opens, folds are kept, and both come back after a reload; a shut source is not read", async () => {
  const held = new Map<string, string>();
  const storage = { getItem: (key: string) => held.get(key) ?? null, setItem: (key: string, value: string) => void held.set(key, value), removeItem: (key: string) => void held.delete(key) };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  await start(YARD);
  await until(() => railText().length === 8, "the rail never drew");
  railRow("Lanes").querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  expect(railText().slice(0, 3)).toEqual(["Harbour yard*", "  Lanes", "Quay"]);
  railRow("Harbour down").querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  expect(railText().slice(-1), "a shut source's lines go").toEqual(["Harbour down"]);
  expect(railRow("Harbour down").querySelector("button")!.getAttribute("aria-expanded")).toBe("false");

  unmount(app!);
  app = undefined;
  railed = [];
  await start(YARD);
  await until(() => railText().length === 4, "the rail never drew again");
  expect(railText()).toEqual(["Harbour yard*", "  Lanes", "Quay", "Harbour down"]);
  expect(railed.sort(), "the shut source is not read").toEqual(["a-yard", "b-quay"]);

  railed = [];
  railRow("Harbour down").querySelector<HTMLButtonElement>("button")!.click();
  await until(() => railText().length === 5, "the source opened again was never read");
  expect(railed, "the source opened is read, alone: the others stand as read").toEqual(["c-down"]);
  railed = [];
  railRow("Quay").querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(railed, "a source shut reads nothing, and neither do the others").toEqual([]);
});

// -- The rail drawn from the mirror (#2739).

/** The fixture's handlers with no source's rail ever answering, and `drawn` answering `page_rail_drawn` where it says. */
function railsHeldBack(drawn: (sourceId: string) => PageRail | null | undefined = () => undefined) {
  const drawRail = installed["page_rail_drawn"]!;
  installFakeTauri({
    ...installed,
    page_rail: (args) => {
      railed.push(String(args["sourceId"]));
      return new Promise(() => {});
    },
    page_rail_drawn: (args) => drawn(String(args["sourceId"])) ?? drawRail(args),
  });
}

test("after a restart the rail is drawn for every source before any of them has answered, and one never synced is its top row alone (#2739)", async () => {
  railsHeldBack();
  await start(YARD);
  await until(() => railText().includes("    Rail lane"), "the rail was never drawn from the mirror");
  expect(railText()).toEqual(["Harbour yard*", "  Lanes", "    Reefer lane", "    Feeder lane", "    Rail lane", "Quay", "Harbour down"]);
  expect(railed.sort(), "every open source is read behind the draw").toEqual(["a-yard", "b-quay", "c-down"]);
  expect(countsOf("Harbour yard"), "the counts of the last sync").toEqual(["3", "2", "1"]);
});

test("a shut source sends no request and shows the counts of its last sync on its top row; opened, it is read (#2739)", async () => {
  const held = new Map<string, string>([["knobas.page-rail.wasm-fixture.survey-desk", JSON.stringify({ shut: ["a-yard"], folds: {} })]]);
  const storage = { getItem: (key: string) => held.get(key) ?? null, setItem: (key: string, value: string) => void held.set(key, value), removeItem: (key: string) => void held.delete(key) };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  const synced: PageRail = {
    rows: [],
    counts: [
      { tone: "info", count: 4, title: "4 running", path: "", state: { state: ["running"] } },
      { tone: "warn", count: 0, title: "0 waiting", path: "", state: { state: ["waiting"] } },
      { tone: "err", count: 9, title: "9 failed", path: "", state: { state: ["failed"] } },
    ],
  };
  railsHeldBack((id) => (id === "a-yard" ? synced : undefined));
  await start(`${PAGE}/b-quay`);
  await until(() => countsOf("Harbour yard").join() === "4,,9", "the shut source's last sync was never drawn");
  expect(railText().slice(0, 2), "shut, its rows are not drawn").toEqual(["Harbour yard", "Quay*"]);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(railed.sort(), "the shut source is read nothing of").toEqual(["b-quay", "c-down"]);

  railed = [];
  railRow("Harbour yard").querySelector<HTMLButtonElement>("button")!.click();
  await until(() => railed.length > 0, "the source opened was never read");
  expect(railed, "opened, it is read once").toEqual(["a-yard"]);
});

test("a source that stops answering keeps its rows under a line that says why, the status bar names it, and the line goes when it answers (#2737)", async () => {
  let down = false;
  const pageRail = installed["page_rail"]!;
  installFakeTauri({
    ...installed,
    page_rail: (args) => {
      if (down && args["sourceId"] === "a-yard") throw { code: "unreachable", message: "the yard did not answer in time", source_id: "a-yard" };
      return pageRail(args);
    },
  });
  const silent = () => [...target.querySelectorAll(".tf-status .tf-silent")].map(text);
  await start(YARD);
  await until(() => railText().length === 8, "every source's rail never landed");
  expect(silent(), "a source never read that does not answer: its top row, its line, and its name").toEqual(["Harbour down does not answer"]);

  down = true;
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "r", bubbles: true, cancelable: true }));
  await until(() => railText().includes("  (Did not answer: the yard did not answer in time)"), "the silent line never drew");
  expect(railText(), "its rows stay as last drawn, the line under its top row; the others are untouched").toEqual([
    "Harbour yard*",
    "  (Did not answer: the yard did not answer in time)",
    "  Lanes",
    "    Reefer lane",
    "    Feeder lane",
    "    Rail lane",
    "Quay",
    "Harbour down",
    "  (Did not answer: the fixture was told to be unreachable)",
  ]);
  await until(() => silent().length === 2, "the status bar never named the yard");
  expect(silent().sort()).toEqual(["Harbour down does not answer", "Harbour yard does not answer"]);

  down = false;
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "r", bubbles: true, cancelable: true }));
  await until(() => !railText().some((line) => line.includes("the yard did not answer")), "the line never went");
  await until(() => silent().length === 1, "the status bar still names the yard");
  expect(silent()).toEqual(["Harbour down does not answer"]);
});

test("a silent source the reader shuts is no longer said not to answer: nobody asks it, so nothing claims it is down (#2770)", async () => {
  const held = new Map<string, string>();
  const storage = { getItem: (key: string) => held.get(key) ?? null, setItem: (key: string, value: string) => void held.set(key, value), removeItem: (key: string) => void held.delete(key) };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  const silent = () => [...target.querySelectorAll(".tf-status .tf-silent")].map(text);
  await start(YARD);
  await until(() => silent().length === 1, "the status bar never named the silent source");
  expect(unanswered.get("c-down"), "its health line says it did not answer").toBe("the fixture was told to be unreachable");

  railRow("Harbour down").querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  await until(() => silent().length === 0, "the status bar still names the shut source");
  expect(unanswered.has("c-down"), "its health line no longer says it did not answer").toBe(false);

  railRow("Harbour down").querySelector<HTMLButtonElement>("button")!.click();
  await until(() => silent().length === 1, "opened, the source was never asked again");
  expect(railText().slice(-2)).toEqual(["Harbour down", "  (Did not answer: the fixture was told to be unreachable)"]);
});

// -- The rail's counts (#2736).

/** A rail row's three count columns, as their words; a zero's column is there and says nothing. */
const countsOf = (name: string) => [...railRow(name).querySelectorAll<HTMLElement>(".tf-prl-ub > .tf-ub")].map(text);

test("a count opens its row's scope with that state's pill on, and says what it counts", async () => {
  await start(YARD);
  await until(() => countsOf("Rail lane").join() === "1,2,1", "the rail's counts never drew");
  expect(countsOf("Harbour yard"), "the source's own row has the adapter's counts").toEqual(["3", "2", "1"]);
  expect(countsOf("Reefer lane"), "a zero keeps its column").toEqual(["1", "", ""]);
  expect(railRow("Reefer lane").querySelectorAll(".tf-ub-0")).toHaveLength(2);
  const failed = railRow("Rail lane").querySelector<HTMLAnchorElement>("a.tf-ub-red")!;
  expect(failed.title).toBe("1 failed transfer in Rail lane");
  expect([...railRow("Rail lane").querySelectorAll(".tf-ub")].map((cell) => cell.className.replace("tf-ub ", ""))).toEqual(["tf-ub-blue", "tf-ub-yellow", "tf-ub-red"]);

  failed.click();
  await until(() => location.hash === `${YARD}?scope=rail&state=failed`, "the count never opened its address");
  await until(() => pills().filter((one) => one.endsWith("*")).join() === "Failed 1*" && drawnRows().length === 1, "the scope never drew with the pill on");
  expect(read.at(-1)).toBe("a-yard ?scope=rail&state=failed");
  expect(rowKeys()).toEqual(["rail-89806311"]);
  expect(railText().filter((line) => line.endsWith("*")), "the row whose scope it is stays picked").toEqual(["    Rail lane*"]);
});

test("a group row's counts are what the adapter answered, the shell sums nothing, and past 999 a count says 999+", async () => {
  const count = (tone: "info" | "warn" | "err", n: number, scope: string | null) => ({
    tone,
    count: n,
    title: `${n} of ${tone}`,
    path: "",
    state: scope === null ? { state: [tone] } : { scope: [scope], state: [tone] },
  });
  installFakeTauri({
    ...installed,
    page_rail: (args) =>
      args["sourceId"] !== "a-yard"
        ? null
        : {
            counts: [],
            rows: [
              {
                key: "lanes",
                label: "Lanes",
                tone: null,
                path: "",
                state: {},
                folded: false,
                counts: [count("info", 5000, null), count("warn", 0, null), count("err", 7, null)],
                rows: [{ key: "reefer", label: "Reefer lane", tone: null, path: "", state: { scope: ["reefer"] }, folded: false, rows: [], counts: [count("info", 1, "reefer"), count("warn", 1, "reefer"), count("err", 1, "reefer")] }],
              },
            ],
          },
  });
  await start(YARD);
  await until(() => countsOf("Lanes").length === 3, "the counts never drew");
  expect(countsOf("Lanes")).toEqual(["999+", "", "7"]);
  expect(countsOf("Harbour yard"), "no counts answered for the source: none drawn, none summed").toEqual(["", "", ""]);
  expect(railRow("Lanes").querySelector<HTMLAnchorElement>("a.tf-ub-blue")!.title).toBe("5000 of info");
});

// -- Keep finished… on a lane (#2753).

test("a lane's menu offers Keep finished…, whose dialog sets the lane's and a flow's keep time, saying where each comes from", async () => {
  await start(YARD);
  await until(() => railText().includes("    Rail lane"), "the rail never drew");
  const menuOf = (row: HTMLElement) => {
    row.querySelector(".tf-prl-nm")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));
  };
  const items = () => [...document.querySelectorAll<HTMLElement>(".tf-ctx-m [role=menuitem]")];
  menuOf(railRow("Lanes"));
  await until(() => items().length > 0, "the group's menu never opened");
  expect(items().map(text), "a row that is no parent keeps nothing").not.toContain("Keep finished…");
  document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await until(() => items().length === 0, "the menu never closed");

  menuOf(railRow("Reefer lane"));
  await until(() => items().some((item) => text(item) === "Keep finished…"), "the lane's menu has no Keep finished…");
  items().find((item) => text(item) === "Keep finished…")!.click();
  const select = (label: string) => document.querySelector<HTMLSelectElement>(`.tf-dialog select[aria-label="${label}"]`);
  await until(() => select("Keep done transfers in Reefer lane") !== null, "the dialog never listed the lane");
  expect([...document.querySelectorAll(".tf-keep-scope h3")].map(text)).toEqual(["Reefer lane", "Flow Discharge", "Flow Load", "Flow Restow"]);
  expect(select("Keep done transfers in Reefer lane")!.selectedOptions[0]!.textContent).toBe("Inherit: 1 day, the adapter's suggestion");

  const lane = select("Keep done transfers in Reefer lane")!;
  lane.value = "30d";
  lane.dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => select("Keep done transfers in Flow Load")!.options[0]!.textContent === "Inherit: 30 days, from Reefer lane", "the flow never inherited the lane's");
  expect(select("Keep done transfers in Reefer lane")!.value).toBe("30d");
});

// -- An item opens at its address from anywhere (#2740) -----------------------------------------------------------

/** A transfer of a source that no longer fills the page, as the mirror still holds it. */
const GONE_ROW = {
  entity_id: "z-gone:reefer-1",
  kind: "transfer",
  source_id: "z-gone",
  title: "Discharge QWRU 7654321",
  updated_at: "2026-12-01T11:59:40Z",
  synced_at: "2026-12-01T12:00:00Z",
  path: "Reefer lane",
  state: null,
};

/** The fake answering the launcher's `qwru` with `rows` under their kind's name, and the mirror holding them. */
function holdingTransfers(rows: (typeof GONE_ROW)[]): void {
  const search = installed["search"]!;
  const getEntity = installed["get_entity"]!;
  installFakeTauri({
    ...installed,
    search: (args) => {
      const raw = String((args["query"] as { raw?: string } | undefined)?.raw ?? "");
      if (!raw.toLowerCase().includes("qwru")) return search(args);
      const hits = rows.map((row) => ({ ...row, rank: 1, snippet: [], excerpts: [] }));
      return {
        interpreted: { text: raw, prefix: null, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] }, unknown_tokens: [], left_out_tokens: [] },
        groups: [{ kind: "transfer", label: "Transfer", plural: "Transfers", monogram: "TF", total: hits.length, hits }],
        total: hits.length,
        took_ms: 3,
        coverage: [],
      };
    },
    get_entity: (args) => {
      const row = rows.find((one) => one.entity_id === args["entityId"]);
      if (row === undefined) return getEntity(args);
      return { row, source: { id: row.source_id, display_name: row.source_id, adapter_kind: "wasm-fixture" }, refreshes: true, kind_info: null, body_text: "", author: null, payload: null };
    },
  });
}

const launcher = () => target.querySelector<HTMLElement>('.tf [role="dialog"].tf-launch');
const TRANSFER_ADDRESS = `${PAGE}/a-yard/transfer/reefer-89806319`;

test("an item its kind opens on the page is listed under its kind's name and opens there from the launcher, on no walk", async () => {
  // The fake's mirror holds the yard's transfers of every source whose yard is on, as the real one does after a sync.
  await start("#/inbox");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true, cancelable: true }));
  await until(() => launcher() !== null, "⌘K never opened the launcher");
  const box = launcher()!.querySelector("input")!;
  box.value = "QWRU 1234567";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => text(launcher()?.querySelector(".tf-ln-res")).includes("Discharge QWRU 1234567"), "the launcher never found the transfer");
  expect([...launcher()!.querySelectorAll(".tf-ln-lab")].map(text)).toContain("Transfers");
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  flushSync();
  await until(() => location.hash === TRANSFER_ADDRESS, `the launcher opened ${location.hash}, not the transfer's address`);
  await until(() => title() === "Discharge QWRU 1234567 Running", "the transfer's address never drew");
  expect(trail()[0]).toBe("Survey desk");
  expect(read).toContain("a-yard transfer/reefer-89806319");
  // Opened by the launcher, not by a row of a list: `J` steps nowhere.
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "j", bubbles: true, cancelable: true }));
  await Promise.resolve();
  expect(location.hash).toBe(TRANSFER_ADDRESS);
});

test("a link to the detail of an item its kind opens on the page goes on to the page, and Back does not return to the link", async () => {
  await start("#/inbox");
  location.hash = "#/item/a-yard%3Areefer-89806319";
  await until(() => location.hash === TRANSFER_ADDRESS, `the link stayed at ${location.hash}`);
  await until(() => title() === "Discharge QWRU 1234567 Running", "the transfer's address never drew");
  history.back();
  await until(() => location.hash === "#/inbox", `Back went to ${location.hash}`);
});

test("an item of a source that fills no page opens its detail, never a page", async () => {
  // A source removed since: the mirror still holds its transfer, and no page is drawn for it.
  holdingTransfers([GONE_ROW]);
  await start("#/item/z-gone%3Areefer-1");
  await until(() => title().includes("Discharge QWRU 7654321"), "the detail never drew");
  expect(location.hash).toBe("#/item/z-gone%3Areefer-1");
});

test("a link the window starts on goes on to the page once the pages arrive after the item", async () => {
  // The item answers before the installed pages: its detail is drawn first, then the page takes the link's place.
  let answer: () => void = () => {};
  const pages = installed["installed_pages"]!;
  installFakeTauri({ ...installed, installed_pages: (args) => new Promise((resolve) => (answer = () => resolve(pages(args)))) });
  location.hash = "#/inbox";
  location.hash = "#/item/a-yard%3Areefer-89806319";
  app = mount(App, { target, props: {} });
  await until(() => title().includes("Discharge QWRU 1234567"), "the detail never drew");
  answer();
  await until(() => location.hash === TRANSFER_ADDRESS, `the link stayed at ${location.hash}`);
  await until(() => title() === "Discharge QWRU 1234567 Running", "the transfer's address never drew");
  history.back();
  await until(() => location.hash === "#/inbox", `Back went to ${location.hash}`);
});
