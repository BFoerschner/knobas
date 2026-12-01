/**
 * Writes from an adapter page (spec #2719, #2748) through the app's own mount over the whole fake IPC, on fake timers:
 * the fixture installed with a source whose page is the yard. A row's action is the adapter's source action: it goes
 * through the write queue, its row says *queued*, then *sent*, and the echo goes when a read asked after it was sent
 * lands; meanwhile the page is read every 2 s for 20 s, as a person's reads. An action that cannot be taken now is
 * drawn disabled with the adapter's reason, one that never can is absent, and one that declares a dialog asks first.
 * Under `dev/` because only the harness may import the harness.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import type { PageAddress } from "../../ipc/entity";
import type { QueuedWrite } from "../../ipc/sources";
import { forgetEchoes } from "../../tf/queued.svelte";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { forgetWatch } from "../../tf/adapter-page/watch.svelte";
import { forgetPaces } from "../../tf/adapter-page/paces.svelte";
import { chooseAsks, forgetAsks } from "../../tf/adapter-page/asks.svelte";
import { until } from "../test-wait";
import { EVENTS } from "../../ipc";
import { demoHandlers, installFakeTauri, type FakeBridge, type Handler } from "./fake-tauri";
import { attach as attachMoves } from "./fake/moves";

const PAGE = "#/wasm-fixture.survey-desk";
const NOON = new Date("2026-12-01T12:00:00Z");

/** Every `page_view` the app sent, as `<path> <behind>`. */
let read: string[] = [];
/** Every write the app queued. */
let writes: unknown[] = [];
let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;
let bridge: FakeBridge;

/** The fixture installed, with the yard's source; `page_view` and `submit_write` counted. */
function withFixture(handlers: Record<string, Handler>): Record<string, Handler> {
  const manifest = "/releases/harbour/knobas-adapter.json";
  const preview = handlers["preview_install_adapter"]!({ manifest }) as { confirm_sha256: string };
  handlers["install_adapter"]!({ manifest, sha256: preview.confirm_sha256 });
  handlers["add_source"]!({
    input: { id: "a-yard", display_name: "Harbour yard", config: { lanes: true }, adapter_kind: "wasm-fixture", base_url: "https://yard.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
  });
  const pageView = handlers["page_view"]!;
  const submit = handlers["submit_write"]!;
  return {
    ...handlers,
    page_view: (args) => {
      read.push(`${(args["address"] as PageAddress).path} ${String(args["behind"] ?? false)}`);
      return pageView(args);
    },
    submit_write: (args) => {
      writes.push(args["payload"]);
      return submit(args);
    },
  };
}

beforeEach(() => {
  read = [];
  writes = [];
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
  forgetEchoes();
  forgetAsks();
  history.replaceState(null, "", location.pathname + location.search);
});

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const shown = () => target.querySelector<HTMLElement>(".tf-kept:not([hidden])");
const rows = () => [...(shown()?.querySelectorAll<HTMLElement>(".tf-vt-body > .tf-vt-row") ?? [])];
const stateOf = (row: HTMLElement) => row.querySelector(".tf-vt-state [aria-label]")?.getAttribute("aria-label") ?? text(row.querySelector(".tf-vt-state"));
const rowWith = (word: string) => rows().find((row) => stateOf(row).toLowerCase() === word);
const acts = (row: HTMLElement | undefined) => row?.querySelector<HTMLElement>(".tf-vt-acts") ?? null;
const button = (row: HTMLElement | undefined, label: string) => [...(acts(row)?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === label);

async function pass(ms: number) {
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

async function start(handlers: Record<string, Handler>) {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"], now: NOON });
  bridge = installFakeTauri(handlers);
  // The fake queue's row actions tell the queue's movement on the bridge, as the app's dev server attaches it.
  attachMoves(bridge);
  location.hash = PAGE;
  app = mount(App, { target, props: {} });
  await until(() => rows().length > 0, "the yard's table never drew");
}

test("a row carries the actions its state may take: one it cannot take now disabled with the adapter's reason, none where none applies", async () => {
  await start(withFixture(demoHandlers()));
  expect(button(rowWith("running"), "Pause")?.getAttribute("aria-disabled")).toBeNull();
  expect(button(rowWith("paused"), "Resume")).toBeDefined();
  expect(button(rowWith("failed"), "Retry")).toBeDefined();
  const waiting = button(rowWith("waiting"), "Pause");
  expect(waiting?.getAttribute("aria-disabled")).toBe("true");
  expect(waiting?.title).toBe("A waiting transfer can be paused once the yard lets it go.");
  expect(acts(rowWith("done"))?.querySelectorAll("button"), "a done transfer can take none").toHaveLength(0);
  const heights = new Set(rows().map((row) => row.className.includes("tf-vt-row")));
  expect(heights.size, "every row is a row of the one height").toBe(1);
});

test("an action that asks nothing goes through the queue at once, and its row says queued, then sent, then shows the state", async () => {
  await start(withFixture(demoHandlers()));
  const row = rowWith("running")!;
  const key = row.dataset["key"]!;
  const at = () => rows().find((one) => one.dataset["key"] === key)!;
  button(row, "Pause")!.click();
  await pass(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${key}`, id: "pause_transfer", fields: {} } }]);
  expect(text(acts(at())), "the echo stands where the action was").toBe("Pause queued");
  expect(location.hash, "pressing an action opens no row").toBe(PAGE);

  await pass(700);
  expect(text(acts(at()))).toBe("Pause sent");
  read = [];
  // Landed: the page is read every 2 s, as a person's (in front), and the first read asked after it shows the state.
  await pass(2_100);
  expect(read[0], "a person's read, not the background lane's").toBe(" false");
  expect(stateOf(at()).toLowerCase()).toBe("paused");
  expect(text(acts(at())), "the echo went; the row's own state and action stand").toBe("Resume");
  await pass(16_000);
  expect(read.length, "every 2 s for 20 s").toBeGreaterThanOrEqual(8);
  expect(read.every((one) => one === " false")).toBe(true);
});

test("an action that declares a dialog asks in the adapter's sentence first, and queues on its primary", async () => {
  await start(withFixture(demoHandlers()));
  const row = rowWith("failed")!;
  const key = row.dataset["key"]!;
  button(row, "Retry")!.click();
  flushSync();
  const dialog = target.ownerDocument.querySelector<HTMLElement>(".tf-pr-dialog");
  expect(text(dialog)).toContain(`Retry ${key} from`);
  expect(writes, "nothing queued before the reader confirms").toEqual([]);
  [...dialog!.querySelectorAll<HTMLButtonElement>("button")].find((one) => text(one) === "Retry")!.click();
  await pass(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${key}`, id: "retry_transfer", fields: {} } }]);
  expect(text(acts(rows().find((one) => one.dataset["key"] === key)))).toBe("Retry queued");
});

