/**
 * The watch (spec #2719, #2742, ADR-0067) through the app's own mount over the whole fake IPC, on fake timers: the
 * fixture installed with a source whose page is the yard, read again by itself one pace after the last answer, at the
 * descriptor's default of 5 s. `R` and `⌘R` read now, `L` pauses, the *Live* control says the pace and counts down,
 * nothing is read while another page is in front or the window is hidden, and a read never replaces a field the reader
 * is typing in, nor starts a run. Under `dev/` because only the harness may import the harness.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import App from "../../../App.svelte";
import type { PageAddress, SourceView } from "../../ipc/entity";
import { forgetWalk } from "../../tf/adapter-page/walk.svelte";
import { forgetWatch } from "../../tf/adapter-page/watch.svelte";
import { forgetPaces } from "../../tf/adapter-page/paces.svelte";
import { until } from "../test-wait";
import { demoHandlers, installFakeTauri, type Handler } from "./fake-tauri";

const PAGE = "#/wasm-fixture.survey-desk";
const NOON = new Date("2026-12-01T12:00:00Z");

/** Every `page_view` the app sent, as `<source> <path>`. */
let read: string[] = [];
/** Every command that starts a run of a source. */
let runs: string[] = [];
let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;

/** The fixture installed, with the yard's source; `page_view` and the run commands counted. */
function withFixture(handlers: Record<string, Handler>, answer?: (address: PageAddress, args: Record<string, unknown>, real: Handler) => unknown): Record<string, Handler> {
  const manifest = "/releases/harbour/knobas-adapter.json";
  const preview = handlers["preview_install_adapter"]!({ manifest }) as { confirm_sha256: string };
  handlers["install_adapter"]!({ manifest, sha256: preview.confirm_sha256 });
  handlers["add_source"]!({
    input: { id: "a-yard", display_name: "Harbour yard", config: { lanes: true }, adapter_kind: "wasm-fixture", base_url: "https://yard.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
  });
  const pageView = handlers["page_view"]!;
  const counted = (name: string): Handler => (args) => {
    runs.push(name);
    return handlers[name]!(args);
  };
  return {
    ...handlers,
    page_view: (args) => {
      const address = args["address"] as PageAddress;
      read.push(`${String(args["sourceId"])} ${address.path}`);
      return answer === undefined ? pageView(args) : answer(address, args, pageView);
    },
    sync_now: counted("sync_now"),
    sync_role: counted("sync_role"),
    sync_all: counted("sync_all"),
  };
}

beforeEach(() => {
  read = [];
  runs = [];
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
  hideWindow(false);
  history.replaceState(null, "", location.pathname + location.search);
});

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const shown = () => target.querySelector<HTMLElement>(".tf-kept:not([hidden])");
const live = () => shown()?.querySelector<HTMLButtonElement>(".tf-acts .tf-live") ?? null;
const word = () => text(live()?.querySelector(".tf-live-w"));
const ring = () => Number(live()?.querySelector(".tf-live-left")?.getAttribute("stroke-dashoffset"));

/** Let `ms` pass on the fake clock, every timer and answer under it run. */
async function pass(ms: number) {
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

function press(key: string, init: KeyboardEventInit = {}) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
  flushSync();
}

/** The window hidden, or shown again, as the webview tells it. */
function hideWindow(hidden: boolean) {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (hidden ? "hidden" : "visible") });
  document.dispatchEvent(new Event("visibilitychange"));
  flushSync();
}

async function start(handlers: Record<string, Handler>, hash = PAGE) {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"], now: NOON });
  installFakeTauri(handlers);
  location.hash = hash;
  app = mount(App, { target, props: {} });
  await until(() => text(shown()?.querySelector("h1")).startsWith("Yard"), "the yard never drew");
  await until(() => word() !== "", "the Live control never drew");
}

test("the address in front is read again one pace after the last answer, and the Live control says the pace and counts down", async () => {
  await start(withFixture(demoHandlers()));
  expect(read).toEqual(["a-yard "]);
  expect(word(), "the descriptor's default pace").toBe("Live 5s");
  const full = ring();
  await pass(3_000);
  expect(read, "not before the pace").toEqual(["a-yard "]);
  expect(live()!.title).toBe("Read again every 5s while this page is shown. Next read in 2s.");
  expect(ring(), "the ring empties toward the next read").toBeGreaterThan(full);
  await pass(2_100);
  expect(read).toEqual(["a-yard ", "a-yard "]);
  await pass(5_000);
  expect(read).toHaveLength(3);
  expect(runs, "a watch never starts a run of the source").toEqual([]);
});

