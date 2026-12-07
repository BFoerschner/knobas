/**
 * The right-click menu (2026-11-16): what a pick on a Builds folder sends, through fake ports.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { CheckoutSettings, CheckoutView, EntityDetail } from "../../ipc/entity";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import { createApps, type Apps } from "../openin/apps.svelte";
import TfContextMenu from "./TfContextMenu.svelte";
import type { MenuPorts } from "./ports";
import { menuThing } from "./thing";
import { runsRead } from "../builds/runs-read.svelte";

const REPO = "gitea:tidewater/payout-service";

const SETTINGS: CheckoutSettings = {
  clones_root: "/Users/mara/code",
  git: { status: "found", path: "/usr/bin/git" },
  default_application: "vscode",
  applications: [
    { id: "vscode", name: "VS Code", command: "code {path}", file_command: "code --goto {file}:{line}" },
    { id: "terminal", name: "Terminal", command: "open -a Terminal {path}", file_command: null },
  ],
};

const checkoutAt = (path: string | null): CheckoutView => ({
  repo_entity_id: REPO,
  repo_url: "https://git.example/tidewater/payout-service",
  path,
  found_by: path === null ? "nothing" : "scan",
  clones_root: "/Users/mara/code",
  clone_command: null,
  tree: null,
});

const head = (id: string, title: string, web: string | null): EntityDetail =>
  ({ row: { entity_id: id, kind: "ticket", source_id: "jira", title, updated_at: null, synced_at: "", path: null, state: null }, web_url: web, default_branch: "main" }) as unknown as EntityDetail;

let calls: Record<string, unknown[][]>;
let ports: MenuPorts;
let apps: Apps;
let cloned: string | null;
let searched: string[];
let timed: [string, string][];
let app: Record<string, unknown> | null = null;
let page: HTMLElement;
const layers = createLayers();

function record(name: string, answer: (...args: never[]) => unknown = () => undefined) {
  return (...args: unknown[]) => {
    (calls[name] ??= []).push(args);
    return Promise.resolve((answer as (...args: unknown[]) => unknown)(...args));
  };
}

beforeEach(() => {
  calls = {};
  cloned = "/Users/mara/code/payout-service";
  searched = [];
  timed = [];
  toasts.items = [];
  ports = {
    head: record("head", (id: string) => head(id, "Payout CSV export", `https://jira.example/browse/${id.slice(5)}`)) as MenuPorts["head"],
    checkout: record("checkout", () => checkoutAt(cloned)) as MenuPorts["checkout"],
    objectPage: record("objectPage", () => "https://git.example/tidewater/payout-service/src/main/src/sepa") as MenuPorts["objectPage"],
    sources: record("sources", () => [{ id: "jira", display_name: "Jira", base_url: "https://jira.example" }]) as MenuPorts["sources"],
    resolveUrl: record("resolveUrl", () => null) as MenuPorts["resolveUrl"],
    copyText: record("copyText") as MenuPorts["copyText"],
    copyLater: (text) => text.then((value) => void (calls["copyLater"] ??= []).push([value])),
    copySelection: () => ((calls["copySelection"] ??= []).push([]), true),
    openExternal: record("openExternal") as MenuPorts["openExternal"],
    openWeb: record("openWeb") as MenuPorts["openWeb"],
    submitWrite: record("submitWrite", () => ({ id: 1 })) as MenuPorts["submitWrite"],
    ackAlert: record("ackAlert") as MenuPorts["ackAlert"],
    unackAlert: record("unackAlert") as MenuPorts["unackAlert"],
    createLink: record("createLink") as MenuPorts["createLink"],
    inboxAck: record("inboxAck") as MenuPorts["inboxAck"],
    inboxDone: record("inboxDone") as MenuPorts["inboxDone"],
    clone: record("clone") as MenuPorts["clone"],
    go: (hash) => void (calls["go"] ??= []).push([hash]),
  };
  apps = createApps({
    checkoutSettings: () => Promise.resolve(SETTINGS),
    setCheckoutApplications: () => Promise.resolve(SETTINGS),
    openCheckout: (entityId, at) => ((calls["openCheckout"] ??= []).push([entityId, at]), Promise.resolve(["code", "/x"])),
    openFolder: (entityId, application, folder) => ((calls["openFolder"] ??= []).push([entityId, application, folder]), Promise.resolve(["open", "-a", "Terminal", "/x"])),
  });
  location.hash = "#/inbox";
});

afterEach(() => {
  if (app) void unmount(app);
  app = null;
  page?.remove();
  layers.reset();
  getSelection()?.removeAllRanges();
});

async function draw(html: string, props: Record<string, unknown> = {}) {
  page = document.createElement("main");
  page.className = "tf-main";
  page.innerHTML = html;
  document.body.append(page);
  app = mount(TfContextMenu, {
    target: document.body,
    props: { onsearch: (text: string) => searched.push(text), onstarttimer: (id: string, title: string) => timed.push([id, title]), canTime: true, apps, ports, layers, dev: false, ...props },
  });
  await apps.ensure();
  await settle();
}

async function settle() {
  flushSync();
  for (let i = 0; i < 4; i++) await tick();
  flushSync();
}

const menus = () => [...document.querySelectorAll<HTMLElement>("[role=menu]")];
const menu = () => menus()[0] ?? null;
const rows = (at: HTMLElement | null = menu()) => [...(at?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])].map((row) => row.dataset["item"]);
const row = (id: string, at: HTMLElement | null = menu()) => at!.querySelector<HTMLButtonElement>(`[data-item="${id}"]`)!;

function rightClick(node: Element, x = 120, y = 80, init: MouseEventInit = {}) {
  node.dispatchEvent(new PointerEvent("pointerdown", { button: 2, bubbles: true, cancelable: true }));
  const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 2, ...init });
  node.dispatchEvent(event);
  flushSync();
  return event;
}

test("a Builds folder's Mark N runs as read marks its pipelines, what the pages hold of them drawn at once, with Undo on its toast (#2543, #2630)", async () => {
  const marked: [string[], string[]][] = [];
  const unmarked: string[][] = [];
  runsRead.ports = {
    // The counts and the instants as the bridge answers them (#2568): not what this case reads.
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async ({ runs, pipelines }) => (marked.push([[...runs], [...pipelines]]), { read: ["tc:9", "tc:3"], while_running: [] }),
    unmark: async (runs) => (unmarked.push([...runs]), [...runs]),
    open: async () => false,
  };
  try {
    await runsRead.load();
    await draw(`<details><summary class="f">Payout</summary></details>`);
    // What the rail holds of them (`TfBuilds`): each row's latest failure.
    const release = runsRead.hold("rail", [
      { id: "tc:9", pipeline: "tc:Pay" },
      { id: "tc:3", pipeline: "tc:Rel" },
      { id: "tc:5", pipeline: "tc:Other" },
    ]);
    menuThing(() => ({ kind: "pipeline-folder", name: "Payout", unread: 2, pipelines: ["tc:Pay", "tc:Rel"] }))(page.querySelector(".f")!);
    rightClick(page.querySelector(".f")!);
    expect(rows()).toEqual(["read-runs", "copy-name"]);
    expect(row("read-runs").textContent).toContain("Mark 2 runs as read");
    row("read-runs").click();
    expect(runsRead.read, "drawn read before the backend answers").toEqual(new Set(["tc:9", "tc:3"]));
    await settle();
    expect(marked, "the runs held, and every failed run of the folder's pipelines").toEqual([[["tc:9", "tc:3"], ["tc:Pay", "tc:Rel"]]]);
    release();
    const toast = toasts.items.find((one) => one.action?.label === "Undo")!;
    expect(toast.text).toBe("Marked 2 runs as read");
    toast.action!.run();
    await settle();
    expect(unmarked).toEqual([["tc:9", "tc:3"]]);
  } finally {
    runsRead.forget();
  }
});