test("while the source does not answer the write waits, and the status bar says a write waits for that source", async () => {
  const handlers = withFixture(demoHandlers());
  const waiting: QueuedWrite[] = [];
  const submit = handlers["submit_write"]!;
  const pending = handlers["pending_writes"]!;
  const counts = handlers["write_queue_counts"]!;
  await start({
    ...handlers,
    submit_write: (args) => {
      const row = { ...(submit(args) as QueuedWrite), state: "pending", wait_reason: "unreachable", settled_at: null } as QueuedWrite;
      waiting.push(row);
      return row;
    },
    pending_writes: (args) => [...waiting, ...(pending(args) as QueuedWrite[])],
    write_queue_counts: (args) => {
      const all = counts(args) as { pending: number };
      return { ...all, pending: all.pending + waiting.length };
    },
  });
  expect(text(target.querySelector(".tf-status .tf-queue"))).not.toContain("Harbour yard");
  button(rowWith("running"), "Pause")!.click();
  await pass(0);
  bridge.emit(EVENTS.activityNew, { id: waiting[0]!.id });
  await pass(0);
  expect(text(acts(rowWith("running"))), "it waits, queued").toBe("Pause queued");
  await pass(1_000);
  // The fake's own queue holds a write that waits for another source already; this one joins it, by its source's name.
  expect(text(target.querySelector(".tf-status .tf-queue"))).toMatch(/^2 writes wait for Harbour yard and /);
});

const headOf = () => shown()?.querySelector<HTMLElement>("header.tf-bhead") ?? null;
const headButton = (label: string) => [...(headOf()?.querySelectorAll<HTMLButtonElement>(".tf-acts button") ?? [])].find((one) => text(one) === label);
const gateFact = () => {
  const terms = [...(shown()?.querySelectorAll("dl.tf-item-facts dt") ?? [])];
  return text(terms.find((term) => text(term) === "gate")?.nextElementSibling);
};

test("#2749: an action that names no item targets the address it was pressed on, and its echo stands in the head", async () => {
  await start(withFixture(demoHandlers()));
  expect(gateFact()).toBe("open");
  headButton("Close the gate")!.click();
  flushSync();
  const dialog = target.ownerDocument.querySelector<HTMLElement>(".tf-pr-dialog");
  expect(text(dialog)).toContain("Close the yard's gate? No transfer starts until it is opened again.");
  [...dialog!.querySelectorAll<HTMLButtonElement>("button")].find((one) => text(one) === "Close the gate")!.click();
  await pass(0);
  expect(writes).toEqual([
    {
      SourceAction: {
        entity: "a-yard:wasm-fixture:survey-desk/",
        id: "close_gate",
        fields: { "knobas:address": JSON.stringify({ page: "wasm-fixture:survey-desk", path: "", state: {} }) },
      },
    },
  ]);
  expect(text(headOf()?.querySelector("h1")), "the echo stands after the chip").toContain("Close the gate queued");
  expect(acts(rowWith("running"))?.textContent, "no row draws an echo of a write to the address").not.toContain("queued");
  await pass(700);
  expect(text(headOf()?.querySelector("h1"))).toContain("Close the gate sent");
  await pass(2_100);
  expect(text(headOf()?.querySelector("h1")), "a read asked after it was sent shows the state itself").not.toContain("Close the gate");
  expect(gateFact()).toBe("closed");
  // *Open the gate* asks nothing: it goes at once.
  headButton("Open the gate")!.click();
  await pass(0);
  expect(writes).toHaveLength(2);
  expect(text(headOf()?.querySelector("h1"))).toContain("Open the gate queued");
});