test("R and ⌘R read now; L pauses, the control says Paused, and L again goes on", async () => {
  await start(withFixture(demoHandlers()));
  press("r");
  await pass(0);
  expect(read).toHaveLength(2);
  press("r", { metaKey: true });
  await pass(0);
  expect(read, "⌘R is the page's read now").toHaveLength(3);

  press("l");
  expect(word()).toBe("Paused");
  await pass(30_000);
  expect(read, "nothing is read by itself while paused").toHaveLength(3);
  press("r");
  await pass(0);
  expect(read, "R reads once while paused").toHaveLength(4);
  expect(word()).toBe("Paused");

  press("l");
  expect(word()).toBe("Live 5s");
  await pass(5_100);
  expect(read).toHaveLength(5);
  pick("Read now");
  await pass(0);
  expect(read, "the menu's Read now reads now").toHaveLength(6);
});

/** The *Live* menu, open. */
const menu = () => document.querySelector<HTMLElement>(".tf-menu.tf-live-m");
const items = () => [...(menu()?.querySelectorAll<HTMLElement>("[role^=menuitem]") ?? [])];
/** Open the *Live* menu and press its item that starts with `name`. */
function pick(name: string) {
  if (menu() === null) {
    live()!.click();
    flushSync();
  }
  const item = items().find((one) => text(one).startsWith(name));
  if (item === undefined) throw new Error(`no item ${name}: ${items().map(text).join(" | ")}`);
  item.click();
  flushSync();
}

test("the Live menu offers the paces with the source's default marked and Paused with its key, says it is not the sync, and offers Read now and Sync now (#2743)", async () => {
  await start(withFixture(demoHandlers()));
  live()!.click();
  flushSync();
  await pass(0);
  expect(items().map(text)).toEqual([
    "Every 2 seconds",
    "✓Every 5 seconds Default for Harbour yard",
    "Every 15 seconds",
    "Every minute",
    "Only when I press R",
    "PausedL",
    "Read nowR",
    "Sync Harbour yard now",
  ]);
  expect(text(menu()!.querySelector(".tf-live-note"))).toMatch(/^This is not the sync\. Harbour yard (has not synced yet|last synced .+)\. The sync brings/);
  expect(text(menu())).toContain("at most 4 requests at once");

  pick("Sync Harbour yard now");
  await pass(0);
  expect(runs, "Sync now runs the source; the watch never does").toEqual(["sync_now"]);
});

test("the pace picked is kept per source, read again at it, and shown on the source's page in Settings (#2743)", async () => {
  const handlers = withFixture(demoHandlers());
  await start(handlers);
  pick("Every 2 seconds");
  expect(word()).toBe("Live 2s");
  expect(handlers["page_pace"]!({ id: "a-yard" }), "kept as the source's setting").toBe("2s");
  await pass(2_100);
  expect(read).toHaveLength(2);
  await pass(2_000);
  expect(read).toHaveLength(3);

  pick("Only when I press R");
  expect(word()).toBe("On a press");
  await pass(120_000);
  expect(read, "only on a press").toHaveLength(3);

  location.hash = "#/settings/source/a-yard";
  await until(() => target.querySelector<HTMLSelectElement>("#tf-src-pace") !== null, "Settings never showed the pace");
  const select = target.querySelector<HTMLSelectElement>("#tf-src-pace")!;
  expect(select.value).toBe("press");
  expect([...select.options].map((option) => option.textContent)).toEqual(["Every 2 seconds", "Every 5 seconds (default)", "Every 15 seconds", "Every minute", "Only when I press R"]);
  select.value = "5s";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await pass(0);
  expect(handlers["page_pace"]!({ id: "a-yard" }), "the default chosen: no row").toBeNull();
});

test("a view that names a pace of its own wins while it is shown, and the control says so (#2743)", async () => {
  await start(withFixture(demoHandlers()));
  const row = shown()!.querySelector<HTMLElement>(".tf-vt-body [role=row]")!;
  row.click();
  await until(() => location.hash.includes("/transfer/"), "the row never opened");
  await until(() => word() === "Live 2s", "the transfer's own pace never took");
  expect(live()!.title).toMatch(/^This view is read every 2s of its own while it is shown\./);
  live()!.click();
  flushSync();
  expect(items().find((one) => one.getAttribute("aria-checked") === "true")?.textContent, "the source's pace stays marked").toContain("Every 5 seconds");
  expect(text(menu())).toContain("This view is read every 2s of its own while it is shown.");
  live()!.click();
  flushSync();
  const before = read.length;
  await pass(2_100);
  expect(read).toHaveLength(before + 1);

  history.back();
  await until(() => word() === "Live 5s", "back on the yard, the source's pace again");
});

