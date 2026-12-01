/**
 * An adapter page's nav entry (spec #2719, #2727) through the app's own mount over the whole fake IPC: the entry stands
 * only while an enabled source fills the page's role, and Settings' switch per page hides it, with its addresses still
 * opening from a link and the launcher. Switching the source off, removing it, hiding the page and uninstalling the
 * adapter each take the entry away without a restart. Below the width at which the nav scrolls, the entry of the page
 * in front is brought into view once it comes. Under `dev/` because only the harness may import the harness
 * (`house-rules.test.ts`).
 */
import { mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";
const MANIFEST = "/releases/harbour/knobas-adapter.json";

let target: HTMLDivElement;
let handlers: Record<string, Handler>;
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

beforeEach(() => {
  handlers = withFixture(demoHandlers());
  installFakeTauri(handlers);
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

test("the source removed takes the entry away", async () => {
  await start("#/settings/source/a-yard");
  await until(() => button("Remove…") !== undefined, "the source's page never drew");
  button("Remove…")!.click();
  await until(() => confirm("Remove") !== undefined, "Remove never asked");
  confirm("Remove")!.click();
  await until(() => navEntry() === undefined, "the entry stayed after its only source went");
});

test("Settings' switch hides the page's entry; its address still opens from a link and the launcher", async () => {
  await start("#/settings/sources");
  await until(() => pageSwitch() !== undefined, "Installed adapters never drew the page's switch");
  expect(pageSwitch()!.getAttribute("aria-checked")).toBe("true");

  pageSwitch()!.click();
  await until(() => navEntry() === undefined, "the hidden page kept its entry");
  expect(pageSwitch()!.getAttribute("aria-checked")).toBe("false");
  expect(text(pageSwitch()!.nextElementSibling)).toBe("“Survey desk” has no entry in the nav. Its addresses still open from the launcher and from links.");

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