// -- Ask before every write, per source (#2750) --------------------------------

const dialogOf = () => target.ownerDocument.querySelector<HTMLElement>(".tf-pr-dialog");
const dialogButton = (label: string) => [...(dialogOf()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((one) => text(one) === label);

test("#2750: the switch is on the source's page in Settings, off by default, and with it on a write that declares no dialog asks in the shell's sentence", async () => {
  const handlers = withFixture(demoHandlers());
  await start(handlers);
  location.hash = "#/settings/source/a-yard";
  await until(() => target.querySelector("[role=switch][aria-label='Ask before every write']") !== null, "Settings never showed the switch");
  const toggle = target.querySelector<HTMLButtonElement>("[role=switch][aria-label='Ask before every write']")!;
  await until(() => !toggle.disabled, "the switch never read its row");
  expect(toggle.getAttribute("aria-checked"), "off by default").toBe("false");
  toggle.click();
  await pass(0);
  expect(handlers["page_asks_first"]!({ id: "a-yard" }), "kept as the source's setting").toBe(true);
  expect(toggle.getAttribute("aria-checked")).toBe("true");

  location.hash = PAGE;
  await until(() => rows().length > 0 && shown()?.querySelector(".tf-vt") !== null, "the yard never drew again");
  const row = rowWith("running")!;
  const key = row.dataset["key"]!;
  button(row, "Pause")!.click();
  flushSync();
  expect(text(dialogOf()), "the action's name, its target's title and the source").toContain(`Pause on ${key} goes to Harbour yard.`);
  expect(writes, "nothing goes before the reader says so").toEqual([]);
  dialogButton("Pause")!.click();
  await pass(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${key}`, id: "pause_transfer", fields: {} } }]);
});

test("#2770: a page switch in Settings that could not be saved says so and shows what is stored, never that it took", async () => {
  const handlers = withFixture(demoHandlers());
  const refused = () => Promise.reject({ code: "internal", message: "the database is read-only", source_id: null });
  handlers["set_page_asks_first"] = refused;
  handlers["set_page_pace"] = refused;
  await start(handlers);
  location.hash = "#/settings/source/a-yard";
  await until(() => target.querySelector("[role=switch][aria-label='Ask before every write']") !== null, "Settings never showed the switch");
  const toggle = target.querySelector<HTMLButtonElement>("[role=switch][aria-label='Ask before every write']")!;
  await until(() => !toggle.disabled, "the switch never read its row");
  const toasts = () => text(target.querySelector(".tf-toasts"));

  toggle.click();
  await pass(0);
  expect(toggle.getAttribute("aria-checked"), "back to what is stored").toBe("false");
  expect(toasts()).toContain("Could not save Harbour yard: the database is read-only");
  expect(toasts(), "never that it took").not.toContain("asks first");

  const pace = target.querySelector<HTMLSelectElement>("#tf-src-pace")!;
  pace.value = "1m";
  pace.dispatchEvent(new Event("change", { bubbles: true }));
  await pass(0);
  expect(pace.value, "back to what is stored").toBe("5s");
  expect(toasts(), "never that it took").not.toContain("every minute while it is shown");
});

test("#2750: an action that declares a dialog asks in the adapter's sentence once, switch on or off", async () => {
  const handlers = withFixture(demoHandlers());
  handlers["set_page_asks_first"]!({ id: "a-yard", on: true });
  await start(handlers);
  const row = rowWith("failed")!;
  button(row, "Retry")!.click();
  flushSync();
  expect(target.ownerDocument.querySelectorAll(".tf-pr-dialog"), "one dialog").toHaveLength(1);
  expect(text(dialogOf())).toContain(`Retry ${row.dataset["key"]!} from`);
  expect(text(dialogOf()), "not the shell's sentence").not.toContain("goes to Harbour yard");
  dialogButton("Retry")!.click();
  await pass(0);
  expect(writes).toHaveLength(1);
  expect(dialogOf(), "asked once").toBeNull();
});

test("#2750: a source whose switch is on asks for the head's write to its address too, by the address's title", async () => {
  await start(withFixture(demoHandlers()));
  headButton("Close the gate")!.click();
  flushSync();
  dialogButton("Close the gate")!.click();
  await pass(700);
  await pass(2_100);
  expect(headButton("Open the gate"), "the gate closed").toBeDefined();
  await chooseAsks("a-yard", true);
  await pass(0);
  writes = [];
  headButton("Open the gate")!.click();
  flushSync();
  expect(text(dialogOf())).toContain("Open the gate on Yard goes to Harbour yard.");
  expect(writes).toEqual([]);
});