test("nothing is read while another page is in front or the window is hidden; on the return one read if the last is older than the pace", async () => {
  await start(withFixture(demoHandlers()));
  location.hash = "#/inbox";
  await until(() => shown()?.querySelector(".tf-live") == null, "the page never went behind");
  await pass(30_000);
  expect(read, "another page in front").toEqual(["a-yard "]);
  location.hash = PAGE;
  await until(() => live() !== null, "the page never came back");
  await pass(0);
  expect(read, "one read on the return").toHaveLength(2);

  hideWindow(true);
  await pass(30_000);
  expect(read, "the window hidden").toHaveLength(2);
  hideWindow(false);
  await pass(0);
  expect(read, "one read on the window's return").toHaveLength(3);

  await pass(1_000);
  hideWindow(true);
  await pass(1_000);
  hideWindow(false);
  await pass(0);
  expect(read, "back within the pace: the count goes on").toHaveLength(3);
  await pass(3_100);
  expect(read).toHaveLength(4);
});

test("a new address is not read while the window is hidden, and is read, a person's, once it is shown", async () => {
  const asked: { tab: string[] | undefined; behind: unknown }[] = [];
  await start(
    withFixture(demoHandlers(), (address, args, real) => {
      asked.push({ tab: address.state["tab"], behind: args["behind"] });
      return real(args);
    }),
  );
  hideWindow(true);
  location.hash = `${PAGE}/a-yard?tab=lanes`;
  await pass(30_000);
  expect(read, "the window hidden").toEqual(["a-yard "]);
  hideWindow(false);
  await until(() => read.length > 1, "nothing read on the return");
  expect(asked.slice(1), "the new address, as a person's first read").toEqual([{ tab: ["lanes"], behind: false }]);
});

test("the rail's open sources join the watch: a tick reads them behind, a press as a person's (#2742)", async () => {
  const handlers = withFixture(demoHandlers());
  const rail: [string, unknown][] = [];
  const pageRail = handlers["page_rail"]!;
  handlers["page_rail"] = (args) => {
    rail.push([String(args["sourceId"]), args["behind"]]);
    return pageRail(args);
  };
  await start(handlers);
  await until(() => rail.length > 0, "the rail was never read");
  rail.length = 0;
  await pass(5_100);
  expect(rail, "a tick reads the open source's rail behind").toEqual([["a-yard", true]]);
  press("r");
  await pass(0);
  expect(rail.at(-1), "a press reads it as a person's").toEqual(["a-yard", false]);
});

test("a rail source that does not answer is asked half as often each time, up to a minute, while the page's own source keeps its pace; a press asks it at once (#2770)", async () => {
  const handlers = withFixture(demoHandlers());
  handlers["add_source"]!({
    input: { id: "b-yard", display_name: "Second yard", config: { lanes: true }, adapter_kind: "wasm-fixture", base_url: "https://b.example", auth_kind: "Pat", sync_interval_secs: 900, enabled: true },
  });
  /** When each of the second yard's rail reads was asked, in seconds since the page drew. */
  const asked: number[] = [];
  const pageRail = handlers["page_rail"]!;
  handlers["page_rail"] = (args) => {
    if (args["sourceId"] !== "b-yard") return pageRail(args);
    asked.push(Math.round((Date.now() - NOON.getTime()) / 1_000));
    return Promise.reject({ code: "unreachable", message: "connection refused", source_id: "b-yard" });
  };
  await start(handlers);
  await until(() => asked.length > 0, "the second yard's rail was never read");
  const pageReads = read.length;
  await pass(130_100);
  expect(read.length - pageReads, "the page's own source answers, read every 5 s").toBe(26);
  // Asked at the show, then 10 s, 20 s, 40 s after the ask before, then a minute at most.
  expect(asked).toEqual([0, 10, 30, 70, 130]);
  press("r");
  await pass(0);
  expect(asked.at(-1), "a press asks it at once").toBe(130);
  expect(asked, "a press asks it at once").toHaveLength(6);
});

