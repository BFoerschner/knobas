/**
 * Monitors (#864, R-11.3, R-11.4), mounted over stand-in reads: the open
 * monitor's *Pause* and *Resume* queue their source's op, *Assets nothing
 * watches* queues *Create monitor*'s write, and a pending create is followed
 * across a reload.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { AssetDetail, MonitorRow, RouteDetail, UnmonitoredAsset } from "../../ipc/assets";
import type { Reached } from "../../ipc/entity";
import { EVENTS } from "../../ipc";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import type { Hear } from "../../shell/follow-write";
import { toasts } from "../../shell/toasts.svelte";
import { forgetFilters } from "../filter/filter-state.svelte";
import type { MonitorPorts } from "./TfMonitors.svelte";
import TfMonitors from "./TfMonitors.svelte";
import { sourceFacts } from "../job/source-facts.fixture";
import { refreshProbe, type RefreshProbe } from "../refresh.fixture";
import { layers } from "../layers.svelte";

const NOW = new Date("2026-10-16T14:00:00Z");

function monitor(entity_id: string, name: string, over: Partial<MonitorRow> = {}): MonitorRow {
  return {
    entity_id,
    source_id: "kuma",
    name,
    state: "up",
    monitor_type: "http",
    target: null,
    response_time_ms: 140,
    checked_at: "2026-10-16T13:59:00Z",
    uptime: [{ window: "30d", ratio: 0.9998 }],
    cert_days_remaining: null,
    web_url: null,
    tombstoned: false,
    hidden: false,
    assets: [],
    actions: ["pause_monitor"],
    refreshes: true,
    samples: [],
    bar: "u".repeat(48),
    down_since: null,
    ...over,
  };
}

const ROSTER = [
  monitor("kuma:1", "payouts /health", { assets: [{ id: "asset:r", name: "payouts", path: null, type_label: "Service" }] }),
  monitor("kuma:2", "flows-stage", { state: "down", response_time_ms: null, assets: [{ id: "asset:f", name: "flows-stage", path: null, type_label: "Container" }] }),
  monitor("kuma:3", "yard-planner", { tombstoned: true, actions: ["resume_monitor"] }),
  monitor("kuma:4", "pg-payments", { state: "warn", monitor_type: "port", response_time_ms: 1900 }),
];

const gap = (id: string, type_id: string, type_label: string, name: string): UnmonitoredAsset => ({
  id,
  type_id,
  type_label,
  monogram: "XX",
  name,
  path: null,
  environment: "prod",
  owner: "ops",
  url: null,
  monitor_on_its_way: null,
});
const UNWATCHED = [
  gap("asset:site", "site", "Site", "hel1"),
  gap("asset:pg", "database_server", "Database server", "pg-main"),
  { ...gap("route:gitea", "route", "Route", "Gitea"), url: "https://gitea.test/" },
];

const ROUTE_DETAIL = {
  route: { id: "route:gitea", name: "Gitea", url: "https://gitea.test/" },
  history: [],
  monitor_targets: [{ source_id: "kuma", display_name: "Uptime Kuma", entity: "kuma:monitors" }],
} as unknown as RouteDetail;

const DETAIL = {
  asset: { id: "asset:pg", type_id: "database_server", name: "pg-main" },
  properties: [
    { key: "host", label: "Host", value: { kind: "text", value: "db.internal" }, custom: false },
    { key: "port", label: "Port", value: { kind: "number", value: 5432 }, custom: false },
  ],
  exposes: [],
  reachable_via: [],
  monitor_targets: [{ source_id: "kuma", display_name: "Uptime Kuma", entity: "kuma:monitors" }],
} as unknown as AssetDetail;

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let writes: WriteOpPayload[];
let edits: [string, unknown[]][];
let routeEdits: [string, unknown[]][];
let acks: string[];
let unacks: string[];
/** Each `set_monitor_hidden` the page made: the monitor, and hidden or not. */
let hides: [string, boolean][];
/** The write follows the page holds, by write id: a test tells each what the queue says. */
let heard: Map<number, Hear>;
/** The page's `sync:state` listeners. */
let syncListeners: Set<(event: { payload: unknown }) => void>;
/** The page's `item:refreshed` listeners (#2105). */
let refreshes: Set<(event: { payload: unknown }) => void>;
/** The rows' *Refresh* and *Sync now* (#2138): the monitors read from their source, the sources run. */
let probe: RefreshProbe;

