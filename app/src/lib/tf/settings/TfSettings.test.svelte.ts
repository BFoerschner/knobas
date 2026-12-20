/**
 * Settings › Sources and a source's page (#830), against stand-ins for every
 * command, so what each button sends is what the test reads.
 *
 * `update_source` and `backfill_source` are the two commands this ticket is
 * the first UI for; their live behaviour is `crates/knobas-app/tests/it`'s.
 */
import { pageContext } from "../kept-pages.svelte";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { newSourceDraft, sourceDrafts } from "./source-drafts.svelte";

import type { TicketViewRow } from "../../ipc/search";
import type {
  AdapterPreview,
  AdapterStatus,
  CredentialHealth,
  SourceSummary,
  SyncRunRow,
  UpdatePreview,
} from "../../ipc/sources";
import { GITEA_SCHEMA, JIRA_SCHEMA } from "../../sources/fixtures";
import { createLayers } from "../layers.svelte";
import type { SettingsPorts } from "./ports";
import type { Hold } from "./settings";
import TfSettings from "./TfSettings.svelte";
import { createHealth, type Health } from "../../shell/health.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  location.hash = "";
  sourceDrafts.reset();
  newSourceDraft.forget();
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const NOW = new Date("2026-10-15T14:30:00Z");
const AGO = (min: number) => new Date(NOW.getTime() - min * 60_000).toISOString();
const ticket = { id: "ticket", label: "Ticket", plural: "Tickets", monogram: "TK", full_sync_exhaustive: true };

function healthOf(id: string, state: CredentialHealth["state"]): CredentialHealth {
  return { source_id: id, state, checked_at: AGO(38), detail: null, secret_expires_at: null };
}

function summary(id: string, name: string, state: CredentialHealth["state"], over: Partial<SourceSummary> = {}): SourceSummary {
  return {
    id,
    adapter_kind: id,
    display_name: name,
    base_url: id === "jira" ? "https://jira.tidewater.example" : "https://teamcity.tidewater.example",
    enabled: true,
    sync_interval_secs: 300,
    sync_by_hand: false,
    // A field besides the user, so Save is seen to send the config whole:
    // `update_source` replaces it, and a field left out is lost.
    config: { username: "mara", projects: ["TW", "OPS"] },
    health: healthOf(id, state),
    last_run: {
      id: id === "jira" ? 1 : 2,
      source_id: id,
      trigger: "schedule",
      started_at: AGO(5),
      finished_at: AGO(4),
      outcome: state === "unauthorized" ? "unauthorized" : "ok",
      upserted: 12,
      deleted: 0,
      swept: 0,
      error: state === "unauthorized" ? "401 Unauthorized" : null,
      cursor_after: null,
    },
    next_run_at: null,
    item_count: 177,
    auth_kind: "UserPassword",
    kinds: [ticket],
    roles: [],
    role_misses: [],
    account_stored: false,
    ...over,
  };
}

const SOURCES = [summary("jira", "Jira", "ok"), summary("teamcity", "TeamCity", "unauthorized")];

function createHealthStub() {
  let rows = $state<CredentialHealth[]>([]);
  return {
    patched: [] as CredentialHealth[],
    get(id: string) {
      return rows.find((row) => row.source_id === id) ?? null;
    },
    patch(next: CredentialHealth) {
      this.patched.push(next);
      rows = [...rows.filter((row) => row.source_id !== next.source_id), next];
    },
    replace(next: CredentialHealth[]) {
      rows = next;
    },
  };
}

function ports(over: Partial<SettingsPorts> = {}): SettingsPorts {
  const runs: SyncRunRow[] = SOURCES.map((source) => source.last_run!);
  return {
    listSources: vi.fn(() => Promise.resolve(SOURCES)),
    listAdapters: vi.fn(() =>
      Promise.resolve([
        {
          id: "jira",
          adapter_kind: "jira",
          name: "Jira Data Center",
          capabilities: [],
          adapter_version: "1",
          auth_methods: ["UserPassword" as const],
          accepts_account: false,
          min_sync_interval_secs: 60,
          by_hand_by_default: false,
          roles: [],
          source_actions: [],
          clone_from: [],
          url_forms: [],
          write_ops: [],
          entity_kinds: [ticket],
          config_schema: JIRA_SCHEMA,
          payload_paths: [],
        },
      ]),
    ),
    syncStatus: vi.fn(() => Promise.resolve([])),
    listSyncRuns: vi.fn((id: string) => Promise.resolve(runs.filter((run) => run.source_id === id))),
    updateSource: vi.fn((id: string, patch) =>
      Promise.resolve({ ...SOURCES.find((source) => source.id === id)!, ...(patch as object) } as SourceSummary),
    ),
    backfillSource: vi.fn(() => Promise.resolve(41)),
    acceptTombstones: vi.fn(() => Promise.resolve(43)),
    deleteSource: vi.fn(() => Promise.resolve()),
    setSourceSecret: vi.fn((id: string) => Promise.resolve(healthOf(id, "ok"))),
    testSource: vi.fn(() =>
      Promise.resolve({
        ok: true,
        account: "mara",
        server_version: "9.12.4",
        secret_expires_at: null,
        error: null,
        code: null,
        elapsed_ms: 214,
        detail: null,
        discovered: {},
      }),
    ),
    syncNow: vi.fn(() => Promise.resolve(42)),
    syncAll: vi.fn(() => Promise.resolve([1, 2])),
    addSource: vi.fn(() => Promise.reject(new Error("not in this test"))),
    previewInstallAdapter: vi.fn(() => Promise.reject(new Error("not in this test"))),
    installAdapter: vi.fn(() => Promise.reject(new Error("not in this test"))),
    listInstalledAdapters: vi.fn(() => Promise.resolve([])),
    checkAdapterUpdates: vi.fn(() => Promise.resolve([])),
    previewUpdateAdapter: vi.fn(() => Promise.reject(new Error("not in this test"))),
    updateAdapter: vi.fn(() => Promise.reject(new Error("not in this test"))),
    switchAdapterPermission: vi.fn(() => Promise.reject(new Error("not in this test"))),
    installedPages: vi.fn(() => Promise.resolve([])),
    setPageHidden: vi.fn(() => Promise.reject(new Error("not in this test"))),
    countedOnNav: vi.fn(() => Promise.resolve(true)),
    setCountedOnNav: vi.fn(() => Promise.reject(new Error("not in this test"))),
    uninstallAdapter: vi.fn(() => Promise.resolve()),
    listen: vi.fn(() => Promise.resolve(() => {})),
    ticketViews: vi.fn(() => Promise.resolve(JIRA_VIEWS.map((row) => ({ ...row })))),
    hideSavedView: vi.fn(() => Promise.resolve()),
    appStatus: vi.fn(() => Promise.resolve({ secrets_in_memory: false })),
    runEmbeddedHtml: vi.fn(() => Promise.resolve(true)),
    setRunEmbeddedHtml: vi.fn((_id: string, on: boolean) => Promise.resolve(on)),
    ...over,
  };
}

