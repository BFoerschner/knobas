/**
 * An adapter page's nav entry (spec #2719, #2727) through the app's own mount over the whole fake IPC: the entry stands
 * only while an enabled source fills the page's role, and Settings' switch per page hides it, with its addresses still
 * opening from a link and the launcher. Switching the source off, removing it, hiding the page and uninstalling the
 * adapter each take the entry away without a restart. Below the width at which the nav scrolls, the entry of the page
 * in front is brought into view once it comes. The entry counts the transfers that wait for the reader (amber) and the
 * ones that failed (red) over the sources whose *Count on the navigation* is on (#2741), read again after a run or a
 * refresh changed a page source's items, and never by asking a source. Under `dev/` because only the harness may import
 * the harness (`house-rules.test.ts`).
 */
import { mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import { itemHash } from "../../tf/job/job";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type FakeBridge, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";
/** A transfer of the fixture's yard source: its kind opens on the page (#2740). */
const TRANSFER = { entity_id: "a-yard:reefer-1", kind: "transfer" };
const MANIFEST = "/releases/harbour/knobas-adapter.json";

let target: HTMLDivElement;
let handlers: Record<string, Handler>;
let bridge: FakeBridge;
/** Every command the app sent that reads the counts or asks a page's source. */
let sent: string[] = [];
let app: Record<string, unknown> | undefined;

/** The fixture installed from its manifest, with one source of it, its yard on. */
function withFixture(all: Record<string, Handler>): Record<string, Handler> {
  const preview = all["preview_install_adapter"]!({ manifest: MANIFEST }) as { confirm_sha256: string };
  all["install_adapter"]!({ manifest: MANIFEST, sha256: preview.confirm_sha256 });
  all["add_source"]!({
    input: {
      id: "a-yard",
      display_name: "Harbour yard",
      config: { lanes: true },
      adapter_kind: "wasm-fixture",
      base_url: "https://yard.example",
      auth_kind: "Pat",
      sync_interval_secs: 900,
      enabled: true,
    },
  });
  return all;
}

/** `id`, a second source of the fixture, its yard on unless `lanes` says otherwise. */
function addYard(id: string, name: string, lanes = true) {
  handlers["add_source"]!({
    input: { id, display_name: name, config: { lanes }, adapter_kind: "wasm-fixture", base_url: "https://quay.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
  });
}

/** `all` with the counts' read and a page source's reads written down as they are sent. */
function counted(all: Record<string, Handler>): Record<string, Handler> {
  const noted = (name: string) => (args: Record<string, unknown>) => (sent.push(name), all[name]!(args));
  return { ...all, page_counts: noted("page_counts"), page_view: noted("page_view"), page_rail: noted("page_rail"), page_held: noted("page_held") };
}

beforeEach(() => {
  sent = [];
  handlers = withFixture(demoHandlers());
  bridge = installFakeTauri(counted(handlers));
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  target.remove();
  vi.restoreAllMocks();
  history.replaceState(null, "", location.pathname + location.search);
});

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const shown = () => target.querySelector<HTMLElement>(".tf-kept:not([hidden])");
const navEntry = () => [...target.querySelectorAll<HTMLAnchorElement>(".tf-nav a")].find((a) => a.firstChild?.textContent?.trim() === "Survey desk");
const button = (name: string) => [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === name || text(b) === name);
/** The open dialog's button named `name`. */
const confirm = (name: string) => [...target.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find((b) => text(b) === name);
const pageSwitch = () => button("Show Survey desk in the navigation");

async function start(hash: string) {
  location.hash = hash;
  app = mount(App, { target, props: {} });
  await until(() => navEntry() !== undefined, "the page's nav entry never came");
}

test("the source switched off takes the entry away and switched on brings it back, without a restart", async () => {
  await start("#/settings/source/a-yard");
  await until(() => button("Syncing") !== undefined, "the source's page never drew");

  button("Syncing")!.click();
  await until(() => navEntry() === undefined, "the entry stayed with no enabled source");

  button("Syncing")!.click();
  await until(() => navEntry() !== undefined, "the entry never came back");
  expect(navEntry()!.getAttribute("href")).toBe(PAGE);
});

test("the source removed takes the entry away, and its items open their detail", async () => {
  await start("#/settings/source/a-yard");
  await until(() => button("Remove…") !== undefined, "the source's page never drew");
  expect(itemHash(TRANSFER), "while it fills the page, its transfer opens there (#2740)").toBe(`${PAGE}/a-yard/transfer/reefer-1`);
  button("Remove…")!.click();
  await until(() => confirm("Remove") !== undefined, "Remove never asked");
  confirm("Remove")!.click();
  await until(() => navEntry() === undefined, "the entry stayed after its only source went");
  // No page of a removed source is left to open (#2740): its items open their detail.
  expect(itemHash(TRANSFER)).toBe("#/item/a-yard%3Areefer-1");
});

test("a run that finds the source no longer fills the role takes the entry away, and one that finds it again brings it back", async () => {
  await start("#/inbox");
  const yard = (handlers["list_sources"]!({}) as { id: string; role_misses: { role: string }[] }[]).find((source) => source.id === "a-yard")!;
  const status = (running: boolean) => ({
    source_id: "a-yard", running, run_id: 8, started_at: running ? "2026-12-01T12:00:00Z" : null, last_finished_at: "2026-12-01T12:00:00Z",
    last_outcome: "ok", next_run_at: null, backoff_until: null, last_changed: !running,
  });
  const run = () => (bridge.emit("sync:state", status(true)), bridge.emit("sync:state", status(false)));

  yard.role_misses = [{ role: "wasm-fixture:survey-desk" }];
  try {
    run();
    await until(() => navEntry() === undefined, "the entry stayed after a run found its role missed");
  } finally {
    yard.role_misses = [];
  }
  run();
  await until(() => navEntry() !== undefined, "the entry never came back once a run found the role filled");
});

test("Settings' switch hides the page's entry; its address still opens from a link and the launcher", async () => {
  await start("#/settings/sources");
  await until(() => pageSwitch() !== undefined, "Installed adapters never drew the page's switch");
  expect(pageSwitch()!.getAttribute("aria-checked")).toBe("true");

  pageSwitch()!.click();
  await until(() => navEntry() === undefined, "the hidden page kept its entry");
  expect(pageSwitch()!.getAttribute("aria-checked")).toBe("false");
  expect(text(pageSwitch()!.nextElementSibling)).toBe("“Survey desk” has no entry in the nav. Its addresses still open from the launcher and from links.");
  // An item of a kind the page opens still opens there, from every surface (#2740).
  expect(itemHash(TRANSFER)).toBe(`${PAGE}/a-yard/transfer/reefer-1`);

  location.hash = `${PAGE}/a-yard`;
  await until(() => text(shown()?.querySelector("h1")) === "Yard Failed", "the hidden page's address never drew");

  location.hash = "#/inbox";
  await until(() => text(shown()?.querySelector("h1")) !== "Yard Failed", "Inbox never came to the front");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true, cancelable: true }));
  const launcher = () => target.querySelector<HTMLElement>('.tf [role="dialog"].tf-launch');
  await until(() => launcher() !== null, "⌘K never opened the launcher");
  const box = launcher()!.querySelector("input")!;
  box.value = "Survey";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  // *Go to* offers the page by name, first: Enter goes there.
  await until(() => text(launcher()).includes("Go to Survey desk"), "the launcher has no row for the hidden page");
  await until(() => text(launcher()).includes("go to Survey desk"), "the page's row is not the one Enter takes");
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await until(() => location.hash === PAGE, `the launcher's row went to ${location.hash}`);
  await until(() => text(shown()?.querySelector("h1")) === "Yard Failed", "the launcher's row never drew the page");
  expect(navEntry(), "opened, it still has no entry").toBeUndefined();
});