beforeEach(() => {
  layers.reset();
  toasts.items.splice(0);
  writes = [];
  edits = [];
  routeEdits = [];
  acks = [];
  unacks = [];
  hides = [];
  forgetFilters();
  heard = new Map();
  syncListeners = new Set();
  refreshes = new Set();
  probe = refreshProbe();
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const queued = (id: number) => ({ id }) as QueuedWrite;

function ports(over: Partial<MonitorPorts> = {}): MonitorPorts {
  return {
    monitorRoster: async () => ROSTER,
    unmonitoredAssets: async () => UNWATCHED,
    openAlerts: async () => [],
    ackAlert: async (id) => {
      acks.push(id);
      return {} as never;
    },
    unackAlert: async (id) => {
      unacks.push(id);
      return {} as never;
    },
    setMonitorHidden: async (id, hidden) => {
      hides.push([id, hidden]);
      return hidden;
    },
    submitWrite: async (payload) => {
      writes.push(payload);
      return queued(writes.length);
    },
    getAsset: async () => DETAIL,
    editAsset: async (id, list) => {
      edits.push([id, list]);
      return {} as never;
    },
    getRoute: async () => ROUTE_DETAIL,
    editRoute: async (id, list) => {
      routeEdits.push([id, list]);
      return {} as never;
    },
    listSources: async () => [sourceFacts("kuma", { display_name: "Uptime Kuma" }), sourceFacts("jira", { display_name: "Jira" })],
    listContexts: async () => [],
    getEntity: async (id) => {
      if (id !== "jira:PAY-231") throw { code: "not_found" };
      return { row: { entity_id: id, kind: "ticket" } } as never;
    },
    jobReach: async (id): Promise<Reached[]> =>
      id === "jira:PAY-231" ? [{ entity_id: "asset:f", kind: "asset", step: "asset:f", origin: { kind: "own" } as never }] : [],
    listen: async (event, handler) => {
      if (event === EVENTS.itemRefreshed) {
        refreshes.add(handler);
        return () => refreshes.delete(handler);
      }
      if (event !== EVENTS.syncState) return () => {};
      syncListeners.add(handler);
      return () => syncListeners.delete(handler);
    },
    follower: () => ({
      follow(id, hear) {
        heard.set(id, hear);
        return () => heard.delete(id);
      },
    }),
    refresh: probe.ports,
    ...over,
  };
}

async function settle() {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

async function draw(rest: string[], job: string | null = "PAY-231", stand: MonitorPorts = ports()) {
  view = mount(TfMonitors, { target, props: { ready: true, rest, job, ports: stand, now: NOW } });
  await settle();
}

const text = (el: Element | null) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
/**
 * The roster's monitors shown (`.tf-mon-row`; one the typed words leave out stays drawn, `hidden`, the ux24 pass), or on
 * *Assets nothing watches* its table's rows.
 */
const rows = () => [...target.querySelectorAll(".tf-mon-row:not([hidden]), tbody tr")];
/** The open monitor beside the roster (`#/monitors/at/<id>`), where its actions are. */
const panel = () => target.querySelector(".tf-mon-panel")!;
const button = (tr: Element, label: string) =>
  [...tr.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === label);

test("Pause and Resume queue the source's op for that monitor", async () => {
  await draw(["at", "kuma:1"]);
  button(panel(), "Pause")!.click();
  await settle();
  unmount(view!);
  view = null;
  await draw(["at", "kuma:3"]);
  button(panel(), "Resume")!.click();
  await settle();
  expect(writes).toEqual([{ PauseMonitor: { entity: "kuma:1" } }, { ResumeMonitor: { entity: "kuma:3" } }]);
  expect(toasts.items.map((t) => t.text).filter((t) => t.startsWith("Queued:"))).toEqual([
    "Queued: pause payouts /health.",
    "Queued: resume yard-planner.",
  ]);
});

test("Create monitor opens prefilled as TCP, records the name on the asset, then queues the create with its kind", async () => {
  await draw(["unmonitored"]);
  button(rows()[0]!, "Create monitor…")!.click();
  await settle();
  const dialog = document.querySelector(".tf-dialog")!;
  expect(text(dialog.querySelector("h2"))).toBe("Create a monitor for pg-main");
  const inputs = [...dialog.querySelectorAll<HTMLInputElement>("input")];
  expect(inputs.map((input) => input.value)).toEqual(["pg-main", "db.internal:5432"]);
  expect(dialog.querySelector<HTMLSelectElement>("select")!.value).toBe("tcp");
  expect(text(dialog.querySelector(".tf-note"))).toBe("Created in Uptime Kuma through the write queue, attached to this asset.");

  [...dialog.querySelectorAll<HTMLButtonElement>("footer button")].find((b) => text(b) === "Create monitor")!.click();
  await settle();
  expect(edits).toEqual([["asset:pg", [{ field: "monitors", added: ["pg-main"] }]]]);
  expect(writes).toEqual([{ CreateMonitor: { entity: "kuma:monitors", name: "pg-main", url: "db.internal:5432", kind: "tcp" } }]);
  expect(document.querySelector(".tf-dialog")).toBeNull();
  expect(toasts.items.map((t) => t.text)).toContain("Queued: create monitor for pg-main.");
});

test("a create the backend refuses stays open and says why", async () => {
  await draw(["unmonitored"], null, ports({ submitWrite: async () => Promise.reject({ code: "invalid", message: "no Docker host" }) }));
  button(rows()[0]!, "Create monitor…")!.click();
  await settle();
  const dialog = document.querySelector(".tf-dialog")!;
  [...dialog.querySelectorAll<HTMLButtonElement>("footer button")].find((b) => text(b) === "Create monitor")!.click();
  await settle();
  expect(text(document.querySelector(".tf-dialog [role='alert']"))).toContain("no Docker host");
});

// -- a create on its way (#1959) ----------------------------------------------

const onItsWay = (id: number, state: QueuedWrite["state"], detail: string | null = null) =>
  ({ id, state, detail, op: "create_monitor" }) as QueuedWrite;

/** The unwatched list as the backend reads it, with `going` on pg-main's row: the create the queue holds for its name. */
function withCreate(going: () => QueuedWrite | null): Pick<MonitorPorts, "unmonitoredAssets"> {
  return {
    unmonitoredAssets: async () => UNWATCHED.map((row) => (row.id === "asset:pg" ? { ...row, monitor_on_its_way: going() } : row)),
  };
}

test("after a reload, a pending create is followed: held on drift, it gives Create monitor back", async () => {
  let going: QueuedWrite | null = onItsWay(7, "pending");
  await draw(["unmonitored"], null, ports(withCreate(() => going)));
  expect([...heard.keys()]).toEqual([7]);
  going = null;
  heard.get(7)!(onItsWay(7, "held"));
  await settle();
  expect(button(rows()[0]!, "Create monitor…")).toBeDefined();
  expect(heard.size).toBe(0);
});