test("a read replaces only what changed, and never a block that holds a field the reader is typing in", async () => {
  let n = 0;
  const answer = (): SourceView => {
    n += 1;
    const words = (text: string) => ({ type: "text" as const, text, markdown: false });
    return {
      sections: [
        { id: "head", title: "Yard", count: null, deferred: false, blocks: [{ type: "page_head", crumbs: [], title: "Yard", chip: null, tone: null, sub: null, facts: [], actions: [] }] },
        { id: "form", title: "form", count: null, deferred: false, blocks: [words(`Form read ${n}`), words(`Beside read ${n}`)] },
        { id: "body", title: "body", count: null, deferred: false, blocks: [words(`Body read ${n}`)] },
      ],
      actions: [],
    };
  };
  await start(withFixture(demoHandlers(), answer));
  const form = shown()!.querySelector<HTMLElement>("section[data-section=form]")!;
  const body = shown()!.querySelector<HTMLElement>("section[data-section=body]")!;
  const [held, beside] = [...form.querySelectorAll<HTMLElement>(".tf-blk")];
  expect(text(held)).toBe("Form read 1");
  const field = document.createElement("input");
  held!.append(field);
  field.focus();
  field.value = "half typed";
  field.dispatchEvent(new Event("input", { bubbles: true }));

  await pass(5_100);
  expect(text(body), "the rest lands").toBe("Body read 2");
  expect(text(beside), "the block beside it in its section lands too").toBe("Beside read 2");
  expect(text(held!.querySelector(".tf-item-text")), "the block being typed in stays as drawn").toBe("Form read 1");
  expect(field.value).toBe("half typed");

  field.blur();
  await pass(5_100);
  expect(text(held!.querySelector(".tf-item-text")), "left, it lands with the next read").toBe("Form read 3");
});

test("a page head the adapter put after another block, or inside an arrangement, draws no second Live control (#2770)", async () => {
  const head = (title: string) => ({ type: "page_head" as const, crumbs: [], title, chip: null, tone: null, sub: null, facts: [], actions: [] });
  const answer = (): SourceView => ({
    sections: [
      {
        id: "body",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [{ type: "text", text: "Lanes first", markdown: false }, head("Yard"), { type: "stack", blocks: [head("Inner yard")] }],
      },
    ],
    actions: [],
  });
  await start(withFixture(demoHandlers(), answer));
  await until(() => text(shown()?.querySelector("section[data-section=body]")).includes("Inner yard"), "the view never drew");
  expect(shown()!.querySelectorAll(".tf-live"), "one Live control, the page's own").toHaveLength(1);
});

const heldNote = () => text(shown()?.querySelector(".tf-heldnote"));
const silentInBar = () => [...target.querySelectorAll(".tf-status .tf-silent")].map(text);

test("a read that fails doubles the wait up to a minute, the control says No answer and counts down, the page keeps its last answer and the status bar names the source; the first answer restores the pace (#2744)", async () => {
  let failing = false;
  await start(
    withFixture(demoHandlers(), (_address, args, real) =>
      failing ? Promise.reject({ code: "unreachable", message: "the yard does not answer", source_id: "a-yard" }) : real(args),
    ),
  );
  failing = true;
  await pass(5_100);
  expect(read).toHaveLength(2);
  expect(word()).toBe("No answer");
  expect(live()!.title).toBe("Harbour yard did not answer. Asked again in 10s.");
  expect(heldNote(), "the last answer stays under the held line, which says from when").toMatch(/^As knobas read it .*Harbour yard did not answer: the yard does not answer$/);
  expect(text(shown()?.querySelector("h1")), "still drawn").toBe("Yard Failed");
  expect(silentInBar()).toEqual(["Harbour yard does not answer"]);

  // 10 s, 20 s, 40 s, then a minute at most.
  for (const wait of [10_000, 20_000, 40_000, 60_000, 60_000]) {
    const before = read.length;
    await pass(wait - 500);
    expect(read, `not before ${wait} ms`).toHaveLength(before);
    await pass(500);
    expect(read, `at ${wait} ms`).toHaveLength(before + 1);
  }

  failing = false;
  await pass(60_100);
  expect(word(), "the first answer restores the pace").toBe("Live 5s");
  expect(silentInBar()).toEqual([]);
  const before = read.length;
  await pass(5_100);
  expect(read).toHaveLength(before + 1);
});

