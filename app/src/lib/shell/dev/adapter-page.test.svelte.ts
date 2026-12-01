/**
 * An adapter page (spec #2719, #2726) through the app's own mount over the whole fake IPC: the fixture installed and
 * three sources of it added, the nav has the page's entry after the built-in sections and before *Link sets* and
 * *Time*, and pressing it draws the fixture's first address read through `page_view`. An address the source could not
 * read draws the page's crumbs and a line that says why; an address the adapter does not know draws its own answer.
 * Crumbs, `Esc`, Back, the theme, the zoom and colour-blind mode work there as on any page. Under `dev/` because only
 * the harness may import the harness (`house-rules.test.ts`).
 */
import { mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import App from "../../../App.svelte";
import type { PageAddress, ShownView, SourceView } from "../../ipc/entity";
import { viewStateQuery } from "../../tf/adapter-page/address";
import { holdAhead } from "../../tf/kept-pages.svelte";
import { colourBlind } from "../../tf/colour-blind.svelte";
import { zoom } from "../../tf/zoom.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";

/** Every `page_view` the app sent, as `<source> <path>`, and `?<view state>` after it when one is set. */
let read: string[] = [];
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
  return {
    ...handlers,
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
  expect(shown()!.querySelector("[style]"), "no colour of the page's own").toBeNull();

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
const lanesDrawn = () => text(shown()?.querySelector(".tf-item-text")) === "Reefer lane: a transfer starts every 20 seconds.";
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
  expect(read, "shown again, the address is read again behind what it drew").toEqual(["a-yard ?tab=lanes", "a-yard ?tab=lanes"]);

  expect(navEntry("Survey desk")!.getAttribute("href")).toBe(PAGE);
  navEntry("Survey desk")!.click();
  await until(() => location.hash === PAGE && tabs()[0] === "Transfers*", "the entry on the page never went to its first address");
  expect(read.at(-1)).toBe("a-yard ");
});

test("opened ahead of its first press, the page sends no request until it is shown (#2729)", async () => {
  await start("#/inbox");
  holdAhead(PAGE);
  await until(() => target.querySelectorAll(".tf-kept[hidden]").length > 0, "the page was never opened ahead");
  await new Promise((resolve) => setTimeout(resolve, 50));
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
function withHeldBack(hoursAgo: number, change: (view: SourceView) => SourceView = (view) => view) {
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
      return held === null ? null : { ...held, held_at: new Date(Date.now() - hoursAgo * 3_600_000).toISOString() };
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

test("an address never read waits for the source, as before (#2730)", async () => {
  const waiting = withHeldBack(2);
  await start(PAGE);
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(title(), "nothing is held for the first tab").toBe("");
  waiting.shift()!.release();
  await until(() => title() === "Yard Failed", "the yard never drew");
  expect(heldNote()).toBe("");
});
