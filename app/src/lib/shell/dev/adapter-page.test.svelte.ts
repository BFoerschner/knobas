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

beforeEach(() => {
  read = [];
  installFakeTauri(withFixture(demoHandlers()));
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