test("an address never read whose source does not answer still has the Live control, saying No answer and counting down (#2744)", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"], now: NOON });
  // Nothing held and nothing drawn from the mirror (#2738): the page has only the source to wait for.
  installFakeTauri({
    ...withFixture(demoHandlers(), () => Promise.reject({ code: "unreachable", message: "the yard does not answer", source_id: "a-yard" })),
    page_held: () => null,
  });
  location.hash = PAGE;
  app = mount(App, { target, props: {} });
  await until(() => text(shown()?.querySelector(".tf-cfail")).includes("could not be read"), "the failure never drew");
  expect(word()).toBe("No answer");
  expect(live()!.title).toBe("Harbour yard did not answer. Asked again in 10s.");
  await pass(10_100);
  expect(read, "asked again after twice the pace").toHaveLength(2);
});

test("a page's reads are held to four in flight per source; a tick rides the background lane, the first read and a press are a person's (#2744)", async () => {
  const lanes: boolean[] = [];
  const out: (() => void)[] = [];
  let hold = false;
  await start(
    withFixture(demoHandlers(), (_address, args, real) => {
      lanes.push(args["behind"] === true);
      if (!hold) return real(args);
      return new Promise((resolve) => out.push(() => resolve(real(args))));
    }),
  );
  expect(lanes, "the first read of an address is a person's").toEqual([false]);
  hold = true;
  for (let n = 0; n < 5; n++) press("r");
  await pass(0);
  expect(read, "four out, a fifth waits").toHaveLength(5);
  expect(out).toHaveLength(4);
  out.shift()!();
  await pass(0);
  expect(read, "one landed: the fifth goes").toHaveLength(6);
  expect(lanes.slice(1), "a press is a person's").toEqual([false, false, false, false, false]);

  await pass(30_000);
  expect(read, "no tick while reads are out").toHaveLength(6);
  hold = false;
  for (const land of out.splice(0)) land();
  await pass(5_100);
  expect(read).toHaveLength(7);
  expect(lanes.at(-1), "a tick rides the background lane").toBe(true);
});


test("each answer's rows on screen that name an item go to the catch-up, with the state each shows, and never start a run (#2746)", async () => {
  const caught: { sourceId: string; page: string; rows: { entity: string; state: string | null }[] }[] = [];
  const views: SourceView[] = [];
  const handlers = withFixture(demoHandlers(), (_address, args, real) => {
    const view = real(args) as SourceView;
    views.push(view);
    return view;
  });
  await start({
    ...handlers,
    page_catch_up: (args) => {
      caught.push(args as (typeof caught)[number]);
      return { asked: [], run_in_flight: false };
    },
  });
  await pass(0);
  expect(caught, "the first read's rows").toHaveLength(1);
  const [first] = caught;
  expect(first!.sourceId).toBe("a-yard");
  expect(first!.page).toBe("wasm-fixture:survey-desk");
  const table = views[0]!.sections.flatMap((section) => section.blocks).find((block) => block.type === "table");
  if (table?.type !== "table") throw new Error("the yard has a table");
  const drawn = [...shown()!.querySelectorAll<HTMLElement>(".tf-vt-body .tf-vt-row[data-key]")].map((row) => row.dataset["key"]);
  const expected = table.rows
    .filter((row) => drawn.includes(row.key))
    .map((row) => ({ entity: row.entity, state: row.cells[0]?.type === "state" ? row.cells[0].word : null }));
  expect(expected.length, "the yard draws rows").toBeGreaterThan(0);
  expect(first!.rows, "each row drawn, by the item it names and the word of its state").toEqual(expected);

  await pass(5_100);
  expect(caught, "a tick's answer goes too").toHaveLength(2);
  expect(runs, "the catch-up is refreshes, never a run").toEqual([]);
});

test("the catch-up reads the rows on screen in a task of its own once the answer has landed, not inside the landing (#2771)", async () => {
  let caught = 0;
  let hold = false;
  let land: (() => void) | null = null;
  await start({
    ...withFixture(demoHandlers(), (_address, args, real) => (hold ? new Promise((resolve) => (land = () => resolve(real(args)))) : real(args))),
    page_catch_up: () => {
      caught += 1;
      return { asked: [], run_in_flight: false };
    },
  });
  await pass(0);
  const before = caught;
  expect(before, "the first read's rows went").toBeGreaterThan(0);
  hold = true;
  press("r");
  await pass(0);
  expect(land, "the read is out").not.toBeNull();
  land!();
  // The landing and its drawing: every promise it chains settled, no timer run.
  for (let n = 0; n < 50; n++) await Promise.resolve();
  flushSync();
  expect(caught, "landed and drawn: the catch-up waits for a task of its own").toBe(before);
  await pass(0);
  expect(caught, "then it goes").toBe(before + 1);
});