/** The Jira views the `jira` source keeps (#878): a board with tickets in an unsynced project, a hidden filter. */
const JIRA_VIEWS: TicketViewRow[] = [
  ["jira-board-21", "Payments and Ops flow", "board", "kanban", false, [{ project: "WEB", count: 3 }], 18],
  ["jira-filter-10300", "PAY without a fix version", "filter", null, true, [], 4],
].map(([id, name, kind, type, hidden, unsynced, count], position) => ({
  id: id as string,
  name: name as string,
  group: kind === "board" ? "Jira boards" : "Jira filters",
  position,
  query: "",
  layout: "board" as const,
  columns: [],
  lanes: "none" as const,
  card_fields: [],
  list_columns: ["key" as const],
  list_sort: null,
  show_all: false,
  saved_view: `jira:${(id as string).replace("jira-", "")}`,
  count: count as number,
  unreadable: null,
  saved_view_source: {
    kind: kind as "board" | "filter",
    system: "Jira",
    board_type: type as string | null,
    source_query: "",
    sub_query: null,
    sprint: null,
    last_read: "",
    web_url: null,
    hidden: hidden as boolean,
    new: false,
    unsynced: unsynced as { project: string; count: number }[],
  },
}));

async function settle() {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

// A page keep-alive holds hidden (#2249): `open` mounts Settings inside it.
const page = $state({ shown: true });
const context = pageContext(() => page.shown);
let clockReads = 0;

async function open(rest: string[], p: SettingsPorts = ports(), health = createHealthStub()) {
  view = mount(TfSettings, {
    target,
    context,
    props: { rest, job: null, ready: true, ports: p, health, layers: createLayers(), now: () => ((clockReads += 1), NOW) },
  });
  await settle();
  return { p, health };
}

function button(text: string): HTMLButtonElement {
  const found = [...target.querySelectorAll("button")].find((el) => el.textContent?.trim() === text);
  if (!found) throw new Error(`no button "${text}"`);
  return found;
}

function type(selector: string, value: string) {
  const input = target.querySelector<HTMLInputElement>(selector)!;
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function field(key: string): HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement {
  const found = target.querySelector<HTMLInputElement>(`#tf-src-cfg-${key}`);
  if (!found) throw new Error(`no config field ${key}`);
  return found;
}

function section(heading: string): HTMLElement {
  const found = [...target.querySelectorAll<HTMLElement>(".tf-stg-sec")].find(
    (sec) => sec.querySelector("h2")?.textContent === heading,
  );
  if (!found) throw new Error(`no section "${heading}"`);
  return found;
}

function sectionButton(heading: string, text: string): HTMLButtonElement {
  const found = [...section(heading).querySelectorAll("button")].find((el) => el.textContent?.trim() === text);
  if (!found) throw new Error(`no button "${text}" in ${heading}`);
  return found;
}

/** What `install_adapter` answers for [`SURVEYS`]'s manifest. */
function installAnswer() {
  return {
    adapter_kind: "wasm-fixture",
    adapter_version: "0.1.0",
    interface_version: "1.0.0",
    source_url: "/releases/knobas-adapter.json",
    tag: null,
    artifact_sha256: "a".repeat(64),
    hosts: ["{base_url}", "api.example.com", "{mirror}"],
    template: SURVEYS,
  };
}

/** The dialog over Add a source: *Install <name>?* (#2031). */
function confirmDialog(): HTMLElement {
  const found = [...target.querySelectorAll<HTMLElement>('.tf-dialog[role="dialog"]')];
  if (found.length < 2) throw new Error("no dialog over the dialog");
  return found.at(-1)!;
}

function confirmButton(text: string): HTMLButtonElement {
  const found = [...confirmDialog().querySelectorAll("button")].find((el) => el.textContent?.trim() === text);
  if (!found) throw new Error(`no button "${text}" in the dialog over the dialog`);
  return found;
}

function adaptersSection(): HTMLElement {
  const found = target.querySelector<HTMLElement>('section[aria-labelledby="tf-ext-h"]');
  if (!found) throw new Error("no Installed adapters section");
  return found;
}

/**
 * Settings over a real health store: its membership is what the shell's
 * status bar re-reads its source list on, since no event says a source went.
 */
async function openLive(rest: string[], p: SettingsPorts) {
  const store = createHealth({ credentialHealth: () => Promise.resolve([]), listen: () => Promise.resolve(() => {}) });
  view = mount(TfSettings, {
    target,
    props: { rest, job: null, ready: true, ports: p, health: store, layers: createLayers(), now: () => NOW },
  });
  await settle();
  return store;
}

const members = (store: Health) => store.all.map((row) => row.source_id);

/** The fixture component's template as `list_adapters` answers it once installed (#1202). */
const SURVEYS = {
  id: "wasm-fixture",
  adapter_kind: "wasm-fixture",
  name: "Harbour surveys",
  capabilities: [],
  adapter_version: "0.1.0",
  auth_methods: ["Pat" as const],
  accepts_account: false,
  min_sync_interval_secs: 60,
  by_hand_by_default: false,
  roles: [{ role: "wasm-fixture:survey-desk", reads: [] }],
  source_actions: [],
  write_ops: [],
  entity_kinds: [{ id: "survey", label: "Survey", plural: "Surveys", monogram: "SV", full_sync_exhaustive: true }],
  config_schema: {
    type: "object",
    properties: { fault: { type: "string", enum: ["none", "unauthorized", "unreachable", "swallow_sink"] } },
    additionalProperties: false,
  },
  payload_paths: [],
  clone_from: [],
  url_forms: [],
};

test("Save sends what changed in the connection through update_source", async () => {
  const { p } = await open(["source", "jira"]);
  expect(button("Save connection").disabled).toBe(true);

  type("#tf-src-address", "https://jira2.tidewater.example");
  type("#tf-src-user", "mlindqvist");
  button("Save connection").click();
  await settle();

  expect(p.updateSource).toHaveBeenCalledWith("jira", {
    base_url: "https://jira2.tidewater.example",
    config: { username: "mlindqvist", projects: ["TW", "OPS"] },
  });
});

test("saving keeps a field id the sync recorded after the page was read, beside one the reader typed (#1021)", async () => {
  const recorded = summary("jira", "Jira", "ok", {
    config: { username: "mara", projects: ["TW", "OPS"], sprint_field: "customfield_10107" },
  });
  const listSources = vi.fn().mockResolvedValueOnce(SOURCES).mockResolvedValue([recorded, SOURCES[1]!]);
  const { p } = await open(["source", "jira"], ports({ listSources }));
  // The page was read before the sync recorded the sprint id.
  expect(field("sprint_field").value).toBe("");

  type("#tf-src-cfg-epic_link_field", "customfield_10108");
  sectionButton("What it syncs", "Save sync settings").click();
  await settle();
  expect(p.updateSource).toHaveBeenLastCalledWith("jira", {
    config: {
      username: "mara",
      projects: ["TW", "OPS"],
      sprint_field: "customfield_10107",
      epic_link_field: "customfield_10108",
    },
  });

  // The Connection's Save reads the stored config again too.
  type("#tf-src-user", "mlindqvist");
  sectionButton("Connection", "Save connection").click();
  await settle();
  expect(p.updateSource).toHaveBeenLastCalledWith("jira", {
    config: { username: "mlindqvist", projects: ["TW", "OPS"], sprint_field: "customfield_10107" },
  });
});

function dialog(): HTMLElement {
  const found = target.querySelector<HTMLElement>('.tf-dialog[role="dialog"]');
  if (!found) throw new Error("no dialog");
  return found;
}

function dialogButton(text: string): HTMLButtonElement {
  const found = [...dialog().querySelectorAll("button")].find((el) => el.textContent?.trim() === text);
  if (!found) throw new Error(`no dialog button "${text}"`);
  return found;
}

test("Add a source: the generated form, Test connection's fills, then one add_source (#903)", async () => {
  const added = summary("jira-2", "Jira Data Center", "ok");
  const p = ports({
    addSource: vi.fn(() => Promise.resolve(added)),
    testSource: vi.fn(() =>
      Promise.resolve({
        ok: true,
        account: "mara",
        server_version: "9.12.4",
        secret_expires_at: null,
        error: null,
        code: null,
        elapsed_ms: 214,
        detail: null,
        discovered: { epic_link_field: "customfield_10101", sprint_field: "customfield_10107" },
      }),
    ),
  });
  await open([], p);
  button("Add a source…").click();
  await settle();
  dialog().querySelector<HTMLInputElement>(".tf-radio input")!.click();
  flushSync();

  // Generated from the chosen adapter's schema: no per-adapter branch.
  expect(dialog().querySelector("#tf-add-cfg-projects")).not.toBeNull();
  // The adapter's kind is taken here, so the form offers the next free id and starts with nothing to fix (F-624).
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-id")!.value).toBe("jira-2");
  expect(dialogButton("Add source").disabled).toBe(true);

  type("#tf-add-id", "jira-2");
  type("#tf-add-address", "https://jira2.tidewater.example");
  type("#tf-add-secret", "hunter2");
  type("#tf-add-cfg-sprint_field", "customfield_99");
  dialogButton("Test connection").click();
  await settle();

  expect(p.testSource).toHaveBeenCalledWith({
    source_id: null,
    adapter_kind: "jira",
    base_url: "https://jira2.tidewater.example",
    auth_kind: "UserPassword",
    config: { flavor: "datacenter", sprint_field: "customfield_99" },
    secret: { value: "hunter2", account: null },
  });
  expect(dialog().textContent).toContain("Connected as mara · 9.12.4 · 214 ms");
  // The identity fill (#82) and the discovered fill (#297), only into empty fields.
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-cfg-username")!.value).toBe("mara");
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-cfg-epic_link_field")!.value).toBe("customfield_10101");
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-cfg-sprint_field")!.value).toBe("customfield_99");

  dialogButton("Add source").click();
  await settle();
  expect(p.addSource).toHaveBeenCalledWith({
    id: "jira-2",
    adapter_kind: "jira",
    display_name: "Jira Data Center",
    base_url: "https://jira2.tidewater.example",
    auth_kind: "UserPassword",
    config: {
      flavor: "datacenter",
      username: "mara",
      epic_link_field: "customfield_10101",
      sprint_field: "customfield_99",
    },
    secret: { value: "hunter2", account: null },
    sync_interval_secs: 900,
    sync_by_hand: false,
    enabled: true,
  });
  expect(target.querySelector('[role="dialog"]')).toBeNull();
  // The list is read again, so the new source has its row.
  expect(p.listSources).toHaveBeenCalledTimes(2);
  // And its page opens (ux31), where its first sync's walk draws.
  expect(location.hash).toBe("#/settings/source/jira-2");
});

test("Add a source shows each permission an adapter asks for beside its hosts, and whose sentence it is (#2659)", async () => {
  const p = ports({
    previewInstallAdapter: vi.fn(() =>
      Promise.resolve({
        ...previewAnswer(),
        permissions: [
          { id: "credential", required: true, without: "Signing in behind SSO fails." },
          { id: "passwords", required: false, without: "No secret reads." },
        ],
      }),
    ),
    installAdapter: vi.fn(() => Promise.resolve(installAnswer())),
  });
  await open([], p);
  button("Add a source…").click();
  await settle();
  type("#tf-add-manifest", "/releases/knobas-adapter.json");
  dialogButton("Install…").click();
  await settle();

  const terms = [...confirmDialog().querySelectorAll(".tf-facts dt")].map((dt) => dt.textContent);
  expect(terms.slice(4, 6)).toEqual(["Hosts", "Permissions"]);
  expect([...confirmDialog().querySelectorAll(".tf-ext-perms li")].map((li) => li.textContent)).toEqual([
    "It sees the password or token you give each of its sources, and the account beside it, so it can sign in by itself. Required. Without it: \u201cSigning in behind SSO fails.\u201d",
    "It reads passwords from the hosts above, and knobas cannot check what it does with them. Optional. Without it: \u201cNo secret reads.\u201d",
  ]);
  expect(confirmDialog().querySelector(".tf-ext-perm-note")?.textContent).toBe(
    "The quoted sentences are the author's. knobas enforces only a denial: what the adapter does not hold, it cannot use.",
  );
  confirmButton("Install").click();
  await settle();
  expect(p.installAdapter).toHaveBeenCalledWith("/releases/knobas-adapter.json", "c".repeat(64), []);
});

test("Cancel on Install <name>? installs nothing and offers nothing new (#2031)", async () => {
  const p = ports({ previewInstallAdapter: vi.fn(() => Promise.resolve(previewAnswer())) });
  await open([], p);
  button("Add a source…").click();
  await settle();
  type("#tf-add-manifest", "/releases/knobas-adapter.json");
  dialogButton("Install…").click();
  await settle();
  confirmButton("Cancel").click();
  await settle();

  expect(p.installAdapter).not.toHaveBeenCalled();
  expect(target.querySelectorAll('.tf-dialog[role="dialog"]')).toHaveLength(1);
  expect(dialog().querySelectorAll(".tf-radio label")).toHaveLength(1);
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-manifest")!.value).toBe("/releases/knobas-adapter.json");
});

test("Remove asks whether to keep what the source synced, and keeps it unless told otherwise", async () => {
  const { p } = await open(["source", "jira"]);
  button("Remove…").click();
  flushSync();
  expect(target.querySelector('[role="dialog"]')?.textContent).toContain("Keep what it synced");
  button("Remove").click();
  await settle();
  expect(p.deleteSource).toHaveBeenLastCalledWith("jira", false);
  expect(location.hash).toBe("#/settings");

  location.hash = "";
  unmount(view!);
  const second = await open(["source", "jira"]);
  button("Remove…").click();
  flushSync();
  const radios = target.querySelectorAll<HTMLInputElement>('[role="dialog"] input[type="radio"]');
  radios[1]!.click();
  flushSync();
  button("Remove").click();
  await settle();
  expect(second.p.deleteSource).toHaveBeenLastCalledWith("jira", true);
});

/** Whether a button is off, the way one that keeps its focus is: by `aria-disabled`. */
const off = (text: string) => button(text).getAttribute("aria-disabled") === "true";

/** Opens Jira's page with a *Backfill* that is refused once `meanwhile` events have reached the window. */
async function refusedBackfill(code: string, meanwhile: { running: boolean }[]) {
  const heard: ((event: { payload: unknown }) => void)[] = [];
  const say = (running: boolean) => {
    const status = { source_id: "jira", running, run_id: 7, started_at: running ? AGO(0) : null, last_finished_at: AGO(4) };
    for (const tell of heard) tell({ payload: { ...status, last_outcome: "ok", backoff_until: null, next_run_at: null } });
    flushSync();
  };
  let refuse: (cause: unknown) => void = () => {};
  const p = ports({
    listen: vi.fn((event: string, tell: (event: { payload: unknown }) => void) => {
      if (event === "sync:state") heard.push(tell);
      return Promise.resolve(() => {});
    }) as unknown as SettingsPorts["listen"],
    backfillSource: vi.fn(() => new Promise<number>((_, reject) => (refuse = reject))),
  });
  await open(["source", "jira"], p);
  button("Backfill").click();
  await settle();
  for (const { running } of meanwhile) say(running);
  refuse({ code, message: "refused", source_id: "jira" });
  await settle();
  return { say };
}

// #3135: `conflict` means that a sync is running, which this page had not heard of when *Backfill* was pressed.
test("a refused Backfill leaves the running sync shown, until that sync ends (#3135)", async () => {
  const { say } = await refusedBackfill("conflict", [{ running: true }]);
  expect(off("Backfill")).toBe(true);
  say(false);
  await settle();
  expect(off("Backfill")).toBe(false);
});

test("a refused Backfill whose sync ended meanwhile shows it ended (#3135)", async () => {
  await refusedBackfill("conflict", [{ running: true }, { running: false }]);
  expect(off("Backfill")).toBe(false);
});

test.each(["not_ready", "unauthorized"])("a Backfill that fails with %s is marked as stopped", async (code) => {
  await refusedBackfill(code, []);
  expect(off("Backfill")).toBe(false);
});

const HOLD: Hold = { kind: "build", plural: "builds", tombstones: 16, live: 20, accepted: false };

/** TeamCity's page with a removal held back (#2702), and the accept answered by `accept`, which also tells the health. */
async function heldPage(accept: (tell: (hold: Hold | null) => void) => Promise<number>, standing: Hold = HOLD) {
  const held = summary("teamcity", "TeamCity", "unauthorized", { health: { ...healthOf("teamcity", "unauthorized"), hold: standing } });
  const health = createHealthStub();
  const heard: ((event: { payload: unknown }) => void)[] = [];
  const p = ports({
    listSources: vi.fn(() => Promise.resolve([SOURCES[0]!, held])),
    listen: vi.fn((event: string, tell: (event: { payload: unknown }) => void) => {
      if (event === "sync:state") heard.push(tell);
      return Promise.resolve(() => {});
    }) as unknown as SettingsPorts["listen"],
    acceptTombstones: vi.fn(() =>
      accept((hold) => health.patch(hold ? { ...healthOf("teamcity", "unauthorized"), hold } : healthOf("teamcity", "ok"))),
    ),
  });
  await open(["source", "teamcity"], p, health);
  const say = (running: boolean) => {
    const status = { source_id: "teamcity", running, run_id: 7, started_at: running ? AGO(0) : null, last_finished_at: AGO(4) };
    for (const tell of heard) tell({ payload: { ...status, last_outcome: "unauthorized", backoff_until: null, next_run_at: null } });
    flushSync();
  };
  return { p, say, alert: () => target.querySelector('[role="alert"]')?.textContent ?? "" };
}

test("a run held back for removing most of a kind says so on top, and Accept removal accepts it once and syncs (#2702)", async () => {
  const { p, alert } = await heldPage((tell) => {
    tell({ ...HOLD, accepted: true });
    return Promise.resolve(43);
  });
  expect(alert()).toContain(
    "A sync of TeamCity would have removed 16 of 20 builds, so nothing changed. If the password changed or stopped working, re-enter it; if they were removed in TeamCity, accept the removal.",
  );
  expect(alert()).not.toContain("Sign-in failed");
  expect(button("Re-enter password…")).toBeTruthy();

  button("Accept removal").click();
  await settle();

  expect(p.acceptTombstones).toHaveBeenCalledTimes(1);
  expect(p.acceptTombstones).toHaveBeenCalledWith("teamcity", HOLD);
  expect(p.syncNow).not.toHaveBeenCalled();
  expect(alert()).toContain("Removal accepted. The next sync of TeamCity removes the 16 builds it no longer finds.");
  expect([...target.querySelectorAll("button")].some((el) => el.textContent?.trim() === "Accept removal")).toBe(false);
});

test("a first sync held over the items a removed source left says so, and Accept removal accepts it (#3232)", async () => {
  const first = { ...HOLD, tombstones: 3, live: 200, no_position: true };
  const { p, alert } = await heldPage((tell) => {
    tell({ ...first, accepted: true });
    return Promise.resolve(43);
  }, first);
  expect(alert()).toContain(
    "knobas already holds items of TeamCity, and this sync had no earlier one to go on from. It would have removed 3 of 200 builds that it did not find, so nothing changed. If they were removed in TeamCity, accept the removal. If TeamCity may not list them yet, sync again later. If the password is wrong, re-enter it.",
  );
  button("Accept removal").click();
  await settle();
  expect(p.acceptTombstones).toHaveBeenCalledWith("teamcity", first);
  expect(alert()).toContain("Removal accepted. The next sync of TeamCity removes the 3 builds it no longer finds.");
});

test("a sync held over items no sync has found says so (#3249)", async () => {
  const { alert } = await heldPage(() => Promise.resolve(43), { ...HOLD, tombstones: 1, never_handed: true });
  expect(alert()).toContain(
    "A sync of TeamCity would have removed 1 of 20 builds, so nothing changed. knobas held some of them before TeamCity was added, and no sync since has found them. If they were removed in TeamCity, accept the removal. If TeamCity may not list them yet, sync again later. If the password is wrong, re-enter it.",
  );
  expect(alert()).not.toContain("did not read everything");
});

test.each<Partial<Hold>>([{}, { no_position: true }, { never_handed: true }])("a held sync that left something out says what, whatever held it: %o (#3249)", async (why) => {
  const { alert } = await heldPage(() => Promise.resolve(43), { ...HOLD, ...why, left_out: "boards not read: board-21. " });
  expect(alert()).toContain("would have removed 16 of 20 builds");
  expect(alert()).toContain(
    "This sync also did not read everything: boards not read: board-21. If the items it would have removed may be in the part it did not read, sync again later. If you accept, knobas removes those items until a sync reads them again.",
  );
});

// #3137: an accept ends with its run, and that run can be over before the command's answer is read.
test("an accept whose run failed at once is asked for again", async () => {
  const { alert } = await heldPage((tell) => {
    tell({ ...HOLD, accepted: true });
    tell(HOLD);
    return Promise.resolve(43);
  });
  button("Accept removal").click();
  await settle();
  expect(alert()).toContain("accept the removal");
  expect(button("Accept removal")).toBeTruthy();
});

test("the alert names every kind it accepts (#3137)", async () => {
  const others = [
    { kind: "branch", plural: "branches", tombstones: 12, live: 15 },
    { kind: "repo", plural: "repositories", tombstones: 11, live: 12 },
  ];
  const several = { ...HOLD, others };
  const { p, alert } = await heldPage((tell) => {
    tell({ ...several, accepted: true });
    return Promise.resolve(43);
  }, several);
  expect(alert()).toContain("would have removed 16 of 20 builds, 12 of 15 branches and 11 of 12 repositories, so nothing changed.");
  button("Accept removal").click();
  await settle();
  expect(p.acceptTombstones).toHaveBeenCalledWith("teamcity", several);
  expect(alert()).toContain("removes the 16 builds, 12 branches and 11 repositories it no longer finds.");
});

test("a refused accept for a changed removal shows the new one (#3137)", async () => {
  const { alert } = await heldPage((tell) => {
    tell({ ...HOLD, kind: "branch", plural: "branches", tombstones: 40, live: 50 });
    return Promise.reject({ code: "not_found", message: "what would be removed has changed", source_id: "teamcity" });
  });
  button("Accept removal").click();
  await settle();
  expect(alert()).toContain("would have removed 40 of 50 branches");
  expect(off("Accept removal")).toBe(false);
  expect(off("Sync now")).toBe(false);
});

test("a refused Accept removal leaves the running sync shown, until that sync ends (#3137)", async () => {
  let refuse: (cause: unknown) => void = () => {};
  const { say } = await heldPage(() => new Promise((_, reject) => (refuse = reject)));
  button("Accept removal").click();
  await settle();
  say(true);
  refuse({ code: "conflict", message: "a sync is running. Press Accept removal again when it has ended.", source_id: "teamcity" });
  await settle();
  expect(off("Sync now")).toBe(true);
  expect(off("Accept removal")).toBe(true);
  say(false);
  await settle();
  expect(off("Accept removal")).toBe(false);
});

test("while a removal waits for an answer Backfill is off and says why, and Accept removal is off while a sync runs (#3137)", async () => {
  const { p, say } = await heldPage(() => Promise.resolve(43));
  expect(off("Backfill")).toBe(true);
  expect(button("Backfill").title).toBe("A removal waits for your answer");
  button("Backfill").click();
  await settle();
  expect(p.backfillSource).not.toHaveBeenCalled();

  expect(off("Accept removal")).toBe(false);
  say(true);
  expect(off("Accept removal")).toBe(true);
  expect(button("Accept removal").title).toBe("TeamCity is syncing");
  button("Accept removal").click();
  await settle();
  expect(p.acceptTombstones).not.toHaveBeenCalled();
});

test("Add a source shows a refused install with its reason, and offers nothing new (#1202)", async () => {
  const p = ports({
    previewInstallAdapter: vi.fn(() =>
      Promise.reject({
        code: "invalid",
        message:
          "install refused: the adapter's role claims are refused: role \"other:thing\" is neither a built-in role",
        source_id: null,
      }),
    ),
  });
  await open([], p);
  button("Add a source…").click();
  await settle();
  type("#tf-add-manifest", "/releases/knobas-adapter.json");
  dialogButton("Install…").click();
  await settle();

  // Refused at the check (#2031): no Install <name>? to confirm, and nothing installed.
  expect(target.querySelectorAll('.tf-dialog[role="dialog"]')).toHaveLength(1);
  expect(p.installAdapter).not.toHaveBeenCalled();
  expect(dialog().querySelector('[role="alert"]#tf-add-manifest-note')?.textContent?.trim()).toBe(
    "Install refused: the adapter's role claims are refused: role \"other:thing\" is neither a built-in role",
  );
  expect(dialog().querySelectorAll(".tf-radio label")).toHaveLength(1);
  // The path stays, so a fixed manifest is one press away.
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-manifest")!.value).toBe("/releases/knobas-adapter.json");
});

/** Open Add a source over these adapters (Jira's descriptor from `ports()` is the template). */
async function addDialogOver(over: (jira: AdapterRow) => AdapterRow[], p: Partial<SettingsPorts> = {}) {
  const base = ports();
  const [jira] = (await base.listAdapters()) as AdapterRow[];
  const all = ports({ ...p, listAdapters: vi.fn(() => Promise.resolve(over(jira!) as never)) });
  await open([], all);
  button("Add a source…").click();
  await settle();
  return all;
}

type AdapterRow = Awaited<ReturnType<SettingsPorts["listAdapters"]>>[number];

async function fillAndTest() {
  type("#tf-add-address", "https://jira2.tidewater.example");
  type("#tf-add-secret", "s3cret");
  dialogButton("Test connection").click();
  await settle();
}

test("Add a source: the secret is written nowhere but the requests (#1506)", async () => {
  const stored = new Map<string, string>();
  const storage = {
    getItem: (k: string) => stored.get(k) ?? null,
    setItem: (k: string, v: string) => void stored.set(k, String(v)),
    removeItem: (k: string) => void stored.delete(k),
    clear: () => stored.clear(),
    key: (i: number) => [...stored.keys()][i] ?? null,
    get length() {
      return stored.size;
    },
  };
  const real = { local: window.localStorage, session: window.sessionStorage };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  Object.defineProperty(window, "sessionStorage", { value: storage, configurable: true, writable: true });
  try {
    // The control: this dump can see a value that is stored, so a clean dump
    // below is a fact about the secret and not about the dump.
    storage.setItem("canary", "s3cret");
    expect(JSON.stringify([...stored])).toContain("s3cret");
    storage.clear();

    const p = await addDialogOver((jira) => [jira], { addSource: vi.fn(() => Promise.resolve(summary("jira", "Jira Data Center", "ok"))) });
    dialog().querySelector<HTMLInputElement>(".tf-radio input")!.click();
    flushSync();
    type("#tf-add-address", "https://jira2.tidewater.example");
    type("#tf-add-secret", "s3cret");
    // On screen the value lives in the input's property, not in an attribute.
    expect(target.innerHTML).not.toContain("s3cret");
    dialogButton("Test connection").click();
    await settle();
    dialogButton("Add source").click();
    await settle();

    expect(JSON.stringify([...stored])).not.toContain("s3cret");
    expect(target.innerHTML).not.toContain("s3cret");
    // Once in the test and once in the add, never a second round trip.
    expect(p.testSource).toHaveBeenCalledTimes(1);
    expect(p.addSource).toHaveBeenCalledTimes(1);
    expect(vi.mocked(p.addSource).mock.calls[0]![0].secret).toEqual({ value: "s3cret", account: null });
  } finally {
    Object.defineProperty(window, "localStorage", { value: real.local, configurable: true, writable: true });
    Object.defineProperty(window, "sessionStorage", { value: real.session, configurable: true, writable: true });
  }
});

test("Add a source: choosing another adapter resets the config, so no field of the old one survives (#1506)", async () => {
  const p = await addDialogOver((jira) => [
    jira,
    { ...jira, id: "gitea", adapter_kind: "gitea", name: "Gitea", config_schema: GITEA_SCHEMA as never },
  ], { addSource: vi.fn(() => Promise.resolve(summary("gitea", "Gitea", "ok"))) });
  const radios = dialog().querySelectorAll<HTMLInputElement>(".tf-radio input");
  radios[0]!.click();
  flushSync();
  expect(dialog().querySelector("#tf-add-cfg-flavor")).not.toBeNull();
  type("#tf-add-cfg-sprint_field", "customfield_99");

  // The pick folded the list, so another kind is one *Change* away (F-656).
  dialogButton("Change").click();
  flushSync();
  dialog().querySelectorAll<HTMLInputElement>(".tf-radio input")[1]!.click();
  flushSync();
  // Gitea's schema and nothing of Jira's: a config carrying `flavor` would be
  // written to a Gitea source's config column, where it means nothing.
  expect(dialog().querySelector("#tf-add-cfg-flavor")).toBeNull();
  expect(dialog().querySelector("#tf-add-cfg-owners")).not.toBeNull();
  expect(dialog().querySelector<HTMLInputElement>("#tf-add-id")!.value).toBe("gitea");

  await fillAndTest();
  dialogButton("Add source").click();
  await settle();
  const sent = vi.mocked(p.addSource).mock.calls[0]![0];
  expect(sent.adapter_kind).toBe("gitea");
  expect(sent.config).not.toHaveProperty("flavor");
  expect(sent.config).not.toHaveProperty("sprint_field");
});

test("Add a source: an adapter whose schema declares a secret is refused, not drawn (#1506)", async () => {
  await addDialogOver((jira) => [
    { ...jira, id: "broken", adapter_kind: "broken", name: "Broken Adapter", config_schema: { type: "object", properties: { api_token: { type: "string" } } } as never },
  ]);
  dialog().querySelector<HTMLInputElement>(".tf-radio input")!.click();
  flushSync();
  type("#tf-add-address", "https://x.example");
  type("#tf-add-secret", "s3cret");

  // Contract §3: a credential in the config column would be written to
  // Postgres. Saying so beats drawing a field that quietly does it.
  expect(dialog().textContent).toMatch(/secret/i);
  expect(dialog().querySelector("#tf-add-cfg-api_token")).toBeNull();
  expect(dialogButton("Test connection").disabled).toBe(true);
  expect(dialogButton("Add source").disabled).toBe(true);
});

// ---- the Account row says whether an account is stored (#2712) ----

/** `ports` over a Jira whose adapter takes an account, as Uptime Kuma's does, listing `stored` as `list_sources` answers it. */
function accountPorts(stored: () => boolean): SettingsPorts {
  const p = ports({ listSources: vi.fn(() => Promise.resolve(SOURCES.map((row) => (row.id === "jira" ? { ...row, account_stored: stored() } : row)))) });
  const adapters = p.listAdapters;
  p.listAdapters = vi.fn(() => adapters().then((rows) => rows.map((row) => ({ ...row, accepts_account: true }))));
  return p;
}

/** The Account row's words and its button's. */
function accountRow(): { says: string; press: string } {
  const row = [...target.querySelectorAll(".tf-stg-row")].find((el) => el.querySelector(".tf-stg-l")?.firstChild?.textContent === "Account")!;
  return { says: row.querySelector(".tf-stg-c span")!.textContent!, press: row.querySelector("button")!.textContent!.trim() };
}

test("an adapter that takes an account with none stored draws None stored and Enter… on the Account row (#2712)", async () => {
  await open(["source", "jira"], accountPorts(() => false));
  expect(accountRow()).toEqual({ says: "None stored", press: "Enter…" });
});

test("an account stored draws as kept and offers Change… (#2712)", async () => {
  await open(["source", "jira"], accountPorts(() => true));
  expect(accountRow()).toEqual({ says: "Kept beside the password, never shown", press: "Change…" });
});

test("an account entered through the prompt turns the Account row to kept (#2712)", async () => {
  let stored = false;
  const p = accountPorts(() => stored);
  p.setSourceSecret = vi.fn((id: string) => {
    stored = true;
    return Promise.resolve(healthOf(id, "ok"));
  });
  await open(["source", "jira"], p);
  button("Enter…").click();
  flushSync();
  type("#tf-reenter-user", "knobas");
  type("#tf-reenter-pass", "knobas-dev");
  button("Sign in").click();
  await settle();
  expect(p.setSourceSecret).toHaveBeenCalledWith("jira", { value: null, account: { username: "knobas", password: "knobas-dev" } });
  expect(accountRow()).toEqual({ says: "Kept beside the password, never shown", press: "Change…" });
});

test("a password the source refuses keeps the dialog open and says so", async () => {
  const refuse = ports({ setSourceSecret: vi.fn((id: string) => Promise.resolve(healthOf(id, "unauthorized"))) });
  await open(["source", "teamcity"], refuse);
  button("Re-enter password…").click();
  flushSync();
  type("#tf-reenter-secret", "wrong");
  button("Sign in").click();
  await settle();
  expect(target.querySelector('[role="dialog"]')?.textContent).toContain("TeamCity refused it.");
  expect(refuse.syncNow).not.toHaveBeenCalled();
});

test("an update that may reach more hosts or claims more roles says what changed and waits for Update (#2031)", async () => {
  const p = ports({
    listInstalledAdapters: vi.fn(() =>
      Promise.resolve([adapterRow({ update: { state: "available", tag: "v0.2.0", adapter_version: "0.2.0" } })]),
    ),
    previewUpdateAdapter: vi.fn(() =>
      Promise.resolve(
        updatePreview({
          hosts: ["{base_url}", "archive.harbour.example"],
          roles: [...previewAnswer().roles, { role: "ticket-system", reads: [] }],
          limits: { deadline_secs: 30, deadline_asked: true, memory_mib: 512, memory_asked: true, kept_kib: 1024, kept_asked: false },
        }),
      ),
    ),
    updateAdapter: vi.fn(() => Promise.resolve(adapterRow({ tag: "v0.2.0", adapter_version: "0.2.0" }))),
  });
  await open([], p);
  button("Update").click();
  await settle();

  expect(p.updateAdapter).not.toHaveBeenCalled();
  expect(dialog().querySelector("header h2")?.textContent).toBe("Update Harbour surveys to v0.2.0?");
  expect([...dialog().querySelectorAll(".tf-ext-changes li")].map((li) => li.textContent)).toEqual([
    "It may newly reach archive.harbour.example.",
    "It newly claims ticket system.",
    "Each call may use 512 MiB of memory, was 256 MiB.",
  ]);
  expect(dialog().textContent).toContain("Harbour surveys stays on v0.1.0 until you press Update.");

  dialogButton("Cancel").click();
  await settle();
  expect(p.updateAdapter).not.toHaveBeenCalled();
  expect(adaptersSection().textContent).toContain("Harbour surveys 0.1.0");

  button("Update").click();
  await settle();
  dialogButton("Update").click();
  await settle();
  expect(p.updateAdapter).toHaveBeenCalledExactlyOnceWith("wasm-fixture", "8".repeat(64), []);
  expect(adaptersSection().textContent).toContain("Harbour surveys 0.2.0");
});

/** The adapter's manifest-backed row as `list_installed_adapters` answers it. */
function adapterRow(over: Partial<AdapterStatus> = {}): AdapterStatus {
  return {
    adapter_kind: "wasm-fixture",
    name: "Harbour surveys",
    adapter_version: "0.1.0",
    interface_version: "1.0.0",
    source_url: "https://github.test/harbour/surveys",
    tag: "v0.1.0",
    artifact_sha256: "5".repeat(64),
    hosts: ["{base_url}"],
    sources: [],
    refused: null,
    fails: [],
    permissions: [],
    update: null,
    pages: [],
    ...over,
  };
}

/** What `preview_install_adapter` answers for a fixture manifest (#2031). */
function previewAnswer(): AdapterPreview {
  return {
    adapter_kind: "wasm-fixture",
    name: "Harbour surveys",
    adapter_version: "0.1.0",
    interface_version: "1.0.0",
    source_url: "/releases/knobas-adapter.json",
    tag: null,
    artifact_sha256: "a".repeat(64),
    confirm_sha256: "c".repeat(64),
    hosts: ["{base_url}", "api.example.com", "{mirror}"],
    roles: [
      { role: "wasm-fixture:survey-desk", reads: [], page: { name: "Survey desk" } },
      { role: "ci", reads: ["run_log"] },
    ],
    limits: { deadline_secs: 30, deadline_asked: true, memory_mib: 256, memory_asked: false, kept_kib: 1024, kept_asked: false },
    permissions: [],
  };
}

/** The update's preview: `release` laid over the installed release's facts (#2031). */
function updatePreview(release: Partial<AdapterPreview> = {}): UpdatePreview {
  const installed: AdapterPreview = {
    ...previewAnswer(),
    source_url: "https://github.test/harbour/surveys",
    tag: "v0.1.0",
    artifact_sha256: "5".repeat(64),
    confirm_sha256: "7".repeat(64),
    hosts: ["{base_url}"],
  };
  return {
    installed,
    release: {
      ...installed,
      tag: "v0.2.0",
      adapter_version: "0.2.0",
      artifact_sha256: "6".repeat(64),
      confirm_sha256: "8".repeat(64),
      ...release,
    },
  };
}

test("an update that asks for a permission the adapter did not have shows it and waits for Update (#2659)", async () => {
  const credential = { id: "credential", required: true, without: "Signing in behind SSO fails." };
  const p = ports({
    listInstalledAdapters: vi.fn(() =>
      Promise.resolve([adapterRow({ update: { state: "available", tag: "v0.2.0", adapter_version: "0.2.0" } })]),
    ),
    previewUpdateAdapter: vi.fn(() => Promise.resolve(updatePreview({ permissions: [credential] }))),
    updateAdapter: vi.fn(() => Promise.resolve(adapterRow({ tag: "v0.2.0", adapter_version: "0.2.0" }))),
  });
  await open([], p);
  button("Update").click();
  await settle();

  expect(p.updateAdapter).not.toHaveBeenCalled();
  expect([...dialog().querySelectorAll(".tf-ext-changes li")].map((li) => li.textContent)).toEqual([
    "It newly asks to see the password or token you give each of its sources, and the account beside it, so it can sign in by itself.",
  ]);
  expect([...dialog().querySelectorAll(".tf-ext-perms li")].map((li) => li.textContent)).toEqual([
    "It sees the password or token you give each of its sources, and the account beside it, so it can sign in by itself. Required. Without it: “Signing in behind SSO fails.”",
  ]);
  dialogButton("Update").click();
  await settle();
  expect(p.updateAdapter).toHaveBeenCalledExactlyOnceWith("wasm-fixture", "8".repeat(64), []);
});

test("an update asks only about a permission that is new, and keeps the reader's earlier choice (#2660)", async () => {
  const passwords = { id: "passwords", required: false, without: "No secret reads." };
  const credential = { id: "credential", required: false, without: "Signing in behind SSO fails." };
  const p = ports({
    listInstalledAdapters: vi.fn(() =>
      Promise.resolve([
        adapterRow({
          update: { state: "available", tag: "v0.2.0", adapter_version: "0.2.0" },
          permissions: [{ ...passwords, held: false }],
        }),
      ]),
    ),
    previewUpdateAdapter: vi.fn(() =>
      Promise.resolve({ ...updatePreview({ permissions: [passwords, credential] }), installed: { ...updatePreview().installed, permissions: [passwords] } }),
    ),
    updateAdapter: vi.fn(() => Promise.resolve(adapterRow({ tag: "v0.2.0", adapter_version: "0.2.0" }))),
  });
  await open([], p);
  button("Update").click();
  await settle();

  const [kept, asked] = [...dialog().querySelectorAll<HTMLElement>(".tf-ext-perms li")];
  expect(kept!.querySelector('[role="switch"]')).toBeNull();
  expect(kept!.textContent).toBe("It reads passwords from the hosts above, and knobas cannot check what it does with them. Optional, not held. Without it: \u201cNo secret reads.\u201d");
  const toggle = asked!.querySelector<HTMLButtonElement>('button[role="switch"]')!;
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  toggle.click();
  flushSync();
  dialogButton("Update").click();
  await settle();
  expect(p.updateAdapter).toHaveBeenCalledExactlyOnceWith("wasm-fixture", "8".repeat(64), ["credential"]);
});

test("Uninstall asks once per source and sends each answer (#1210)", async () => {
  const p = ports({
    listInstalledAdapters: vi.fn(() =>
      Promise.resolve([
        adapterRow({
          sources: [
            { id: "quay-a", display_name: "Quay A" },
            { id: "quay-b", display_name: "Quay B" },
          ],
        }),
      ]),
    ),
  });
  await open([], p);
  button("Uninstall…").click();
  flushSync();
  const groups = [...dialog().querySelectorAll('[role="radiogroup"]')];
  expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual(["What Quay A synced", "What Quay B synced"]);
  // Keep is each one's default; delete Quay B's.
  groups[1]!.querySelectorAll<HTMLInputElement>('input[type="radio"]')[1]!.click();
  flushSync();
  dialogButton("Uninstall").click();
  await settle();
  expect(p.uninstallAdapter).toHaveBeenCalledWith("wasm-fixture", [
    { source_id: "quay-a", purge_items: false },
    { source_id: "quay-b", purge_items: true },
  ]);
  expect(target.querySelector('section[aria-labelledby="tf-ext-h"]')).toBeNull();
  // The sources it removed leave the list.
  expect(p.listSources).toHaveBeenCalledTimes(2);
});

test("an uninstall that fails part-way reloads the sources it may have removed (#1210)", async () => {
  const p = ports({
    listInstalledAdapters: vi.fn(() =>
      Promise.resolve([adapterRow({ sources: [{ id: "quay-a", display_name: "Quay A" }] })]),
    ),
    uninstallAdapter: vi.fn(() => Promise.reject({ kind: "internal", message: "cannot remove quay-b" })),
  });
  await open([], p);
  button("Uninstall…").click();
  flushSync();
  dialogButton("Uninstall").click();
  await settle();
  expect(p.listInstalledAdapters).toHaveBeenCalledTimes(2);
  expect(p.listSources).toHaveBeenCalledTimes(2);
});

test("Remove, keeping or deleting what it synced, takes the source out of the health store (#2059)", async () => {
  for (const purge of [false, true]) {
    let listed = SOURCES;
    const p = ports({
      listSources: vi.fn(() => Promise.resolve(listed)),
      deleteSource: vi.fn(() => {
        listed = SOURCES.filter((source) => source.id !== "jira");
        return Promise.resolve();
      }),
    });
    const store = await openLive(["source", "jira"], p);
    expect(members(store)).toEqual(["jira", "teamcity"]);
    button("Remove…").click();
    flushSync();
    if (purge) target.querySelectorAll<HTMLInputElement>('[role="dialog"] input[type="radio"]')[1]!.click();
    flushSync();
    button("Remove").click();
    await settle();
    expect(p.deleteSource).toHaveBeenLastCalledWith("jira", purge);
    expect(members(store)).toEqual(["teamcity"]);
    unmount(view!);
    view = null;
    location.hash = "";
  }
});


/** An adapter with numbers and a switch, as Orchestra's (#2909): a field the form fills with its default when the config leaves it out. */
const ORCHESTRA = {
  ...SURVEYS,
  id: "orchestra",
  adapter_kind: "orchestra",
  name: "Orchestra",
  roles: [],
  entity_kinds: [ticket],
  config_schema: {
    type: "object",
    additionalProperties: false,
    properties: {
      parallel_connections: { type: "integer", minimum: 1, default: 4, title: "Parallel connections" },
      timeout_secs: { type: "integer", minimum: 1, default: 30, title: "Timeout" },
      follow_redirects: { type: "boolean", default: true, title: "Follow redirects" },
    },
  },
};

const STORED = summary("orchestra", "Orchestra", "ok", {
  auth_kind: "Pat",
  config: { parallel_connections: 8, timeout_secs: 120, follow_redirects: false },
});

for (const late of [false, true]) {
  test(`a source's page shows its stored config and marks nothing changed, the adapter answering ${late ? "after" : "before"} the first draw (#2909)`, async () => {
    let answer: (rows: (typeof ORCHESTRA)[]) => void = () => {};
    const listAdapters = late
      ? vi.fn(() => new Promise<(typeof ORCHESTRA)[]>((resolve) => (answer = resolve)))
      : vi.fn(() => Promise.resolve([ORCHESTRA]));
    await open(["source", "orchestra"], ports({ listSources: vi.fn(() => Promise.resolve([STORED])), listAdapters: listAdapters as never }));
    if (late) {
      answer([ORCHESTRA]);
      await settle();
    }
    expect(field("parallel_connections").value).toBe("8");
    expect(field("timeout_secs").value).toBe("120");
    expect(field("follow_redirects").getAttribute("aria-checked")).toBe("false");
    expect(sectionButton("What it syncs", "Save sync settings").disabled).toBe(true);
    expect(section("What it syncs").textContent).not.toContain("Not saved");
  });
}

test("a schema's on/off on a source's page is the settings switch, named by its row's label, and a flip waits for Save sync settings (#2910)", async () => {
  const updateSource = vi.fn();
  await open(
    ["source", "orchestra"],
    ports({ listSources: vi.fn(() => Promise.resolve([STORED])), listAdapters: vi.fn(() => Promise.resolve([ORCHESTRA])) as never, updateSource: updateSource as never }),
  );
  const flip = field("follow_redirects");
  expect(flip.tagName).toBe("BUTTON");
  expect(flip.matches('.tf-stg-sw[role="switch"]')).toBe(true);
  expect(flip.getAttribute("aria-checked")).toBe("false");
  // One name, the row's label: a press on the label flips it, and no `aria-label` stands beside it.
  const label = section("What it syncs").querySelector<HTMLLabelElement>('label[for="tf-src-cfg-follow_redirects"]')!;
  expect(label.textContent).toBe("Follow redirects");
  expect(flip.hasAttribute("aria-label")).toBe(false);
  expect(section("What it syncs").querySelector('input[type="checkbox"]')).toBeNull();

  flip.click();
  flushSync();
  expect(flip.getAttribute("aria-checked")).toBe("true");
  expect(sectionButton("What it syncs", "Save sync settings").disabled).toBe(false);
  expect(section("What it syncs").textContent).toContain("Not saved");
  expect(updateSource).not.toHaveBeenCalled();

  // Back to what is stored is no change.
  label.click();
  flushSync();
  expect(flip.getAttribute("aria-checked")).toBe("false");
  expect(sectionButton("What it syncs", "Save sync settings").disabled).toBe(true);
  expect(section("What it syncs").textContent).not.toContain("Not saved");
});

test("a value the address added and the reader took out stays out when the stored config is read again under their edits (#1404, #2909)", async () => {
  // The source's row comes back changed while the form is the reader's: Save connection answers with it.
  await open(["source", "jira", "add", "projects", "WEB"]);
  expect(field("projects").value).toBe("TW\nOPS\nWEB");

  type("#tf-src-cfg-projects", "TW\nOPS");
  type("#tf-src-cfg-jql_filter", "project = TW");
  type("#tf-src-user", "mlindqvist");
  sectionButton("Connection", "Save connection").click();
  await settle();

  expect(field("projects").value).toBe("TW\nOPS");
  expect(field("jql_filter").value).toBe("project = TW");
});

test("a long left-out line is two lines on the source's row and whole on its page, under its last sync (#2985)", async () => {
  const LONG = `could not read ${Array.from({ length: 10 }, (_, i) => `queue/${i}/${"x".repeat(470)}`).join(", ")} and 280 more`.slice(0, 5000);
  const leaving = summary("jira", "Jira", "ok", { health: { ...healthOf("jira", "ok"), detail: LONG } });
  const p = ports({ listSources: vi.fn(() => Promise.resolve([leaving, SOURCES[1]!])) });
  await open(["sources"], p);
  const state = target.querySelector(".tf-stg-src .tf-stg-st");
  expect(state?.textContent?.trim().startsWith("Synced 4 min ago, could not read queue/0/")).toBe(true);
  expect(state?.textContent?.trim().endsWith("…")).toBe(true);
  // What holds it to two lines is the stylesheet's; the row carries none of the rest.
  expect(target.querySelector(".tf-stg-src")?.textContent).not.toContain("and 280 more");

  if (view) unmount(view);
  await open(["source", "jira"], p);
  const said = target.querySelector(".tf-stg-said");
  expect(said?.textContent?.trim()).toBe(LONG);
  // Under the header that names its last sync, before the page's sections.
  const header = target.querySelector(".tf-stg-hline")!;
  expect(header.compareDocumentPosition(said!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(said!.compareDocumentPosition(target.querySelector(".tf-stg-sec")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("a short left-out line reads on the row as before, and on the page as itself (#2985)", async () => {
  const leaving = summary("jira", "Jira", "ok", { health: { ...healthOf("jira", "ok"), detail: "boards unavailable" } });
  const p = ports({ listSources: vi.fn(() => Promise.resolve([leaving, SOURCES[1]!])) });
  await open(["sources"], p);
  expect(target.querySelector(".tf-stg-src .tf-stg-st")?.textContent?.trim()).toBe("Synced 4 min ago, boards unavailable");
  if (view) unmount(view);
  await open(["source", "jira"], p);
  expect(target.querySelector(".tf-stg-said")?.textContent?.trim()).toBe("boards unavailable");
  if (view) unmount(view);
  await open(["source", "teamcity"], p);
  expect(target.querySelector(".tf-stg-said")).toBeNull();
});