test("uninstalling the adapter removes the entry and the switch, and an install again shows the page", async () => {
  await start("#/settings/sources");
  await until(() => pageSwitch() !== undefined, "Installed adapters never drew the page's switch");
  pageSwitch()!.click();
  await until(() => navEntry() === undefined, "the hidden page kept its entry");

  button("Uninstall Harbour surveys…")!.click();
  await until(() => confirm("Uninstall") !== undefined, "Uninstall never asked");
  confirm("Uninstall")!.click();
  await until(() => pageSwitch() === undefined, "the switch stayed after the uninstall");

  const preview = handlers["preview_install_adapter"]!({ manifest: MANIFEST }) as { confirm_sha256: string };
  handlers["install_adapter"]!({ manifest: MANIFEST, sha256: preview.confirm_sha256 });
  const pages = handlers["installed_pages"]!({}) as { role: string; hidden: boolean }[];
  expect(pages.map((page) => [page.role, page.hidden]), "the switch went with the adapter").toEqual([["wasm-fixture:survey-desk", false]]);
});

test("the page in front has its entry brought into view once the entry comes", async () => {
  const brought: Element[] = [];
  const had = Object.getOwnPropertyDescriptor(Element.prototype, "scrollIntoView");
  Element.prototype.scrollIntoView = function (this: Element) {
    brought.push(this);
  };
  try {
    await start(`${PAGE}/a-yard`);
    await until(() => navEntry()?.getAttribute("aria-current") === "page", "the entry never lit");
    await until(() => brought.includes(navEntry()!), "the page's entry was never brought into view");
  } finally {
    if (had) Object.defineProperty(Element.prototype, "scrollIntoView", had);
    else delete (Element.prototype as Partial<Element>).scrollIntoView;
  }
});

/** The counts beside the page's entry, as drawn: `[amber, red]`, a zero drawn as nothing. */
const drawnCounts = () => {
  const bubble = navEntry()?.querySelector('[data-testid="page-counts"]');
  if (!bubble) return null;
  return [text(bubble.querySelector(".tf-count.tf-warn")), text(bubble.querySelector(".tf-count.tf-err"))];
};

test("the entry counts the transfers that wait in amber and the failed ones in red, over every source with a yard", async () => {
  addYard("b-yard", "Quay yard");
  addYard("c-bare", "Bare quay", false);
  await start("#/inbox");
  await until(() => drawnCounts() !== null, "the entry never drew its counts");
  // The fake's yard holds 2 waiting transfers and 1 failed one; two sources have a yard, the third has none.
  expect(drawnCounts()).toEqual(["4", "2"]);
  expect(navEntry()!.querySelector('[data-testid="page-counts"]')!.getAttribute("title")).toBe("4 wait for you, 2 failed");
  expect(sent.filter((cmd) => cmd !== "page_counts"), "a closed page asks its sources nothing").toEqual([]);
});

test("a source switched off in Settings leaves the counts at once, and back on joins them again", async () => {
  addYard("b-yard", "Quay yard");
  await start("#/settings/source/b-yard");
  await until(() => drawnCounts()?.join() === "4,2", "the entry never counted both yards");
  const counting = () => button("Count on the navigation");
  await until(() => counting()?.getAttribute("aria-checked") === "true" && !counting()!.disabled, "the switch never read as on");

  counting()!.click();
  await until(() => drawnCounts()?.join() === "2,1", "the switched-off yard still counted");
  expect(counting()!.getAttribute("aria-checked")).toBe("false");

  counting()!.click();
  await until(() => drawnCounts()?.join() === "4,2", "the yard never counted again");
});

test("a run that changed a page source's items, or a refresh of one, reads the counts again; another source's does not", async () => {
  await start("#/inbox");
  await until(() => drawnCounts() !== null, "the entry never drew its counts");
  const reads = () => sent.filter((cmd) => cmd === "page_counts").length;
  const before = reads();

  const ended = (source: string, changed: boolean) => ({
    source_id: source, running: false, run_id: 7, started_at: null, last_finished_at: "2026-12-01T12:00:00Z",
    last_outcome: "ok", next_run_at: null, backoff_until: null, last_changed: changed,
  });
  bridge.emit("sync:state", ended("mock", true));
  bridge.emit("sync:state", ended("a-yard", false));
  await new Promise((done) => setTimeout(done, 50));
  expect(reads(), "neither a run of a source with no page nor a run that changed nothing").toBe(before);

  bridge.emit("sync:state", ended("a-yard", true));
  await until(() => reads() === before + 1, "a run that changed the yard never read the counts");

  bridge.emit("item:refreshed", { entity_id: "a-yard:reefer-1", write_id: null, ended: "refreshed" });
  await until(() => reads() === before + 2, "a refresh of a yard's transfer never read the counts");
  bridge.emit("item:refreshed", { entity_id: "mock:PAY-1", write_id: null, ended: "refreshed" });
  await new Promise((done) => setTimeout(done, 50));
  expect(reads(), "a refresh of another source's item").toBe(before + 2);
  expect(sent.filter((cmd) => cmd !== "page_counts"), "the page stayed closed and asked its source nothing").toEqual([]);
});

test("nothing counted draws nothing beside the entry", async () => {
  handlers["set_counted_on_nav"]!({ id: "a-yard", on: false });
  await start("#/inbox");
  await until(() => sent.includes("page_counts"), "the counts were never read");
  await new Promise((done) => setTimeout(done, 50));
  expect(navEntry()!.querySelector('[data-testid="page-counts"]')).toBeNull();
  expect(text(navEntry())).toBe("Survey desk");
});
