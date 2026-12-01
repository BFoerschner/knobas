/**
 * The ticket-first shell's frame (#809): the `Esc` ladder in order, the theme
 * toggle, the badges, the timer chip and the status bar, against a shell
 * mounted with stand-ins for every store and read.
 */
import { createRawSnippet, flushSync, mount, tick, unmount, type Snippet } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { CredentialHealth, RoleClaim, SourceSyncStatus } from "../ipc/sources";
import type { RunningTimer } from "../ipc/time";
import { writeQueuePanel, type WriteQueue } from "../shell/write-queue.svelte";
import { createHealth, type Health } from "../shell/health.svelte";
import { push, toasts } from "../shell/toasts.svelte";
import Modal from "./settings/TfDialog.fixture.svelte";
import { createBadges } from "./badges.svelte";
import { createLayers, type Layers } from "./layers.svelte";
import type { JobPorts } from "./job/ports";
import { entityAddress } from "./address";
import { sourceRoles } from "./roles.svelte";
import { sessionFilter, sessionValue } from "./filter/filter-state.svelte";
import { scopedTicket } from "./job/scoped.svelte";
import { goAcross, goLaunched, goWithoutOpener, replaceAddress } from "./opener";
import type { SettingsPorts } from "./settings/ports";
import { addSection, navSections, sectionName } from "./sections.svelte";
import { chosenJob } from "./job/chosen.svelte";
import TfShell, { type TfShellPorts } from "./TfShell.svelte";
import { createKeys, type KeyStore } from "../launcher/keys.svelte";
import { installCommands } from "../render/command";
import { renderersForFence } from "../render/registry";
import { rendererDefaults } from "../render/defaults.svelte";
import { namedPipelines } from "../render/pipelines.svelte";
import { defaultPipelines } from "./diff/piped";
import { createTheme, type Theme } from "./theme.svelte";
import { createRoleSyncs, type RoleSyncPorts, type RoleSyncs } from "./role-sync.svelte";
import { sourceFacts } from "./job/source-facts.fixture";
import { zoom as windowZoom } from "./zoom.svelte";

/** Every block the Day tab's *Add to* wrote, as its target (#1525). */
const created = vi.hoisted(() => [] as unknown[]);
/** How many times the Tickets board was read (#2106). */
const boardReads = vi.hoisted(() => ({ n: 0 }));
/** Every item `refresh_entity` was asked to read (#2156). */
const refreshed = vi.hoisted(() => [] as string[]);

/** The sites' settings as `site_settings` answers, when a test turns them on; the bridge's own read otherwise. */
const siteReads = vi.hoisted(() => ({ on: false, n: 0, sources: [] as string[] }));
/** Every `site_do` the shell asked for, as `source act` (#2528). */
const siteActs = vi.hoisted(() => [] as string[]);
vi.mock("../ipc/site", async (importOriginal) => {
  const real = await importOriginal<typeof import("../ipc/site")>();
  return {
    ...real,
    siteDo: (source: string, act: string) => {
      siteActs.push(`${source} ${act}`);
      return Promise.resolve({ done: true, asks: null });
    },
    siteSettings: () => {
      if (!siteReads.on) return real.siteSettings();
      siteReads.n += 1;
      return Promise.resolve(
        siteReads.sources.map((source) => ({
          source,
          open_inside: false,
          base: `http://127.0.0.1/${source}`,
          own: "http://127.0.0.1",
          allowed: [],
          suggested: [],
          kept_since: null,
          offered: true,
          persists: true,
          sign_in_user: null,
          own_sign_in: null,
          confined: false,
        })),
      );
    },
  };
});

// An item's *Refresh* reads the bridge's `refresh_entity` (#2107).
vi.mock("../ipc/sources", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ipc/sources")>()),
  refreshEntity: (id: string) => {
    refreshed.push(id);
    return new Promise(() => {});
  },
}));

// The Secrets page (#2515, ADR-0056) reads `passwords_held` and `password_entry`.
vi.mock("../ipc/passwords", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ipc/passwords")>()),
  passwordsHeld: () =>
    Promise.resolve({
      sources: [
        {
          id: "pw",
          name: "Team vault",
          account: "mara",
          by_hand: true,
          never_synced: false,
          synced_at: "2026-11-22T10:22:00Z",
          down_at: null,
          skipped_root: null,
          adapter_name: "Pleasant Password Server",
          offers: {
            one_time_codes: false,
            expiry: false,
            usage_comments: false,
            audit_log: false,
            history: null,
            attachments: false,
            access_requests: false,
            marks_protected_fields: false,
            writes: [],
          },
          web: null,
        },
      ],
      folders: [{ id: "pw:f1", source: 0, parent: null, name: "Prod", comment_read: false, can_add: false }],
      entries: [["pw:e1", 0, "pw:f1", "payout db", "payout_svc", "https://pay.example", null, 0, null, []]],
      recent: [],
    }),
  passwordsEntry: () => Promise.resolve(null),
}));

// The Day tab reads the real bridge; its one read here is an open stretch.
vi.mock("../ipc/time", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ipc/time")>()),
  createBlock: (_from: string, _to: string, target: unknown) => {
    created.push(target);
    return Promise.resolve(null);
  },
  dayBlocks: () =>
    Promise.resolve({
      blocks: [],
      past_horizon: false,
      open: [{ started_at: new Date(2026, 7, 22, 12, 35).toISOString(), ended_at: new Date(2026, 7, 22, 13, 10).toISOString() }],
    }),
}));

// An item's page (#1201) reads the bridge: a survey of the fixture adapter's
// custom role, and the view its `view` answers (#1202).
vi.mock("../ipc/entity", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ipc/entity")>()),
  miniBoard: () => {
    boardReads.n += 1;
    return Promise.reject({ code: "not_ready", message: "no board in this suite", source_id: null });
  },
  getEntity: (id: string) =>
    id === "surveys:survey-1"
      ? Promise.resolve({
          row: { entity_id: id, kind: "survey", source_id: "surveys", title: "Quay crane 4 inspection", updated_at: null, synced_at: "", path: null, state: null },
          source: { id: "surveys", display_name: "Harbour surveys", adapter_kind: "wasm-fixture", enabled: true },
          kind_info: { id: "survey", label: "Survey", plural: "Surveys", monogram: "SV", full_sync_exhaustive: true },
          refreshes: true,
          body_text: "",
          web_url: null,
        })
      : Promise.reject({ code: "not_found", message: `${id} is not in the mirror`, source_id: null }),
  entityView: () =>
    Promise.resolve({
      sections: [
        {
          id: "survey",
          title: "Quay crane 4 inspection",
          count: null,
          deferred: false,
          blocks: [
            { type: "facts", facts: [{ label: "Surveyor", value: "harbourmaster", tone: null }] },
            { type: "text", text: "hoist brake worn, booked for Tuesday", markdown: false },
          ],
        },
      ],
      actions: [],
    }),
}));

import { docsChoices as heldDocsChoices } from "./docs/docs-choices.svelte";
import { siteStore } from "./site/site.svelte";

let target: HTMLElement;
let shell: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  location.hash = "";
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  scopedTicket.clear();
  refreshed.length = 0;
  if (shell) unmount(shell);
  shell = null;
  target.remove();
  document.querySelectorAll("[data-test-field]").forEach((el) => el.remove());
});

/** The elements matching `selector` a reader sees: none inside a page keep-alive holds hidden (#2247). */
function seen<E extends Element = HTMLElement>(selector: string): E[] {
  return [...target.querySelectorAll<E>(selector)].filter((element) => element.closest("[hidden]") === null);
}

async function settle() {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

async function at(hash: string) {
  location.hash = hash;
  await settle();
}

/** Go to `hash` with no opener, as a deep link and an `Esc` step do (#2229). */
async function reached(hash: string) {
  goWithoutOpener(hash);
  await settle();
}

function press(key: string, options: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  (document.activeElement ?? window).dispatchEvent(event);
  return event;
}

const queue = {
  counts: { pending: 2, held: 0, refused: 0 },
  rows: [],
  error: null,
  answered: true,
  busy: false,
  flushing: false,
  refresh: () => Promise.resolve(),
  flush: () => Promise.resolve(),
  apply: () => Promise.resolve(),
  discard: () => Promise.resolve(),
  amend: () => Promise.resolve(true),
} satisfies WriteQueue;

function health(id: string, state: CredentialHealth["state"]): CredentialHealth {
  return { source_id: id, state, checked_at: new Date().toISOString(), detail: null, secret_expires_at: null };
}

/** The job page's reads: `PAY-231` under Jira, holding nothing yet. */
const JOB_PORTS: JobPorts = {
  listSources: () => Promise.resolve([sourceFacts("jira")]),
  getEntity: (id) =>
    id === "jira:PAY-231"
      ? Promise.resolve({
          row: { entity_id: id, kind: "ticket", source_id: "jira", title: "Retry failed SEPA payouts", updated_at: null, synced_at: "", path: null, state: null },
          source: { id: "jira", display_name: "Jira", adapter_kind: "jira", enabled: true },
          kind_info: null,
          refreshes: true,
          body_text: "",
          author: null,
          payload: {},
          web_url: null,
          deleted_at: null,
          links: [],
          activity: [],
          builds: [],
          status: "In Progress",
          issue_type: null,
          priority: null,
          estimate_seconds: null,
          description: null,
          markup: "text",
        })
      : Promise.reject({ code: "not_found", message: "", source_id: null }),
  promoteContext: (id) => Promise.resolve({ id: "ctx:1", kind: "ticket", title: "", anchor_id: id, created_at: "", archived_at: null }),
  listEntities: () => Promise.resolve({ rows: [], total: 0, tally: null, groups: null }),
  submitWrite: () => Promise.reject(new Error("not in this suite")),
  visitEntity: () => Promise.resolve(null),
  entityThread: () => Promise.resolve({ comments: [], me: [] }),
  createLink: () => Promise.reject(new Error("not in this suite")),
  unlink: () => Promise.reject(new Error("not in this suite")),
  search: () => Promise.reject(new Error("not in this suite")),
  launcherHome: () => Promise.reject(new Error("not in this suite")),
  jobReach: () => Promise.resolve([]),
  jobLinkSets: () => Promise.resolve({ sets: [], parent: null }),
  hideLinkSetMember: (_ticket, _member, hidden) => Promise.resolve(hidden),
  getAsset: () => Promise.reject(new Error("not in this suite")),
  startWork: {
    flow: () => Promise.resolve([]),
    run: () => Promise.resolve([]),
    retry: () => Promise.resolve([]),
    skip: () => Promise.resolve([]),
    amend: () => Promise.resolve([]),
  },
};

function start(
  over: {
    layers?: Layers;
    theme?: Theme;
    timer?: { current: RunningTimer | null; elapsed: string | null };
    ontimer?: () => void;
    prefersDark?: () => boolean;
    onsearch?: (query: string) => void;
    monitorsDown?: number;
    readBuilds?: () => Promise<void>;
    onstarttimer?: (entityId: string, title: string) => void;
    nav?: { back: () => void; forward: () => void };
    sources?: { id: string; display_name: string; roles?: RoleClaim[]; enabled?: boolean }[];
    roleSyncs?: RoleSyncs;
    listSources?: TfShellPorts["listSources"];
    listen?: TfShellPorts["listen"];
    counts?: WriteQueue["counts"];
    jobPorts?: JobPorts;
    dialogs?: Snippet<[SourceSyncStatus[]]>;
    health?: Pick<Health, "all">;
    pagesKeptOpen?: TfShellPorts["pagesKeptOpen"];
    userRenderers?: TfShellPorts["userRenderers"];
    rendererDefaults?: TfShellPorts["rendererDefaults"];
    namedPipelines?: TfShellPorts["namedPipelines"];
    docsChoices?: TfShellPorts["docsChoices"];
    keys?: KeyStore;
    secretPorts?: Pick<SettingsPorts, "listSources" | "listAdapters" | "appStatus" | "setSourceSecret" | "syncNow">;
  } = {},
) {
  const finished = new Date(Date.now() - 4 * 60_000).toISOString();
  const sync: SourceSyncStatus[] = [
    { source_id: "jira", running: false, run_id: 1, started_at: null, last_finished_at: finished, last_outcome: "ok", next_run_at: null, backoff_until: null, last_changed: null },
  ];
  shell = mount(TfShell, {
    target,
    props: {
      lifecycle: { ready: true },
      onsearch: over.onsearch ?? (() => {}),
      ontimer: over.ontimer ?? (() => {}),
      timer: over.timer ?? { current: null, elapsed: null },
      inbox: { count: 3 },
      health: over.health ?? { all: [health("jira", "ok"), health("teamcity", "unauthorized")] },
      badges: createBadges({
        readBuilds: over.readBuilds ?? (() => Promise.resolve()),
        builds: () => ({ blue: 0, green: 0, yellow: 0, red: 2, grey: 0 }),
        monitorsDown: () => Promise.resolve(over.monitorsDown ?? 0),
        listen: () => Promise.resolve(() => {}),
      }),
      layers: over.layers ?? createLayers(),
      theme: over.theme ?? createTheme(),
      queue: over.counts ? { ...queue, counts: over.counts } : queue,
      ports: {
        listSources:
          over.listSources ??
          (() =>
            Promise.resolve(
              // As `list_sources` sends a source: its claims and misses, empty unless the test names them.
              (
                over.sources ?? [
                  { id: "jira", display_name: "Jira" },
                  { id: "teamcity", display_name: "TeamCity" },
                ]
              ).map((source) => ({ roles: [], role_misses: [], ...source })),
            )),
        syncStatus: () => Promise.resolve(sync),
        listen: over.listen ?? (() => Promise.resolve(() => {})),
        ...(over.pagesKeptOpen ? { pagesKeptOpen: over.pagesKeptOpen } : {}),
        ...(over.userRenderers ? { userRenderers: over.userRenderers } : {}),
        ...(over.rendererDefaults ? { rendererDefaults: over.rendererDefaults } : {}),
        ...(over.namedPipelines ? { namedPipelines: over.namedPipelines } : {}),
        docsChoices: over.docsChoices ?? (() => Promise.resolve({ home: null, hidden: [] })),
      },
      prefersDark: over.prefersDark ?? (() => false),
      onstarttimer: over.onstarttimer ?? (() => {}),
      jobPorts: over.jobPorts ?? JOB_PORTS,
      nav: over.nav ?? { back: () => {}, forward: () => {} },
      ...(over.roleSyncs ? { roleSyncs: over.roleSyncs } : {}),
      ...(over.dialogs ? { dialogs: over.dialogs } : {}),
      ...(over.keys ? { keys: over.keys } : {}),
      ...(over.secretPorts ? { secretPorts: over.secretPorts } : {}),
    },
  });
  flushSync();
}

function filterField(text: string): HTMLInputElement {
  const field = document.createElement("input");
  field.setAttribute("data-filter", "");
  field.setAttribute("data-test-field", "");
  field.value = text;
  document.body.appendChild(field);
  field.focus();
  return field;
}

test("Esc unwinds dialog, drawer, filter text, then leaves the ticket page, one layer per press; an old tab address has no rung of its own (#2399)", async () => {
  const layers = createLayers();
  const closed: string[] = [];
  const offDrawer = layers.add({ kind: "drawer", close: () => (closed.push("drawer"), offDrawer()) });
  const offDialog = layers.add({ kind: "dialog", close: () => (closed.push("dialog"), offDialog()) });
  start({ layers });
  await reached("#/ticket/jira%3APAY-231/conv");
  const field = filterField("sepa");
  const typed: string[] = [];
  field.addEventListener("input", () => typed.push(field.value));

  press("Escape");
  expect(closed).toEqual(["dialog"]);
  press("Escape");
  expect(closed).toEqual(["dialog", "drawer"]);

  press("Escape");
  expect(field.value).toBe("");
  expect(typed, "clearing the filter tells the view it changed").toEqual([""]);
  expect(document.activeElement).toBe(field);

  // The key table: an empty box falls through, so it costs no press of its own.
  press("Escape");
  await settle();
  expect(location.hash, "the page has no tabs: Esc goes to Tickets, its structural parent").toBe("#/tickets");
});

/** The breadcrumb's `Esc` hint as read, or `null` where none is drawn. */
function escHint(): string | null {
  return seen(".tf-esc")[0]?.textContent?.replace(/\s+/g, " ").trim() ?? null;
}

test("Esc on every nav entry's top page and on Settings does nothing, and no breadcrumb names it", async () => {
  start();
  const tops = [
    ...navSections().map((section) => `#/${section}`),
    "#/tickets/view-1",
    // All pipelines is Builds' own page (#2570, Ruling 12).
    "#/builds/recent",
  ];
  for (const top of tops) {
    await at(top);
    const event = press("Escape");
    await settle();
    expect(event.defaultPrevented, `${top} takes no Esc`).toBe(false);
    expect(location.hash, `${top} stays`).toBe(top);
    expect(escHint(), `${top} names no Esc`).toBeNull();
  }
});

test("Esc on a detail page reached with no opener goes to its parent in its own section (#2559)", async () => {
  start();
  const parents: [string, string][] = [
    ["#/build/pipe-1/run-4812", "#/builds/pipe-1"],
    ["#/pr/gh:pr-12", "#/code"],
    ["#/pr/gh:pr-12/files", "#/code"],
    ["#/repo/gh:repo-1", "#/code"],
    ["#/repo/gh:repo-1/branches", "#/code"],
    // A commit opens under its repository's Commits tab, and goes up to it (#2559).
    ["#/repo/gh:repo-1/commits/gh:c-9", "#/repo/gh%3Arepo-1/commits"],
    // A pipeline picked on Builds goes up to Builds' own page, All pipelines (#2559; #2570, Ruling 12).
    ["#/builds/pipe-1", "#/builds/recent"],
    // So does a folder's scope: a bare Builds would redraw the folder, the last place stood on (#2570, Ruling 12).
    ["#/builds/folder/tc/Payments", "#/builds/recent"],
    // A branch or commit address the shell has not placed under a repository yet.
    ["#/branch/gh:b-1", "#/code"],
    ["#/commit/gh:c-9", "#/code"],
    ["#/page/confluence:2", "#/docs"],
    ["#/docs/space/ENG", "#/docs"],
    ["#/asset/assets:svc-1", "#/assets"],
    ["#/route/assets:route-1", "#/assets"],
    // A ticket page (spec #2227), here one the mirror cannot read: its parent is Tickets either way.
    ["#/ticket/jira:PAY-999", "#/tickets"],
  ];
  for (const [from, parent] of parents) {
    await reached(from);
    press("Escape");
    await settle();
    expect(location.hash, `Esc on ${from}`).toBe(parent);
  }
});

// #2559 (Björn, 2026-11-27): `Esc` is not Back. One page per section, opened from a page in another section: `Esc` goes
// up the page's own section, or nowhere where it is the section's page, never back to what opened it.
test.each([
  ["Tickets", "#/inbox", "#/ticket/jira:PAY-240", "#/tickets"],
  ["Code: a repository's tab", "#/ticket/jira%3APAY-231", "#/repo/gh:repo-1/commits", "#/code"],
  ["Code: a commit", "#/ticket/jira%3APAY-231", "#/repo/gh:repo-1/commits/gh:c-9", "#/repo/gh%3Arepo-1/commits"],
  ["Code: a pull request", "#/inbox", "#/pr/gh:pr-12", "#/code"],
  ["Builds", "#/ticket/jira%3APAY-231", "#/builds/pipe-1", "#/builds/recent"],
  ["Docs", "#/ticket/jira%3APAY-231", "#/docs/space/ENG", "#/docs"],
  ["Secrets", "#/ticket/jira%3APAY-231", "#/secrets/entry/e-1", "#/secrets"],
  ["Monitors", "#/inbox", "#/monitors/at/kuma%3A3", "#/monitors"],
  ["Assets", "#/ticket/jira%3APAY-231", "#/route/assets:route-1", "#/assets"],
  ["Link sets", "#/ticket/jira%3APAY-231", "#/sets/set-1", "#/sets"],
  ["Settings: a source's page", "#/code", "#/settings/source/jira", "#/settings/sources"],
  ["Settings: a section", "#/code", "#/settings/appearance", null],
  ["Inbox: a tab", "#/ticket/jira%3APAY-231", "#/inbox/mentions", null],
  ["Time: the week", "#/ticket/jira%3APAY-231", "#/time/week", null],
  ["an item's page", "#/ticket/jira%3APAY-231", "#/item/mock%3Arole-1", null],
] as const)("%s, opened from another section, goes up its own section on Esc (#2559)", async (_, from, page, up) => {
  start({ nav: windowNav });
  await at(from);
  await at(page);
  press("Escape");
  await settle();
  expect(location.hash, `Esc on ${page} opened from ${from}`).toBe(up ?? page);
});

/** The window's own history, so `Esc` stepping back and `⌘]` going forward move the address for real. */
const windowNav = { back: () => history.back(), forward: () => history.forward() };

test("Builds: a run opened from a ticket page goes up to its pipeline, never back to the ticket (#2559)", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231/builds");
  await at("#/build/pipe-1/run-4812");
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
  // Back is the way to the ticket: it steps through history.
  press("[", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/build/pipe-1/run-4812");
});

test("a job's row opens a run by its bare id; once the run page puts its pipeline in the address, Esc goes up to that pipeline", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231");
  await at("#/build/run-4812");
  // What Builds does once it knows the run's pipeline.
  replaceAddress("#/build/pipe-1/run-4812");
  await settle();
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
});

// Björn, 2026-11-25: "exit to the current page of the web version if I browsed inside knobas then go back with double esc".
test("a site browsed to another page knobas holds: Esc twice lands on that page in the site's place, and its Esc goes up Docs, never to what opened the site (#2559)", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231");
  await at("#/site/wiki");
  const depth = history.length;
  siteStore.land("wiki", { hash: "#/page/confluence%3A9", name: "Retry budget", entityId: "confluence:9", kind: "page" });
  flushSync();
  press("Escape");
  await settle();
  expect(location.hash, "the first Esc only arms").toBe("#/site/wiki");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/page/confluence%3A9");
  expect(history.length, "the page took the site's entry").toBe(depth);
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/docs");
  siteStore.reset();
});

test("a run opened from the Builds list: Esc returns to the Builds list", async () => {
  start({ nav: windowNav });
  await at("#/builds/pipe-1");
  await at("#/build/pipe-1/run-4812");
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
});

test("a run opened from another run's link goes up to its pipeline, then to Builds, never back along the links (#2559)", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231");
  await at("#/build/pipe-1/run-4811");
  await at("#/build/pipe-1/run-4812");
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/recent");
  expect(escHint()).toBeNull();
});

test("an application's page and a folder renderer's, opened from their list: Esc steps back to the list, and the list goes nowhere (2026-11-17, #2559)", async () => {
  // Björn, ux17: "After adding a new application for open in it opens another page instead of going back to the checkouts and open…".
  // Settings was one page to the opener, so its pages kept the opener Settings had: Save, Cancel and Esc all went to Code.
  start({ nav: windowNav });
  await at("#/code");
  for (const [list, page] of [
    ["#/settings/checkouts", "#/settings/checkouts/app/vscode"],
    ["#/settings/checkouts", "#/settings/checkouts/add"],
    ["#/settings/renderers", "#/settings/renderers/folder/folder-listing"],
  ] as const) {
    await at("#/code");
    await at(list);
    const before = history.length;
    await at(page);
    expect(escHint(), page).not.toBe("Back to Code Esc");
    press("Escape");
    await settle();
    await settle();
    expect(location.hash, `Esc on ${page}`).toBe(list);
    // Back through history, so the page is the entry ahead: Back from the list doesn't come to it again.
    expect(history.length, page).toBe(before + 1);
    press("Escape");
    await settle();
    await settle();
    expect(location.hash, `Esc on ${list}`).toBe(list);
  }
});

test("a launcher jump goes up the page's own section on Esc, a top page nowhere, and ends a trip (F-047, #2559)", async () => {
  start({ nav: windowNav });
  await at("#/settings/keyboard");
  goLaunched("#/ticket/jira%3APAY-240");
  await settle();
  expect(escHint()).toBe("Back to Tickets Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/tickets");

  await at("#/code");
  goLaunched("#/settings/sources");
  await settle();
  expect(escHint()).toBeNull();
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/settings/sources");

  await at("#/builds");
  goLaunched("#/tickets");
  await settle();
  expect(escHint()).toBeNull();
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/tickets");

  await at(TICKET);
  scopedTicket.open("code", ENTITY);
  await at("#/code");
  goLaunched("#/monitors");
  await settle();
  expect(scopedTicket.section).toBeNull();
});

test("a run reached by a deep link: Esc goes to Builds, its structural parent", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231");
  goWithoutOpener("#/build/pipe-1/run-4812");
  await settle();
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");

  unmount(shell!);
  shell = null;
  await openedOn("#/build/pipe-1/run-4812");
  start({ nav: windowNav });
  await settle();
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
});

test("a pull request opened from Code, switched to its Files tab: Esc returns to Code, not to the previous tab", async () => {
  start({ nav: windowNav });
  await at("#/code/repos");
  await at("#/pr/gh:pr-12");
  await at("#/pr/gh:pr-12/files");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/code/repos");
});

test("after an Esc that stepped back to the parent that opened the page, ⌘] goes forward to the detail again", async () => {
  start({ nav: windowNav });
  await at("#/builds/pipe-1");
  await at("#/build/pipe-1/run-4812");
  const depth = history.length;
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
  press("]", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/build/pipe-1/run-4812");
  expect(history.length, "Esc stepped back, it pushed nothing").toBe(depth);
  expect(escHint()).toBe("Back to Builds Esc");
});

test("after ⌘[ and ⌘] through history, Esc on an entry goes up its own section, whatever opened it (#2559)", async () => {
  start({ nav: windowNav });
  await at("#/builds");
  await at("#/build/pipe-1/run-4811");
  await at("#/ticket/jira%3APAY-231");
  await at("#/build/pipe-1/run-4812");
  press("[", { metaKey: true });
  await settle();
  press("[", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/build/pipe-1/run-4811");
  expect(escHint()).toBe("Back to Builds Esc");
  press("]", { metaKey: true });
  await settle();
  press("]", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/build/pipe-1/run-4812");
  expect(escHint()).toBe("Back to Builds Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
});

// ---- the way back is a chain, and a card row's narrowing goes with it (F-005, F-034, F-520, F-522) ----

const TICKET = "#/ticket/jira%3APAY-231";
const ENTITY = "jira:PAY-231";

test("a card row's trip through a repository's tab: Esc goes up to Code with This job on it, and stops there; Back is the way to the ticket (#2559)", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.open("code", ENTITY);
  await at("#/code");
  await at("#/repo/gh:repo-1");
  await at("#/repo/gh:repo-1/branches");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/code");
  expect(escHint(), "Code's own page goes nowhere, whatever opened it").toBeNull();
  expect(scopedTicket.section).toBe("code");
  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(location.hash).toBe("#/code");
});

test("a detail in another section keeps the row's narrowing, so Back finds the list as it was", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.open("monitors", ENTITY);
  await at("#/monitors");
  await at("#/asset/asset%3Aa");
  expect(scopedTicket.section, "the detail is part of the trip").toBe("monitors");
  press("Escape");
  await settle();
  // An asset sits in Assets, whatever opened it (#2559): the trip's section is left for the asset's own.
  expect(location.hash).toBe("#/assets");
  press("[", { metaKey: true });
  await settle();
  press("[", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/monitors");
  expect(sessionFilter("monitors").scope).toBe("job");
});

test("⌘[ and ⌘] put a trip's narrowing back as each entry had it, and its bar with it", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.open("builds", ENTITY);
  await at("#/builds");
  press("[", { metaKey: true });
  await settle();
  expect(location.hash).toBe(TICKET);
  expect(scopedTicket.section).toBeNull();
  press("]", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/builds");
  expect(scopedTicket.section).toBe("builds");
  expect(escHint(), "Builds' own page goes nowhere on Esc (#2559)").toBeNull();
});

test("a nav entry or the launcher ends a trip, wherever it had got to, and stepping back to the trip brings it again", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.open("code", ENTITY);
  await at("#/code");
  await at("#/repo/gh:repo-1");
  seen<HTMLAnchorElement>(`nav a[href="#/builds"]`)[0]!.click();
  await settle();
  expect(location.hash).toBe("#/builds");
  expect(scopedTicket.section, "a nav entry starts a new trip").toBeNull();
  expect(sessionFilter("code-repos").scope).not.toBe("job");
  press("[", { metaKey: true });
  await settle();
  expect(scopedTicket.section).toBe("code");
  await reached("#/monitors");
  expect(scopedTicket.section, "the launcher does too").toBeNull();
});

test("Sub-tasks: a sub-task and back keeps the narrowing; a saved view ends it", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.openSubtasks(ENTITY);
  await at("#/tickets");
  await at("#/ticket/jira%3APAY-300");
  expect(scopedTicket.subtasksOf).toBe(ENTITY);
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/tickets");
  expect(scopedTicket.subtasksOf).toBe(ENTITY);
  // Tickets itself goes nowhere on Esc (#2559): what the hint names is the narrowing, a panel `Esc` closes first.
  expect(escHint()).toBe("Back to All tickets Esc");
  await at("#/tickets/view-1");
  expect(scopedTicket.section).toBeNull();
});

test("narrowing ended in place leaves the entry saying so: a detail and back does not narrow it again", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  scopedTicket.openSubtasks(ENTITY);
  await at("#/tickets");
  // *All tickets* on the list's rail.
  scopedTicket.clear();
  await settle();
  await at("#/ticket/jira%3APAY-300");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/tickets");
  expect(scopedTicket.section).toBeNull();
});

test("Link sets: a set opened from a ticket's page goes up to Link sets, which goes nowhere (#2559)", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  await at("#/sets/set-1");
  expect(escHint()).toBe("Back to Link sets Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/sets");
  expect(escHint()).toBeNull();
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/sets");
});

test("Assets: an asset opened from a ticket's page, or by a jump across the tree, goes up to Assets (#2559)", async () => {
  start({ nav: windowNav });
  await at(TICKET);
  await at("#/asset/asset%3Aa");
  expect(escHint()).toBe("Back to Assets Esc");
  goAcross("#/asset/asset%3Ab");
  await settle();
  await at("#/asset/asset%3Ac");
  expect(escHint()).toBe("Back to Assets Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/assets");
});

test("a press from a repository's tab to another of its tabs is no level: Esc on either goes up to Code (F-259, F-065, #2559)", async () => {
  const REPO = "#/repo/mock%3Atidewater%2Fpayout-service";
  start({ nav: windowNav });
  await at("#/code");
  await at(`${REPO}/branches`);
  await at(`${REPO}/commits`);
  expect(escHint()).toBe("Back to Code Esc");
  goAcross(`${REPO}/compare/spike%2Fsepa-instant`, "Commits");
  await settle();
  expect(escHint()).toBe("Back to Code Esc");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/code");
});

test("a nav entry returns to the tab the section was left on, opened by nothing, so Esc stays", async () => {
  start({ nav: windowNav });
  await at("#/code/prs");
  await at("#/inbox");
  const code = () => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === "Code")!;
  expect(code().getAttribute("href")).toBe("#/code/prs");
  code().click();
  await settle();
  expect(location.hash).toBe("#/code/prs");
  expect(escHint()).toBeNull();
  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(location.hash).toBe("#/code/prs");
});

test("a row brings back the run left by a nav press, once, on one entry; Esc goes to the pipeline; another way in opens it anew (F-371)", async () => {
  start({ nav: windowNav });
  const entry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;
  /** A press in the shown page, on a link to `href`: what a run's row draws, whatever the read drew around it. */
  const row = async (href: string) => {
    const link = document.createElement("a");
    link.setAttribute("href", href);
    seen(".tf-main .tf-kept")[0]!.append(link);
    link.click();
    await settle();
    link.remove();
    await settle();
  };
  await at("#/builds");
  await at("#/build/p/1/log");
  // From another section the entry comes back to the run itself (2026-11-13); pressed on the run, to the list.
  entry("Docs").click();
  await settle();
  entry("Builds").click();
  await settle();
  expect(location.hash).toBe("#/build/p/1/log");
  entry("Builds").click();
  await settle();
  expect(location.hash).toBe("#/builds");

  // A link that names a tab gets that tab, and it ends the memory, as opening any item does.
  await row("#/build/p/1/tests");
  expect(location.hash).toBe("#/build/p/1/tests");
  await reached("#/inbox");
  await at("#/build/p/1/log");
  entry("Builds").click();
  await settle();

  // Another run's row opens that run, and the first one's memory ends with it.
  await row("#/build/p/2");
  expect(location.hash).toBe("#/build/p/2");
  await at("#/builds");
  await row("#/build/p/1");
  expect(location.hash).toBe("#/build/p/1");

  // The way the plan draws it: left on the Log by the entry, its row.
  await at("#/build/p/1/log");
  entry("Builds").click();
  await settle();
  const steps = history.length;
  await row("#/build/p/1");
  expect(location.hash).toBe("#/build/p/1/log");
  expect(history.length, "one press is one entry").toBe(steps + 1);
  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(true);
  expect(location.hash).toBe("#/builds/p");
  // Used once.
  await row("#/build/p/1");
  expect(location.hash).toBe("#/build/p/1");
});

test("a link from another section, and a jump by address, open the item left at its own address (F-454)", async () => {
  start({ nav: windowNav });
  const entry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;
  await at("#/pr/9/diff");
  entry("Docs").click();
  await settle();
  const link = document.createElement("a");
  link.setAttribute("href", "#/pr/9");
  seen(".tf-main .tf-kept")[0]!.append(link);
  link.click();
  await settle();
  link.remove();
  expect(location.hash).toBe("#/pr/9");
  await at("#/pr/9/diff");
  entry("Code").click();
  await settle();
  await at("#/pr/9");
  expect(location.hash, "no press on the page asked for it").toBe("#/pr/9");
});

test("the cog and ⌘, come back to the section of Settings, and on a source's page go to Sources (F-661, F-076)", async () => {
  start({ nav: windowNav });
  const cog = () => target.querySelector<HTMLAnchorElement>(".tf-top [aria-label='Settings']")!;
  await at("#/settings/appearance");
  await at("#/inbox");
  expect(cog().getAttribute("href")).toBe("#/settings/appearance");
  cog().click();
  await settle();
  expect(location.hash).toBe("#/settings/appearance");
  expect(escHint(), "Settings' own page goes nowhere on Esc, wherever the cog was pressed (#2559)").toBeNull();
  // A press on the section you are on moves nothing.
  cog().click();
  await settle();
  expect(location.hash).toBe("#/settings/appearance");
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/settings/appearance");
  await at("#/inbox");
  press(",", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/settings/appearance");
  await at("#/settings/source/jira");
  expect(cog().getAttribute("href"), "on a source's page the cog goes to Sources").toBe("#/settings/sources");
  await at("#/inbox");
  expect(cog().getAttribute("href"), "and from elsewhere back to the source's page (2026-11-13)").toBe("#/settings/source/jira");
  await at("#/settings");
  await at("#/inbox");
  expect(cog().getAttribute("href"), "the status bar's Sources is a section like any").toBe("#/settings");
});

/** A nav entry by its name, as drawn. */
const navEntry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;

test("Docs' entry from another section comes back to the page left, and pressed in Docs goes to Docs' own page (2026-11-13)", async () => {
  start({ nav: windowNav });
  await at("#/docs/search/retry");
  await at("#/page/4711");
  expect(navEntry("Docs").getAttribute("href"), "in Docs, the entry is the way to its own page").toBe("#/docs/search/retry");
  await at("#/inbox");
  expect(navEntry("Docs").getAttribute("href")).toBe("#/page/4711");
  navEntry("Docs").click();
  await settle();
  expect(location.hash).toBe("#/page/4711");
  navEntry("Docs").click();
  await settle();
  expect(location.hash, "a second press goes to the start").toBe("#/docs/search/retry");
  await at("#/docs/space/ENG");
  await at("#/code");
  expect(navEntry("Docs").getAttribute("href"), "a space is a place too").toBe("#/docs/space/ENG");
  await at("#/docs");
  await at("#/code");
  expect(navEntry("Docs").getAttribute("href")).toBe("#/docs");
});

test("with Docs' home chosen, the Docs entry opens there, a place left in Docs still wins, and inside Docs it goes home (2026-11-17)", async () => {
  const home = { kind: "space" as const, id: "confluence/ENG", title: "Engineering" };
  start({ nav: windowNav, docsChoices: () => Promise.resolve({ home, hidden: [] }) });
  await settle();
  expect(navEntry("Docs").getAttribute("href"), "the first open, after a restart too").toBe("#/docs/space/confluence%3AENG");
  navEntry("Docs").click();
  await settle();
  expect(location.hash).toBe("#/docs/space/confluence%3AENG");
  await at("#/page/4711");
  expect(navEntry("Docs").getAttribute("href"), "in Docs, the entry goes to Docs' home").toBe("#/docs/space/confluence%3AENG");
  await at("#/inbox");
  expect(navEntry("Docs").getAttribute("href"), "the page left still wins on a return").toBe("#/page/4711");
  await at("#/docs");
  await at("#/page/4711");
  expect(navEntry("Docs").getAttribute("href"), "Docs' own page, by its crumb, does not take the home's place").toBe("#/docs/space/confluence%3AENG");
  await at("#/docs/search/retry");
  await at("#/page/4711");
  expect(navEntry("Docs").getAttribute("href"), "a search left is still the entry's own page").toBe("#/docs/search/retry");
});

test("a page as Docs' home is where the entry opens, and with none chosen it is Docs' own page again (2026-11-17)", async () => {
  start({ nav: windowNav, docsChoices: () => Promise.resolve({ home: { kind: "page", id: "confluence:9", title: "Eng home" }, hidden: [] }) });
  await settle();
  expect(navEntry("Docs").getAttribute("href")).toBe("#/page/confluence%3A9");
  heldDocsChoices.hold({ home: null, hidden: [] });
  flushSync();
  expect(navEntry("Docs").getAttribute("href")).toBe("#/docs");
});

test("a Docs page come back to by its entry is the kept page, at the scroll it was left at (2026-11-13)", async () => {
  start({ nav: windowNav });
  await at("#/page/4711");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  const page = target.querySelector<HTMLElement>(".tf-kept:not([hidden])")!;
  const filler = page.appendChild(document.createElement("div"));
  filler.style.height = "4000px";
  main.scrollTop = 240;
  navEntry("Inbox").click();
  await settle();
  navEntry("Docs").click();
  await settle();
  expect(location.hash).toBe("#/page/4711");
  expect(target.querySelector(".tf-kept:not([hidden])"), "the same page, not one mounted again").toBe(page);
  await vi.waitFor(() => expect(main.scrollTop).toBe(240));
  filler.remove();
});

// Time came back to its week, day or standup before 2026-11-13: they are its tabs, so a press on one moves nothing (F-077).
test.each([
  ["Tickets", "#/tickets/mine", "#/ticket/jira%3APAY-231", "#/tickets/mine"],
  ["Code", "#/code/prs", "#/pr/9/files", "#/code/prs"],
  ["Code", "#/code/repos", "#/repo/gitea%3Aacme%2Fpay/branches", "#/code/repos"],
  ["Builds", "#/builds/pipe%3Aa", "#/build/pipe%3Aa/run-1/log", "#/builds/pipe%3Aa"],
  ["Monitors", "#/monitors", "#/monitors/at/kuma%3A7", "#/monitors"],
  ["Assets", "#/assets", "#/asset/assets%3Asvc-1", "#/assets"],
  ["Link sets", "#/sets", "#/sets/set-1", "#/sets"],
  ["Time", "#/time", "#/time/week/2026-11-02", "#/time/week/2026-11-02"],
])("%s's entry from another section comes back to where you were in it, and pressed there goes to the section's page (after %s, at %s; 2026-11-13)", async (name, top, deep, again) => {
  start({ nav: windowNav });
  const last = sessionValue("builds-last-pipeline");
  last.value = "pipe:a";
  await at(top);
  await at(deep);
  await at("#/inbox");
  expect(navEntry(name).getAttribute("href")).toBe(deep);
  navEntry(name).click();
  await settle();
  expect(location.hash).toBe(deep);
  expect(escHint(), "a return opens nothing, so no Back to Inbox").not.toBe("Back to Inbox Esc");
  navEntry(name).click();
  await settle();
  expect(location.hash, "pressed again, the section's own page").toBe(again);
  last.value = null;
});

test("Builds' entry comes back to All pipelines or a folder, and from a run opened there, pressed again, goes to that scope (#2570)", async () => {
  start({ nav: windowNav });
  const last = sessionValue("builds-last-pipeline");
  const place = sessionValue("builds-place");
  last.value = "pipe:a";
  await at("#/builds/recent");
  await at("#/inbox");
  expect(navEntry("Builds").getAttribute("href"), "All pipelines is a place of Builds").toBe("#/builds/recent");
  await at("#/builds/folder/tc/Payments");
  await at("#/inbox");
  expect(navEntry("Builds").getAttribute("href"), "so is a folder").toBe("#/builds/folder/tc/Payments");
  // TfBuilds writes the place it stood on; the shell is drawn here without it.
  place.value = "#/builds/folder/tc/Payments";
  await at("#/build/pipe%3Aa/run-1");
  expect(navEntry("Builds").getAttribute("href"), "on a run, the section's page is the scope it was opened from").toBe("#/builds/folder/tc/Payments");
  place.value = "#/builds/pipe%3Aa";
  await at("#/build/pipe%3Aa/run-2");
  expect(navEntry("Builds").getAttribute("href"), "opened from a pipeline, the run's pipeline").toBe("#/builds/pipe%3Aa");
  last.value = null;
  place.value = null;
});

test("the cog from another section comes back to a source's page left; on it, to Sources (2026-11-13)", async () => {
  start({ nav: windowNav });
  const cog = () => target.querySelector<HTMLAnchorElement>(".tf-top [aria-label='Settings']")!;
  await at("#/settings/appearance");
  await at("#/settings/source/jira");
  expect(cog().getAttribute("href")).toBe("#/settings/sources");
  await at("#/inbox");
  expect(cog().getAttribute("href")).toBe("#/settings/source/jira");
  press(",", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/settings/source/jira");
});

test("a card row's narrowing and a tab the page does not have are not where an entry comes back to (2026-11-13)", async () => {
  start({ nav: windowNav });
  await at("#/pr/9");
  await at("#/code/nope");
  await at(TICKET);
  scopedTicket.open("code", ENTITY);
  await at("#/code");
  await at("#/repo/gh:repo-1");
  navEntry("Inbox").click();
  await settle();
  expect(scopedTicket.section).toBeNull();
  expect(navEntry("Code").getAttribute("href")).toBe("#/pr/9");
  await at("#/tickets");
  chosenJob.choose("jira:PAY-231");
  await at("#/job");
  await at("#/inbox");
  expect(navEntry("Tickets").getAttribute("href"), "home is not a place in Tickets").toBe("#/tickets");
});

test("a nav press is a return: the page's scroll comes back through its read, focus stays on the entry, and the first page drawn counts (F-370, F-071)", async () => {
  start({ nav: windowNav });
  await at("#/inbox");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  const entry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;
  main.scrollTop = 200;
  entry("Docs").click();
  await settle();
  expect(location.hash).toBe("#/docs");
  entry("Inbox").focus();
  entry("Inbox").click();
  await settle();
  // The page redraws what it holds, and the browser clamps its scroller to what is there for now.
  main.scrollTop = 0;
  await vi.waitFor(() => expect(main.scrollTop).toBe(200));
  expect(document.activeElement).toBe(entry("Inbox"));
  expect(press("Escape").defaultPrevented, "it opened nothing").toBe(false);
  expect(location.hash).toBe("#/inbox");
});

test("a link to a kept page is an opening, not a return: at another address it starts at the top (F-454)", async () => {
  start({ nav: windowNav });
  await at("#/code/prs");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  main.scrollTop = 200;
  await at("#/inbox");
  await at("#/code/repos");
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(main.scrollTop).toBe(0);
});

test("a page drawn for the first time from one left at the top sets no scroll; from one left scrolled, it starts at the top (the ux21 overs pass)", async () => {
  // Setting the scroll lays the new page out in the task that builds it: 17 ms of a quarter-speed main thread on a
  // repository's first open, for a scroller already at 0.
  start({ nav: windowNav });
  await at("#/code/prs");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  let top = 0;
  const writes: number[] = [];
  Object.defineProperty(main, "scrollTop", { configurable: true, get: () => top, set: (px: number) => writes.push((top = px)) });
  await at("#/inbox");
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(writes).toEqual([]);
  top = 200;
  await at("#/docs");
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(writes).toEqual([0]);
  expect(main.scrollTop).toBe(0);
});

test("a wheel during a nav return's hold wins: the scroll is the reader's from there (F-370)", async () => {
  start({ nav: windowNav });
  await at("#/inbox");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  const entry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;
  main.scrollTop = 200;
  entry("Docs").click();
  await settle();
  entry("Inbox").click();
  await settle();
  window.dispatchEvent(new WheelEvent("wheel"));
  main.scrollTop = 350;
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(main.scrollTop).toBe(350);
});

test("Builds' entry comes back to the pipeline it holds, a run's own from a run, and never to an address it doesn't hold (F-370)", async () => {
  start({ nav: windowNav });
  const builds = () => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === "Builds")!.getAttribute("href");
  const last = sessionValue("builds-last-pipeline");
  await at("#/builds/nope");
  expect(builds(), "no such pipeline").toBe("#/builds");
  last.value = "pipe:a";
  await at("#/builds/pipe%3Aa");
  expect(builds()).toBe("#/builds/pipe%3Aa");
  last.value = "pipe:b";
  await at("#/build/pipe%3Ab/run-1");
  expect(builds()).toBe("#/builds/pipe%3Ab");
  await at("#/builds/nope");
  expect(builds(), "the last it held").toBe("#/builds/pipe%3Ab");
  last.value = null;
});

test("a run pressed on bare Builds: the entry comes back to that place by the pipeline's own address (F-370)", async () => {
  start({ nav: windowNav });
  await at("#/builds");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  const entry = (name: string) => seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === name)!;
  const page = target.querySelector<HTMLElement>(".tf-kept:not([hidden])")!;
  const run = page.appendChild(document.createElement("a"));
  run.href = "#/build/pipe%3Aa/run-1";
  main.scrollTop = 300;
  run.addEventListener("click", (event) => event.preventDefault());
  run.click();
  const last = sessionValue("builds-last-pipeline");
  last.value = "pipe:a";
  await at("#/build/pipe%3Aa/run-1");
  run.remove();
  main.scrollTop = 0;
  expect(entry("Builds").getAttribute("href")).toBe("#/builds/pipe%3Aa");
  entry("Builds").click();
  await settle();
  await vi.waitFor(() => expect(main.scrollTop).toBe(300));
  last.value = null;
});

test("a tab the page does not have is not what its nav entry comes back to", async () => {
  start({ nav: windowNav });
  await at("#/code/prs");
  await at("#/code/nope");
  expect(seen<HTMLAnchorElement>(".tf-nav a").find((a) => a.firstChild?.textContent?.trim() === "Code")!.getAttribute("href")).toBe("#/code/prs");
});

test("back to a page: the row that opened the detail has focus again, and the page's scroll is what it was", async () => {
  start({ nav: windowNav });
  await at("#/code/prs");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  const kept = target.querySelector<HTMLElement>(".tf-kept:not([hidden])")!;
  const link = document.createElement("a");
  link.setAttribute("href", "#/pr/gh:pr-12");
  kept.appendChild(link);
  main.scrollTop = 80;
  link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
  await settle();
  expect(location.hash).toBe("#/pr/gh:pr-12");
  main.scrollTop = 0;
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/code/prs");
  await vi.waitFor(() => expect(document.activeElement).toBe(link));
  expect(main.scrollTop).toBe(80);
});

test("one address told twice is not a return: the scroll the reader makes next stays", async () => {
  start({ nav: windowNav });
  await at("#/inbox");
  const main = target.querySelector<HTMLElement>(".tf-main")!;
  // Two writes before the events are delivered: each event reads the address as it is by then, so both name this one.
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  await settle();
  main.scrollTop = 80;
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(main.scrollTop).toBe(80);
});

test("a top page never navigates on Esc, even when it has an opener", async () => {
  start({ nav: windowNav });
  await at("#/build/pipe-1/run-4812");
  await at("#/inbox");
  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(location.hash).toBe("#/inbox");
  expect(escHint()).toBeNull();
});

test("the breadcrumb on a full view shows the path with no job chip, and its hint names where Esc goes", async () => {
  start();
  await at("#/job/PAY-231");
  await reached("#/asset/assets:svc-1");
  let crumbs = seen(".tf-crumbs")[0]!;
  expect(crumbs.querySelector(".tf-jobchip"), "no last job's chip").toBeNull();
  const parent = crumbs.querySelector<HTMLAnchorElement>("a.tf-crumb")!;
  expect(parent.textContent).toBe("Assets");
  expect(parent.getAttribute("href")).toBe("#/assets");
  expect(escHint()).toBe("Back to Assets Esc");
  expect(target.querySelector(".tf-nav a[aria-current]")?.firstChild?.textContent?.trim(), "an asset lights Assets (2026-11-19)").toBe("Assets");

  await reached("#/settings/appearance");
  crumbs = seen(".tf-crumbs")[0]!;
  expect(crumbs.querySelector(".tf-jobchip")).toBeNull();
  expect(crumbs.querySelector("strong")?.textContent).toBe("Appearance");
  // A section of Settings has no parent: the place above it would be a sibling.
  expect(escHint()).toBeNull();
  // A child of a section is a section of Settings too (the subtrees ruling, 2026-11-21): its crumbs name its parent,
  // and Esc goes up to it (#2559).
  await reached("#/settings/appearance/code-colours");
  crumbs = seen(".tf-crumbs")[0]!;
  expect(crumbs.querySelector("strong")?.textContent).toBe("Code colours");
  expect([...crumbs.querySelectorAll("a.tf-crumb")].map((a) => [a.textContent, a.getAttribute("href")])).toEqual([
    ["Settings", "#/settings"],
    ["Appearance", "#/settings/appearance"],
  ]);
  expect(escHint()).toBe("Back to Appearance Esc");
});

test("a commit's page with no opener names its repository's page as the breadcrumb's map calls it, until the page has its title", async () => {
  start();
  await reached("#/repo/r1/commits/c1");
  expect(escHint()).toBe("Back to Repository Esc");
});

test("an address the new shell has no place for names itself", async () => {
  start();
  // Link sets was the last section still drawn as "not built yet" (#866).
  await at("#/sets");
  expect(seen(".tf-fhead h1")[0]?.textContent).toBe("Link sets");
  expect(target.textContent).not.toContain("is not built in the new shell yet");
  await at("#/nowhere");
  expect(seen(".tf-empty")[0]?.textContent).toContain("knobas has no such page.");
});

// #1085: a rooms-UI address lands where the new shell keeps that thing, in
// place, so Back does not return to the dead address.
test("a rooms-UI address is replaced by the ticket-first one", async () => {
  start();
  await at("#/tickets");
  const depth = history.length;
  await at("#/ctx/all");
  expect(location.hash).toBe("#/tickets");
  await at("#/start-work/jira:PAY-231");
  // The job's address chooses the ticket and lands on its page (spec #2396), in place too.
  expect(location.hash).toBe("#/ticket/jira%3APAY-231");
  await at("#/sources");
  expect(location.hash).toBe("#/settings/sources");
  expect(target.textContent).not.toContain("Nothing lives at");
  expect(history.length - depth, "each old address was a step, its replacement was not").toBe(3);
});

// #1459: the Assets view's old *Monitors* tab address opens Monitors at its
// own address, lit in the nav, rather than the Tree under a dead tab.
test("the Assets view's old Monitors tab address lands on Monitors", async () => {
  start();
  await at("#/assets/monitors");
  expect(location.hash).toBe("#/monitors");
  const lit = target.querySelector(".tf-nav a[aria-current='page']");
  expect(lit?.firstChild?.textContent?.trim()).toBe("Monitors");
  expect(target.querySelector(".tf-asset-tree")).toBeNull();
  expect(target.textContent).not.toContain("Nothing lives at");
});

// The theme is on `<html>`, where the tokens are since #881, so a dialog
// mounted outside the shell follows it too.
test("the theme follows the OS until the toggle overrides it, both ways", async () => {
  start({ prefersDark: () => true });
  await settle();
  const root = document.documentElement;
  expect(root.hasAttribute("data-theme"), "no override: the OS decides").toBe(false);
  const toggle = target.querySelector<HTMLButtonElement>('[aria-label="Toggle colour theme"]')!;
  toggle.click();
  flushSync();
  expect(root.getAttribute("data-theme")).toBe("light");
  toggle.click();
  flushSync();
  expect(root.getAttribute("data-theme")).toBe("dark");
});

test("the top bar's toggle and Settings › Appearance are one setting", async () => {
  location.hash = "#/settings/appearance";
  start({ prefersDark: () => false });
  await settle();
  const root = document.documentElement;
  const choice = (label: string) =>
    [...target.querySelectorAll<HTMLButtonElement>('[aria-label="Mode"] button')].find((b) => b.textContent === label)!;
  choice("Dark").click();
  flushSync();
  expect(root.getAttribute("data-theme")).toBe("dark");
  target.querySelector<HTMLButtonElement>('[aria-label="Toggle colour theme"]')!.click();
  flushSync();
  expect(root.getAttribute("data-theme")).toBe("light");
  expect(choice("Light").getAttribute("aria-pressed")).toBe("true");
  choice("Like the system").click();
  flushSync();
  expect(root.hasAttribute("data-theme")).toBe(false);
});

test("a light OS toggles to dark first", async () => {
  start({ prefersDark: () => false });
  target.querySelector<HTMLButtonElement>('[aria-label="Toggle colour theme"]')!.click();
  flushSync();
  expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  expect(target.querySelector(".tf")!.hasAttribute("data-theme"), "the shell's own root carries no theme").toBe(false);
});

test("a forced theme leaves <html> with the shell", async () => {
  start({ prefersDark: () => false });
  target.querySelector<HTMLButtonElement>('[aria-label="Toggle colour theme"]')!.click();
  flushSync();
  expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
  unmount(shell!);
  shell = null;
  expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
});

test("badges: inbox, and builds' bubble red for its failures; nothing drawn at zero", async () => {
  start();
  await settle();
  const counts = Object.fromEntries(
    [...target.querySelectorAll(".tf-nav a")].map((a) => [
      a.firstChild?.textContent?.trim(),
      a.querySelector(".tf-count") ? `${a.querySelector(".tf-count")!.textContent}${a.querySelector(".tf-count.tf-err") ? " err" : ""}` : null,
    ]),
  );
  expect(counts).toEqual({
    Tickets: null,
    Inbox: "3",
    Code: null,
    Builds: "2 err",
    Docs: null,
    Secrets: null,
    Monitors: null,
    Assets: null,
    "Link sets": null,
    Time: null,
  });
});

test("the start reads the monitors' count and leaves the builds' counts to the runs store (#2569b)", async () => {
  // The runs store reads them with its first word to the backend, 600 ms on; read here too, they went out beside
  // Recent's first page at start.
  let builds = 0;
  start({ readBuilds: async () => void (builds += 1) });
  await settle();
  expect(builds).toBe(0);
});

// ---- home and the chosen job (spec #2227, #2230) ---------------------------

test("the nav reads Tickets first and the rest in order, with no Job entry (spec #2396); Settings stays the cog", async () => {
  start();
  await at("#/job");
  const names = seen<HTMLAnchorElement>(".tf-nav a").map((a) => a.firstChild?.textContent?.trim());
  expect(names).toEqual(["Tickets", "Inbox", "Code", "Builds", "Docs", "Secrets", "Monitors", "Assets", "Link sets", "Time"]);
  expect(target.querySelector(".tf-top [aria-label='Settings']"), "Settings is the cog, not a nav entry").not.toBeNull();
});

test("a section added at run time has a nav entry before Link sets, its name in crumbs and Back to, and a place its entry comes back to (#2722)", async () => {
  start({ nav: windowNav });
  await at("#/inbox");
  // Added once the shell is up, as an adapter's page is once its source is read.
  addSection({ id: "orchestra", name: "Orchestra", detail: "Processes and their runs" });
  flushSync();
  const names = seen<HTMLAnchorElement>(".tf-nav a").map((a) => a.firstChild?.textContent?.trim());
  expect(names).toEqual(["Tickets", "Inbox", "Code", "Builds", "Docs", "Secrets", "Monitors", "Assets", "Orchestra", "Link sets", "Time"]);
  expect(navEntry("Orchestra").getAttribute("href")).toBe("#/orchestra");

  await reached("#/orchestra/xwiki/process/p-1");
  expect(target.querySelector(".tf-nav a[aria-current]")?.firstChild?.textContent?.trim()).toBe("Orchestra");
  expect(seen(".tf-crumbs")[0]?.textContent).toContain("Orchestra");
  expect(escHint()).toBe("Back to Orchestra Esc");

  await at("#/inbox");
  expect(navEntry("Orchestra").getAttribute("href"), "the entry comes back to where the reader stood").toBe("#/orchestra/xwiki/process/p-1");
  navEntry("Orchestra").click();
  await settle();
  expect(location.hash).toBe("#/orchestra/xwiki/process/p-1");
  expect(navEntry("Orchestra").getAttribute("href"), "inside it, the entry is the way to its own page").toBe("#/orchestra");
});

/** Whether a bare `#/job` with no chosen job was let stand: home with none chosen is All tickets (2026-11-20). */
function emptyHome(): boolean {
  return location.hash === "#/job";
}

test("with no chosen job, #/job is replaced by All tickets before anything under it draws, leaving no step back to it", async () => {
  start();
  await at("#/inbox");
  const before = history.length;
  const drawn: string[] = [];
  const watch = new MutationObserver(() => drawn.push(location.hash));
  watch.observe(target, { childList: true, subtree: true });
  location.hash = "#/job";
  await settle();
  watch.disconnect();
  expect(location.hash).toBe("#/tickets");
  expect(drawn.filter((hash) => hash === "#/job"), "nothing was drawn under a bare #/job").toEqual([]);
  expect(navEntry("Tickets").getAttribute("aria-current")).toBe("page");
  expect(history.length - before, "the hash step, replaced: no #/job to go back to").toBe(1);
});

test("a shell mounted on a bare #/job with no chosen job draws All tickets in its first frame", async () => {
  location.hash = "#/job";
  start();
  expect(location.hash, "replaced before the first frame").toBe("#/tickets");
  await settle();
  expect(location.hash).toBe("#/tickets");
});

/** A browser storage that keeps what the shell wrote, across remounts. */
function installStorage(): Map<string, string> {
  const kept = new Map<string, string>();
  const storage = {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, String(value)),
    removeItem: (key: string) => void kept.delete(key),
  };
  Object.defineProperty(window, "localStorage", { value: storage, configurable: true, writable: true });
  return kept;
}

function removeStorage(): void {
  Object.defineProperty(window, "localStorage", { value: undefined, configurable: true, writable: true });
}

/** Unmount the shell and mount it again on `hash`, as a restart does. */
async function restartOn(hash: string): Promise<void> {
  if (shell) unmount(shell);
  shell = null;
  location.hash = hash;
  start();
  await settle();
}

test("opening #/job/<id> makes it the chosen job: after a restart with the storage kept, #/job draws it and keeps its address", async () => {
  installStorage();
  try {
    start();
    await at("#/job/PAY-231");
    expect(target.querySelector(".tf-jobcard .tf-jobkey")?.textContent).toBe("PAY-231");
    await restartOn("#/job");
    expect(seen(".tf-jobcard .tf-jobkey").map((key) => key.textContent)).toEqual(["PAY-231"]);
    expect(emptyHome(), "the chosen job, at home").toBe(true);
    expect(location.hash, "#/job stays the home address").toBe("#/job");
  } finally {
    removeStorage();
  }
});

test("a browser storage that throws, or is empty, leaves the shell working with no chosen job", async () => {
  Object.defineProperty(window, "localStorage", {
    value: {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
      removeItem: () => {
        throw new Error("blocked");
      },
    },
    configurable: true,
    writable: true,
  });
  try {
    start();
    await at("#/job");
    expect(emptyHome(), "a failed read: no chosen job, so All tickets").toBe(false);
    await at("#/job/PAY-231");
    expect(target.querySelector(".tf-jobcard .tf-jobkey")?.textContent, "a failed write still opens the job").toBe("PAY-231");
  } finally {
    removeStorage();
  }
  installStorage();
  try {
    await restartOn("#/job");
    expect(emptyHome(), "an empty storage: no chosen job, so All tickets").toBe(false);
  } finally {
    removeStorage();
  }
});

test("the timer chip ticks the store's reading and stops through the shell's verb, as ⌘T does", async () => {
  const ontimer = vi.fn();
  const timer = $state<{ current: RunningTimer | null; elapsed: string | null }>({
    current: { target: { kind: "entity", entity_id: "jira:PAY-231" }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer,
    elapsed: "4:07",
  });
  start({ timer, ontimer });
  await settle();
  const chip = target.querySelector<HTMLButtonElement>(".tf-timer")!;
  expect(chip.classList.contains("tf-card"), "a running timer is on the card yellow").toBe(true);
  expect(chip.textContent?.replace(/\s+/g, " ").trim()).toBe("PAY-231 0:04:07");
  timer.elapsed = "4:08";
  flushSync();
  expect(chip.querySelector(".tf-timer-t")?.textContent).toBe("0:04:08");
  chip.click();
  press("t", { metaKey: true });
  expect(ontimer).toHaveBeenCalledTimes(2);
});

test("the chip's target carries its full text in a title: a label reads in the sans face, a ticket key stays mono (#1430)", async () => {
  const label = "DB config for the migration";
  const timer = {
    current: { target: { kind: "label", label }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer,
    elapsed: "0:05",
  };
  start({ timer });
  await settle();
  const on = target.querySelector<HTMLElement>(".tf-timer-key")!;
  expect(on.textContent).toBe(label);
  expect(on.getAttribute("title")).toBe(label);
  expect(on.classList.contains("tf-mono"), "a label is not a code value").toBe(false);
});

test("a timer on a ticket key keeps the mono face and its title (#1430)", async () => {
  const timer = {
    current: { target: { kind: "entity", entity_id: "jira:PAY-231" }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer,
    elapsed: "0:05",
  };
  start({ timer });
  await settle();
  const on = target.querySelector<HTMLElement>(".tf-timer-key")!;
  expect(on.classList.contains("tf-mono")).toBe(true);
  expect(on.getAttribute("title")).toBe("PAY-231");
});

test("⌘K opens search with an empty box and ⌘, opens Settings", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/builds");
  press("k", { metaKey: true });
  expect(onsearch.mock.calls).toEqual([[""]]);
  press(",", { metaKey: true });
  await settle();
  expect(location.hash).toBe("#/settings");
});

test("⌘+, ⌘= and ⌘− step the window's zoom from any page, in a field too, ⌘0 goes back, and the plate and the status bar say the level", async () => {
  start();
  await at("#/builds");
  expect(press("=", { metaKey: true }).defaultPrevented).toBe(true);
  expect(windowZoom.level).toBe(1.1);
  press("+", { ctrlKey: true });
  expect(windowZoom.level).toBe(1.25);
  flushSync();
  expect(target.querySelector(".tf-zoomlevel b")?.textContent).toBe("125 %");
  expect(target.querySelector(".tf-status .tf-zoomed")?.textContent).toBe("Zoom 125 %");
  const field = target.appendChild(document.createElement("input"));
  field.focus();
  press("-", { ctrlKey: true });
  expect(windowZoom.level).toBe(1.1);
  press("0", { metaKey: true });
  expect(windowZoom.level).toBe(1);
  flushSync();
  expect(target.querySelector(".tf-status .tf-zoomed")).toBeNull();
  // With ⌥ it is typing (AltGr off the Mac), not zoom.
  press("+", { ctrlKey: true, altKey: true });
  expect(windowZoom.level).toBe(1);
  field.remove();
});

test("Ctrl and the wheel zoom the window, wheel up in, and nothing scrolls; the shell's going takes its listeners", async () => {
  start();
  await at("#/builds");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
  const up = new WheelEvent("wheel", { deltaY: -100, ctrlKey: true, bubbles: true, cancelable: true });
  target.dispatchEvent(up);
  expect(up.defaultPrevented).toBe(true);
  expect(windowZoom.level).toBe(1.1);
  target.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, ctrlKey: true, bubbles: true, cancelable: true }));
  expect(windowZoom.level).toBe(1);
  window.dispatchEvent(new KeyboardEvent("keyup", { key: "Control" }));
  unmount(shell!);
  shell = null;
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }));
  const after = new WheelEvent("wheel", { deltaY: -100, ctrlKey: true, bubbles: true, cancelable: true });
  target.dispatchEvent(after);
  expect(after.defaultPrevented).toBe(false);
  expect(windowZoom.level).toBe(1);
});

/** The keys a backend holds (#2429): one saved list on ⌘1, and a list someone bound to ⌘T before the shell kept it. */
function boundKeys(lists: { list_id: string; chord: string }[]) {
  return createKeys({
    keys: vi.fn(async () => ({ lists: lists.map((key) => ({ ...key, label: key.list_id, text: `#t ${key.list_id}` })), actions: [] })),
    bindListKey: vi.fn(async () => {}),
    bindActionKey: vi.fn(async () => {}),
  });
}

test("a saved list's chord opens search on the list from any page, launcher closed, in a field too (#2429)", async () => {
  const onsearch = vi.fn();
  start({ onsearch, keys: boundKeys([{ list_id: "sepa", chord: "⌘1" }]) });
  await settle();
  await at("#/builds");
  expect(press("1", { code: "Digit1", metaKey: true }).defaultPrevented).toBe(true);
  await at("#/time");
  filterField("");
  press("1", { code: "Digit1", metaKey: true });
  expect(onsearch.mock.calls).toEqual([["#t sepa "], ["#t sepa "]]);
  // Another chord, ⌥1 or plain 1, is nobody's.
  press("1", { code: "Digit1", altKey: true });
  press("1", { code: "Digit1" });
  expect(onsearch).toHaveBeenCalledTimes(2);
});

test("a list's chord never takes the shell's own keys, and an open dialog keeps the keyboard (#2429)", async () => {
  const onsearch = vi.fn();
  const ontimer = vi.fn();
  const layers = createLayers();
  // A ⌘T or ⌘K row the panel would refuse, as an old archive might carry: the shell's keys still win.
  start({ onsearch, ontimer, layers, keys: boundKeys([{ list_id: "sepa", chord: "⌘T" }, { list_id: "ops", chord: "⌘K" }, { list_id: "pay", chord: "⌘2" }]) });
  await settle();
  await at("#/builds");
  press("t", { code: "KeyT", metaKey: true });
  expect(ontimer).toHaveBeenCalledTimes(1);
  press("k", { code: "KeyK", metaKey: true });
  expect(onsearch.mock.calls).toEqual([[""]]);
  layers.add({ kind: "dialog", close: () => {} });
  expect(press("2", { code: "Digit2", metaKey: true }).defaultPrevented).toBe(false);
  expect(onsearch.mock.calls).toEqual([[""]]);
});

test("/ with no field focused opens search with the section's filter; elsewhere with an empty box (#2425)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/builds");
  expect(press("/").defaultPrevented, "the slash is not typed anywhere").toBe(true);
  await at("#/inbox");
  press("/");
  await at("#/time");
  press("/");
  expect(onsearch.mock.calls).toEqual([["#b "], ["#i "], [""]]);
});

test("/ in a field is typed; ⌘/ opens search with the section's filter even there (#2425)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/docs");
  const field = filterField("");
  expect(press("/").defaultPrevented, "a field keeps its slash").toBe(false);
  expect(onsearch).not.toHaveBeenCalled();
  press("/", { metaKey: true });
  expect(document.activeElement).toBe(field);
  expect(onsearch.mock.calls).toEqual([["#d "]]);
});

test("⌘F on a page with no bar and no box is the section's search, empty where the section has none (F-460, F-074)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/docs");
  press("f", { metaKey: true });
  await at("#/docs/space/ENG");
  press("f", { metaKey: true });
  await at("#/inbox");
  press("f", { metaKey: true });
  await at("#/settings");
  press("f", { metaKey: true });
  expect(onsearch.mock.calls).toEqual([["#d "], ["#d "], ["#i "], [""]]);
});

test("the slash is read by its key, not its code, so a layout that shifts for it still opens search (#2425)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/tickets");
  // German: `/` is ⇧7, and the key labelled `/` on a US board types `-`.
  press("/", { code: "Digit7", shiftKey: true });
  press("-", { code: "Slash" });
  press("/", { code: "Digit7", shiftKey: true, metaKey: true });
  // ⌥/ types a character of its own on a Mac.
  press("/", { altKey: true });
  expect(onsearch.mock.calls).toEqual([["#t "], ["#t "]]);
});

test("/ and ⌘/ leave an open dialog alone (#2425)", async () => {
  const onsearch = vi.fn();
  const layers = createLayers();
  start({ onsearch, layers });
  await at("#/builds");
  layers.add({ kind: "dialog", close: () => {} });
  press("/");
  press("/", { metaKey: true });
  expect(onsearch).not.toHaveBeenCalled();
});

test("the top bar's search button opens search with the section's filter (#2425)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/code");
  // It names ⌘/, whose search it is, not ⌘K's empty box.
  expect(target.querySelector("button[aria-label='Search this section'] kbd")!.textContent).toBe("⌘/");
  target.querySelector<HTMLButtonElement>("button[aria-label='Search this section']")!.click();
  await at("#/settings");
  target.querySelector<HTMLButtonElement>("button[aria-label='Search this section']")!.click();
  expect(onsearch.mock.calls).toEqual([["#rp "], [""]]);
});

test("⌘[ ⌘] ⌘← ⌘→ and the mouse's back and forward buttons step through history (#693, #1086)", () => {
  const nav = { back: vi.fn(), forward: vi.fn() };
  start({ nav });
  expect(press("[", { metaKey: true }).defaultPrevented).toBe(true);
  press("[", { ctrlKey: true });
  press("ArrowLeft", { metaKey: true });
  expect(nav.back).toHaveBeenCalledTimes(3);
  press("]", { metaKey: true });
  press("]", { ctrlKey: true });
  press("ArrowRight", { metaKey: true });
  expect(nav.forward).toHaveBeenCalledTimes(3);

  for (const [button, called] of [
    [3, nav.back],
    [4, nav.forward],
  ] as const) {
    const down = new MouseEvent("mousedown", { button, bubbles: true, cancelable: true });
    window.dispatchEvent(down);
    expect(down.defaultPrevented, "the webview adds no navigation of its own").toBe(true);
    expect(called).toHaveBeenCalledTimes(3);
    window.dispatchEvent(new MouseEvent("mouseup", { button, bubbles: true, cancelable: true }));
    expect(called).toHaveBeenCalledTimes(4);
  }
});

test("a press on a …/reenter link opens the prompt over the page: the address stays, Cancel is back with focus on the link (F-048)", async () => {
  const setSourceSecret = vi.fn(async () => ({ source_id: "tc", state: "ok", checked_at: null, detail: null, secret_expires_at: null }) as never);
  start({
    secretPorts: {
      listSources: async () => [{ id: "tc", display_name: "TeamCity", adapter_kind: "teamcity", auth_kind: "UserPassword" }] as never,
      listAdapters: async () => [],
      appStatus: async () => ({ secrets_in_memory: false }),
      setSourceSecret,
      syncNow: async () => 1,
    },
  });
  await at("#/builds");
  const link = document.createElement("a");
  link.href = "#/settings/source/tc/reenter";
  link.setAttribute("href", "#/settings/source/tc/reenter");
  link.textContent = "Re-enter password…";
  document.querySelector(".tf-main")!.append(link);
  link.click();
  await settle();
  expect(location.hash).toBe("#/builds");
  const dialog = () => document.querySelector(".tf-dialog");
  expect(dialog()?.querySelector("h2")?.textContent).toContain("TeamCity");
  expect(document.activeElement?.id).toBe("tf-reenter-secret");
  press("Escape");
  await settle();
  expect(dialog()).toBeNull();
  expect(location.hash).toBe("#/builds");
  expect(document.activeElement).toBe(link);
  link.remove();
  expect(setSourceSecret).not.toHaveBeenCalled();
});

test("history keys leave a text field's own keys, Ctrl+arrows, ⌥ with Ctrl and a key already answered alone", () => {
  const nav = { back: vi.fn(), forward: vi.fn() };
  start({ nav });
  const field = filterField("PAY");
  expect(press("ArrowLeft", { metaKey: true }).defaultPrevented, "⌘← is start of line in a field").toBe(false);
  press("[", { metaKey: true });
  field.blur();
  press("ArrowLeft", { ctrlKey: true });
  press("[", { ctrlKey: true, altKey: true });
  press("[", { metaKey: true, shiftKey: true });
  const answered = new KeyboardEvent("keydown", { key: "[", metaKey: true, bubbles: true, cancelable: true });
  answered.preventDefault();
  window.dispatchEvent(answered);
  window.dispatchEvent(new MouseEvent("mouseup", { button: 0, bubbles: true }));
  expect(nav.back).not.toHaveBeenCalled();
  press("[", { metaKey: true, altKey: true });
  expect(nav.back, "⌥ with ⌘ is a layout typing the bracket").toHaveBeenCalledOnce();
});

// #2528: over the site's bar the mouse's back is the site's back first, as ⌘[ is; over its page Rust decides the same.
test("on a site's page the mouse's back and forward step in the site while it can, then in knobas", async () => {
  const nav = { back: vi.fn(), forward: vi.fn() };
  start({ nav });
  await at("#/site/wiki");
  const status = (can_back: boolean, can_forward: boolean) =>
    siteStore.update({
      source: "wiki",
      phase: "live",
      url: "https://wiki.example/x",
      title: "X",
      own: true,
      loading: false,
      can_back,
      can_forward,
      shown: true,
      keyboard: "shell",
      asks_origin: null,
      failure: null,
      esc_again_ms: 500,
      fill: false,
    });
  const mouse = (button: 3 | 4) => window.dispatchEvent(new MouseEvent("mouseup", { button, bubbles: true, cancelable: true }));
  try {
    siteActs.length = 0;
    status(true, true);
    mouse(3);
    mouse(4);
    expect(siteActs).toEqual(["wiki back", "wiki forward"]);
    expect(nav.back).not.toHaveBeenCalled();
    expect(nav.forward).not.toHaveBeenCalled();
    siteActs.length = 0;
    status(false, false);
    mouse(3);
    mouse(4);
    expect(siteActs, "the site has nowhere to go").toEqual([]);
    expect(nav.back).toHaveBeenCalledOnce();
    expect(nav.forward).toHaveBeenCalledOnce();
  } finally {
    siteStore.reset();
  }
});

test("history stays put while a dialog is open, keys and mouse alike, and moves again once it closes", () => {
  const nav = { back: vi.fn(), forward: vi.fn() };
  const layers = createLayers();
  const offDialog = layers.add({ kind: "dialog", close: () => offDialog() });
  start({ nav, layers });
  expect(press("[", { metaKey: true }).defaultPrevented, "the webview still adds no navigation").toBe(true);
  press("ArrowRight", { metaKey: true });
  window.dispatchEvent(new MouseEvent("mouseup", { button: 3, bubbles: true, cancelable: true }));
  expect(nav.back).not.toHaveBeenCalled();
  expect(nav.forward).not.toHaveBeenCalled();
  offDialog();
  press("[", { metaKey: true });
  expect(nav.back).toHaveBeenCalledOnce();
});

test("the status bar: sync ages, a 401 with Re-enter password, the queued writes", async () => {
  start();
  await settle();
  const bar = target.querySelector(".tf-status")!;
  expect(bar.textContent).toContain("Jira synced 4 min ago");
  const bad = bar.querySelector(".tf-bad")!;
  expect(bad.textContent).toContain("TeamCity: sign-in failed");
  expect(bad.querySelector("a")?.getAttribute("href")).toBe("#/settings/source/teamcity/reenter");
  expect(bar.querySelector("button.tf-queued")?.textContent).toBe("2 queued writes");
});

test("a source removed or added leaves or joins the status bar without a reload (#2059)", async () => {
  // No event says a source was removed: Settings re-lists the sources and
  // hands the health store the new membership, as `TfSettings.load` does.
  const store = createHealth({ credentialHealth: () => Promise.resolve([]), listen: () => Promise.resolve(() => {}) });
  store.replace([health("jira", "ok"), health("tide", "ok")]);
  let listed = [
    { id: "jira", display_name: "Jira" },
    { id: "tide", display_name: "Tidewater Gitea" },
  ];
  start({ health: store, listSources: () => Promise.resolve(listed.map((s) => ({ roles: [], role_misses: [], ...s }))) });
  await settle();
  const bar = () => target.querySelector(".tf-status")!.textContent;
  expect(bar()).toContain("Tidewater Gitea not synced yet");

  // Remove, or Uninstall with either answer: the source is gone.
  listed = [{ id: "jira", display_name: "Jira" }];
  store.replace([health("jira", "ok")]);
  await settle();
  expect(bar()).toContain("Jira synced 4 min ago");
  expect(bar()).not.toContain("Tidewater Gitea");

  // Add source, or a restore: it is there again.
  listed = [...listed, { id: "tide", display_name: "Tidewater Gitea" }];
  store.replace([health("jira", "ok"), health("tide", "ok")]);
  await settle();
  expect(bar()).toContain("Tidewater Gitea not synced yet");
});

test("a source added while knobas runs gets its Site settings without a restart", async () => {
  // The final suite's real window (2026-11-22): XWiki added through Add a source had no Site section on its Settings
  // page, and its pages opened the browser, until knobas started again. The sites' settings were read once.
  siteReads.on = true;
  siteReads.n = 0;
  try {
    const store = createHealth({ credentialHealth: () => Promise.resolve([]), listen: () => Promise.resolve(() => {}) });
    store.replace([health("jira", "ok")]);
    let listed = [{ id: "jira", display_name: "Jira" }];
    siteReads.sources = ["jira"];
    start({ health: store, listSources: () => Promise.resolve(listed.map((s) => ({ roles: [], role_misses: [], ...s }))) });
    await settle();
    expect(siteStore.settings.has("jira")).toBe(true);
    const first = siteReads.n;

    // Add source: the list gains the wiki, and the bridge now has its setting.
    listed = [...listed, { id: "wiki", display_name: "XWiki" }];
    siteReads.sources = ["jira", "wiki"];
    store.replace([health("jira", "ok"), health("wiki", "ok")]);
    await settle();
    expect(siteStore.settings.has("wiki")).toBe(true);
    expect(siteReads.n).toBe(first + 1);

    // The list read again with nothing new reads no settings.
    store.replace([health("wiki", "ok"), health("jira", "ok")]);
    await settle();
    expect(siteReads.n).toBe(first + 1);
  } finally {
    siteReads.on = false;
    siteStore.reset();
  }
});

test("the queued-writes count opens the queue list (R-1.5)", async () => {
  start();
  await settle();
  try {
    target.querySelector<HTMLButtonElement>(".tf-status button.tf-queued")!.click();
    flushSync();
    expect(writeQueuePanel.open).toBe(true);
  } finally {
    writeQueuePanel.open = false;
    flushSync();
  }
});

/** The write queue panel, as the shell draws it. */
function queuePanel(): HTMLElement | null {
  return target.querySelector<HTMLElement>(".tf-wq-dialog");
}

/** Open the panel from the bar, and close it whatever the test did (#1474). */
async function withQueueOpen(run: () => Promise<void>) {
  try {
    queueControl()!.click();
    flushSync();
    expect(queuePanel()).not.toBeNull();
    await run();
  } finally {
    writeQueuePanel.open = false;
    flushSync();
  }
}

test("Esc on the window closes the write queue panel and leaves the page where it is (#1474)", async () => {
  start();
  await at("#/inbox");
  await withQueueOpen(async () => {
    // Focus outside the panel, as after the live pass's clicks: the window's
    // Esc, not the dialog's own.
    (document.activeElement as HTMLElement | null)?.blur();
    press("Escape");
    await settle();
    expect(writeQueuePanel.open).toBe(false);
    expect(queuePanel()).toBeNull();
    expect(location.hash).toBe("#/inbox");
  });
});

test("a route change closes the write queue panel (#1474)", async () => {
  start();
  await at("#/inbox");
  await withQueueOpen(async () => {
    await at("#/tickets");
    expect(writeQueuePanel.open).toBe(false);
    expect(queuePanel()).toBeNull();
  });
});

test("a dialog opened over the write queue panel closes first on Esc, then the panel (#1474)", async () => {
  const layers = createLayers();
  start({ layers });
  await at("#/inbox");
  await withQueueOpen(async () => {
    const closed: string[] = [];
    const off = layers.add({ kind: "dialog", close: () => (closed.push("draft"), off()) });
    press("Escape");
    await settle();
    expect(closed).toEqual(["draft"]);
    expect(writeQueuePanel.open, "the panel under it stays").toBe(true);
    press("Escape");
    await settle();
    expect(writeQueuePanel.open).toBe(false);
    expect(layers.open).toEqual([]);
    expect(location.hash).toBe("#/inbox");
  });
});

/**
 * A `TfDialog` with a header Close (the asset tree's dialogs, #1527) is a
 * layer like any dialog: with focus outside it, the window's `Esc` closes it
 * and the page stays, and history does not move while it is up (#1086).
 */
test("Esc on the window closes an asset dialog and leaves the page; history waits for it (#1527)", async () => {
  const nav = { back: vi.fn(), forward: vi.fn() };
  const layers = createLayers();
  start({ nav, layers });
  await at("#/inbox");
  const host = document.createElement("div");
  document.body.appendChild(host);
  let modal: ReturnType<typeof mount> | null = null;
  const onclose = vi.fn(() => {
    if (modal !== null) unmount(modal);
    modal = null;
  });
  try {
    modal = mount(Modal, { target: host, props: { onclose, layers } });
    flushSync();
    (document.activeElement as HTMLElement | null)?.blur();

    press("[", { metaKey: true });
    window.dispatchEvent(new MouseEvent("mouseup", { button: 3, bubbles: true, cancelable: true }));
    expect(nav.back, "history stays put under the dialog").not.toHaveBeenCalled();

    press("Escape");
    await settle();
    expect(onclose).toHaveBeenCalledOnce();
    expect(host.querySelector('[role="dialog"]')).toBeNull();
    expect(layers.open).toEqual([]);
    expect(location.hash).toBe("#/inbox");

    press("[", { metaKey: true });
    expect(nav.back, "and moves again once it is gone").toHaveBeenCalledOnce();
  } finally {
    if (modal !== null) unmount(modal);
    host.remove();
  }
});

/**
 * The bar fits its width (#1410): the healthy readings share one run that
 * shows the whole readings that fit, and its title keeps every word. A failed
 * credential and the queue control sit outside it, so they never shrink.
 */
test("only the healthy readings shrink; a failed credential and the queue stay whole", async () => {
  start({
    sources: [
      { id: "jira", display_name: "Jira" },
      { id: "teamcity", display_name: "TeamCity" },
      { id: "gitea", display_name: "Gitea" },
    ],
  });
  await settle();
  const bar = target.querySelector(".tf-status")!;
  const run = bar.querySelector<HTMLElement>(".tf-healthy")!;
  expect(run.textContent).toContain("Jira synced 4 min ago");
  expect(run.textContent).toContain("Gitea not synced yet");
  expect(run.title).toBe("Jira synced 4 min ago · Gitea not synced yet");
  expect(run.querySelector(".tf-bad")).toBeNull();
  expect(run.querySelector(".tf-queued")).toBeNull();
  expect(bar.querySelector(".tf-bad")?.textContent).toContain("Re-enter password");
  expect(bar.querySelector(".tf-queued")).not.toBeNull();
});

/** The bar's queue control (#1409): what waits, and what needs the reader. */
function queueControl(): HTMLButtonElement | null {
  return target.querySelector<HTMLButtonElement>(".tf-status button.tf-queued");
}

test("held and refused writes make the queue control a button that opens the queue", async () => {
  start({ counts: { pending: 0, held: 1, refused: 2 } });
  await settle();
  try {
    const control = queueControl()!;
    expect(control.textContent?.replace(/\s+/g, " ").trim()).toBe("0 queued writes · 3 need you");
    expect(control.querySelector(".tf-need")?.textContent).toBe("3 need you");
    expect(control.title).toBe("Writes knobas still owes a source. Open to see what is queued.");
    control.click();
    flushSync();
    expect(writeQueuePanel.open).toBe(true);
  } finally {
    writeQueuePanel.open = false;
    flushSync();
  }
});

test("the queue control counts waiting writes and decisions together", async () => {
  start({ counts: { pending: 1, held: 1, refused: 2 } });
  await settle();
  expect(queueControl()?.textContent?.replace(/\s+/g, " ").trim()).toBe("1 queued write · 3 need you");
});

test("with no decision owed the queue control says nothing about one", async () => {
  start({ counts: { pending: 2, held: 0, refused: 0 } });
  await settle();
  expect(queueControl()?.textContent?.trim()).toBe("2 queued writes");
  expect(target.querySelector(".tf-status")!.textContent).not.toContain("need you");
});

test("an empty queue is plain words, not a button", async () => {
  start({ counts: { pending: 0, held: 0, refused: 0 } });
  await settle();
  expect(queueControl()).toBeNull();
  expect(target.querySelector(".tf-status .tf-queue")?.textContent?.trim()).toBe("No queued writes");
});

test("the Monitors badge counts monitors down, in the err tone", async () => {
  start({ monitorsDown: 1 });
  await settle();
  const monitors = [...target.querySelectorAll(".tf-nav a")].find((a) => a.firstChild?.textContent?.trim() === "Monitors")!;
  expect(monitors.querySelector(".tf-count")?.textContent).toBe("1");
  expect(monitors.querySelector(".tf-count.tf-err"), "down is the err tone").not.toBeNull();
});

test("a running timer is not a job the breadcrumb or Esc returns to", async () => {
  const timer = {
    current: { target: { kind: "entity", entity_id: "jira:PAY-231" }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer,
    elapsed: "1:00",
  };
  start({ timer });
  await reached("#/build/pipe-1/run-4812");
  expect(target.querySelector(".tf-crumbs .tf-jobchip")).toBeNull();
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/builds/pipe-1");
});

test("a toast from anywhere lands in the shell's stack, as text, and its action runs and dismisses it (R-1.8)", async () => {
  start();
  const run = vi.fn();
  push({ text: "Queued: re-run <b>#1187</b>", tone: "err", action: { label: "Show queue", run }, ms: 60_000 });
  flushSync();
  try {
    const toast = target.querySelector(".tf-toasts .tf-toast")!;
    expect(toast.classList.contains("tf-err")).toBe(true);
    expect(toast.querySelector("span")?.textContent, "text, never markup").toBe("Queued: re-run <b>#1187</b>");
    const action = [...toast.querySelectorAll("button")].find((button) => button.textContent === "Show queue")!;
    action.click();
    flushSync();
    expect(run).toHaveBeenCalledOnce();
    expect(target.querySelector(".tf-toasts .tf-toast"), "the action dismisses its toast").toBeNull();
  } finally {
    toasts.items = [];
  }
});

test("a job address chooses its ticket and lands on the ticket's page, whose Start timer reaches the shell's timer verb (spec #2396)", async () => {
  const started: [string, string][] = [];
  start({ onstarttimer: (id, title) => started.push([id, title]) });
  await at("#/job/PAY-231");
  await settle();
  expect(location.hash).toBe("#/ticket/jira%3APAY-231");
  expect(chosenJob.id).toBe("jira:PAY-231");
  expect(target.querySelector(".tf-jobcard .tf-jobkey")?.textContent).toBe("PAY-231");
  expect(target.querySelector(".tf-nav a[aria-current='page']")?.textContent?.trim()).toBe("Tickets");
  [...target.querySelectorAll<HTMLButtonElement>(".tf-jobcard .tf-go button")].find((b) => b.textContent === "Start timer")!.click();
  expect(started).toEqual([["jira:PAY-231", "PAY-231"]]);
});

/**
 * `PAY-231` under two sources (#1476, #1525): Jira's, listed first, and
 * Tidewater's, which a bare `#/job/PAY-231` would never open.
 */
const TWO_SOURCE_PORTS: JobPorts = {
  ...JOB_PORTS,
  listSources: () => Promise.resolve([sourceFacts("jira"), sourceFacts("tide")]),
  getEntity: (id) =>
    id === "tide:PAY-231"
      ? JOB_PORTS.getEntity("jira:PAY-231").then((detail) => ({
          ...detail,
          row: { ...detail.row, entity_id: id, source_id: "tide" },
          source: { id: "tide", display_name: "Tidewater Jira", adapter_kind: "jira", enabled: true },
        }))
      : JOB_PORTS.getEntity(id),
};

test("a job opened at its source's address is the chosen job wherever the reader goes (#1525)", async () => {
  start({ jobPorts: TWO_SOURCE_PORTS });
  await at("#/job/tide:PAY-231");
  for (const view of ["#/builds", "#/time/2026-08-22", "#/settings"]) {
    await at(view);
    expect(chosenJob.id, view).toBe("tide:PAY-231");
    expect(seen(".tf-crumbs .tf-jobchip"), `${view}: the breadcrumb names no job (#2228)`).toEqual([]);
  }
});

test("the Day tab's Add to writes to the ticket of the address the job was opened at (#1525)", async () => {
  created.length = 0;
  start({ jobPorts: TWO_SOURCE_PORTS });
  await at("#/job/tide:PAY-231");
  await at("#/time/2026-08-22");
  expect(addToButton()?.textContent?.trim()).toBe("Add to PAY-231");
  addToButton()!.click();
  await settle();
  expect(created).toEqual([{ kind: "entity", entity_id: "tide:PAY-231" }]);
});

test("a job opened by its bare key is chosen as the ticket it resolved to, the first listed source's (#1525, spec #2227)", async () => {
  start({ jobPorts: TWO_SOURCE_PORTS });
  await at("#/job/tide:PAY-231");
  await at("#/job/PAY-231");
  await at("#/settings");
  expect(chosenJob.id, "same key, another source: the one resolved last is chosen").toBe("jira:PAY-231");
});

function addToButton(): HTMLButtonElement | undefined {
  return [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith("Add to"));
}

test("the Day tab's open rows offer Add to the job last opened, found by its key (#1027)", async () => {
  start();
  await at("#/job/PAY-231");
  await at("#/time/2026-08-22");
  expect(addToButton()?.textContent?.trim()).toBe("Add to PAY-231");
});

/** The job ports, counting the ticket reads the nav job and the job page make (#1687). */
function countingPorts(): { reads: { listSources: number; getEntity: number }; jobPorts: JobPorts } {
  const reads = { listSources: 0, getEntity: 0 };
  const jobPorts: JobPorts = {
    ...JOB_PORTS,
    listSources: () => {
      reads.listSources += 1;
      return JOB_PORTS.listSources();
    },
    getEntity: (id) => {
      reads.getEntity += 1;
      return JOB_PORTS.getEntity(id);
    },
  };
  return { reads, jobPorts };
}

test("a timer start and stop with a job last opened re-reads no ticket for the nav job (#1687)", async () => {
  const { reads, jobPorts } = countingPorts();
  const timer = $state<{ current: RunningTimer | null; elapsed: string | null }>({ current: null, elapsed: null });
  start({ jobPorts, timer });
  await at("#/job/PAY-231");
  await at("#/time/2026-08-22");
  const before = { ...reads };
  expect(before.listSources, "the nav job was read once").toBeGreaterThan(0);

  timer.current = { target: { kind: "entity", entity_id: "jira:PAY-231" }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer;
  await settle();
  timer.current = null;
  await settle();
  expect(reads, "a timer start and stop costs the nav job no IPC").toEqual(before);
});

test("a tab switch on a job page re-reads no ticket for the nav job; another job reads once (#1987)", async () => {
  const { reads, jobPorts } = countingPorts();
  start({ jobPorts });
  await at("#/job/PAY-231");
  const opened = { ...reads };
  expect(opened.listSources, "the job was read").toBeGreaterThan(0);

  await at("#/job/PAY-231/conversation");
  await at("#/job/PAY-231");
  expect(reads, "a tab switch on the same job reads no ticket").toEqual(opened);

  await at("#/job/PAY-232");
  await at("#/job/PAY-232/conversation");
  expect(reads.listSources - opened.listSources, "another job is resolved once, by its page: the chosen job is an id, read by nobody").toBe(1);
});

test("a job left before its page resolved is not chosen: the job chosen before stays, and the one resolved on screen replaces it (#1782, spec #2227)", async () => {
  let release: () => void = () => {};
  let hold: Promise<void> | null = null;
  const jobPorts: JobPorts = {
    ...TWO_SOURCE_PORTS,
    listSources: async () => {
      if (hold !== null) await hold;
      return TWO_SOURCE_PORTS.listSources();
    },
  };
  created.length = 0;
  start({ jobPorts });
  await at("#/job/PAY-231");
  await at("#/time/2026-08-22");
  expect(addToButton()?.textContent?.trim(), "the bare key resolved to Jira's ticket").toBe("Add to PAY-231");

  hold = new Promise<void>((resolve) => (release = resolve));
  await at("#/job/tide:PAY-231");
  await at("#/time/2026-08-22");
  release();
  hold = null;
  await settle();
  addToButton()!.click();
  await settle();
  expect(created, "Tidewater's never drew, so Jira's is still the chosen job").toEqual([{ kind: "entity", entity_id: "jira:PAY-231" }]);

  created.length = 0;
  await at("#/job/tide:PAY-231");
  await at("#/time/2026-08-22");
  addToButton()!.click();
  await settle();
  expect(created, "Tidewater's drew: it is the chosen job").toEqual([{ kind: "entity", entity_id: "tide:PAY-231" }]);
});

test("with no job opened, the Day tab's open rows offer Add to the timer's ticket (#1027)", async () => {
  const timer = {
    current: { target: { kind: "entity", entity_id: "jira:PAY-231" }, started_at: "2026-08-22T12:00:00Z", last_heartbeat: "2026-08-22T12:00:00Z" } as RunningTimer,
    elapsed: "1:00",
  };
  start({ timer });
  await at("#/time/2026-08-22");
  expect(addToButton()?.textContent?.trim()).toBe("Add to PAY-231");
});

test("with no job and no timer, the Day tab's open rows offer Assign… only (#1027)", async () => {
  start();
  await at("#/time/2026-08-22");
  expect(addToButton()).toBeUndefined();
  expect([...target.querySelectorAll("button")].some((b) => b.textContent?.trim() === "Assign…")).toBe(true);
});

test("the shell hands the source list's role claims to the surfaces (#1196)", async () => {
  start({
    sources: [
      { id: "forge", display_name: "Acme Forge", roles: [{ role: "code-host", reads: [] }] },
      { id: "jira", display_name: "Jira", roles: [{ role: "ticket-system", reads: ["reachable_transitions"] }] },
    ],
  });
  await at("#/tickets");

  expect(sourceRoles.answers("ticket-system", "jira", "reachable_transitions")).toBe(true);
  expect(sourceRoles.answers("code-host", "jira", "reachable_transitions")).toBe(false);
});

test("a finished sync reads the source list again, so a role its records missed stops answering (#1199)", async () => {
  const claim = [{ role: "ticket-system", reads: ["reachable_transitions"] }];
  const miss = { role: "ticket-system", kind: "ticket", field: "priority", path: "fields.priority.name" };
  let answer: Awaited<ReturnType<TfShellPorts["listSources"]>> = [{ id: "jira", display_name: "Jira", roles: claim, role_misses: [] }];
  const handlers = new Map<string, (event: { payload: unknown }) => void>();
  start({
    listSources: () => Promise.resolve(answer),
    listen: (event, handler) => (handlers.set(event, handler), Promise.resolve(() => {})),
  });
  await tick();
  expect(sourceRoles.answers("ticket-system", "jira", "reachable_transitions")).toBe(true);

  const row = (running: boolean) => ({
    source_id: "jira", running, run_id: 2, started_at: null, last_finished_at: null,
    last_outcome: "ok", next_run_at: null, backoff_until: null, last_changed: null,
  });
  answer = [{ id: "jira", display_name: "Jira", roles: claim, role_misses: [miss] }];
  handlers.get("sync:state")!({ payload: row(true) });
  handlers.get("sync:state")!({ payload: row(false) });
  await tick();
  expect(sourceRoles.answers("ticket-system", "jira", "reachable_transitions")).toBe(false);
});

test("an item of a custom-role source opens its block view, and the role gets no nav entry (#1201)", async () => {
  start({
    sources: [
      { id: "jira", display_name: "Jira", roles: [{ role: "ticket-system", reads: ["reachable_transitions"] }] },
      { id: "surveys", display_name: "Harbour surveys", roles: [{ role: "wasm-fixture:survey-desk", reads: [] }] },
    ],
  });
  // Opened as every surface opens an item: by its kind's address.
  await at(entityAddress("survey", "surveys:survey-1"));

  const main = target.querySelector(".tf-full")!;
  expect(main.querySelector("h1")?.textContent).toBe("Quay crane 4 inspection");
  expect([...main.querySelectorAll("dt")].map((dt) => dt.textContent)).toEqual(["Surveyor"]);
  expect(main.textContent).toContain("hoist brake worn, booked for Tuesday");

  const nav = target.querySelector('nav[aria-label="Main"]')!;
  const entries = [...nav.querySelectorAll("a")];
  // Each entry's name, before its count or Builds' bubble with its words.
  expect(entries.map((a) => a.firstChild?.textContent?.trim())).toEqual(navSections().map((section) => sectionName(section)));
  expect(nav.textContent).not.toMatch(/survey/i);
  expect(entries.filter((a) => a.getAttribute("aria-current") === "page")).toEqual([]);
});

test("an item's page draws the kind's label as its breadcrumb; with no parent and no opener, Esc does nothing and no hint names it (#1408)", async () => {
  start({ sources: [{ id: "surveys", display_name: "Harbour surveys", roles: [{ role: "wasm-fixture:survey-desk", reads: [] }] }] });
  await at("#/job/PAY-231");
  const item = entityAddress("survey", "surveys:survey-1");
  await reached(item);

  const crumbs = seen(".tf-crumbs")[0]!;
  expect(crumbs.querySelector(".tf-jobchip")).toBeNull();
  expect(crumbs.querySelector("strong")?.textContent).toBe("Survey");
  expect(document.title, "the window's title follows the name the page read, after the address moved (F-015)").toBe("Survey · knobas");
  expect(escHint()).toBeNull();
  expect(seen(".tf-fhead h1")[0]?.textContent).toBe("Quay crane 4 inspection");

  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(location.hash).toBe(item);
});

test("a note's page has no parent: Esc does nothing and no hint names it, opened from a ticket page or not (#2559)", async () => {
  start({ nav: windowNav });
  await at("#/ticket/jira%3APAY-231");
  await reached("#/note/note-1");
  expect(escHint()).toBeNull();
  const event = press("Escape");
  await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(location.hash).toBe("#/note/note-1");

  await at("#/ticket/jira%3APAY-231");
  await at("#/note/note-1");
  expect(escHint()).toBeNull();
  press("Escape");
  await settle();
  expect(location.hash).toBe("#/note/note-1");
});

// #1415: a window opened on an old address (a bookmark, a notification) lands
// on the mapped page; the rewrite must not depend on a listener added later.
/** The window's first address: no `hashchange` is queued, as when a window opens on a bookmark. */
async function openedOn(hash: string) {
  // `beforeEach` set the hash, and jsdom delivers that `hashchange` a task later: let it pass before mounting.
  await new Promise((resolve) => setTimeout(resolve, 0));
  history.replaceState(null, "", hash);
}
const current = () => target.querySelector(".tf-nav a[aria-current='page']")?.textContent?.trim() ?? "";

test("a window opened on #/ctx/all draws Tickets and rewrites the address", async () => {
  await openedOn("#/ctx/all");
  start();
  await settle();
  expect(location.hash).toBe("#/tickets");
  expect(target.textContent).not.toContain("Nothing lives at");
  expect(current()).toContain("Tickets");
});

test("a window opened on #/start-work/<key> chooses that job and draws its page (spec #2396)", async () => {
  await openedOn("#/start-work/PAY-231");
  start();
  await settle();
  await settle();
  expect(location.hash).toBe("#/ticket/jira%3APAY-231");
  expect(chosenJob.id).toBe("jira:PAY-231");
  expect(target.textContent).not.toContain("Nothing lives at");
  expect(target.querySelector(".tf-jobcard .tf-jobkey")?.textContent).toBe("PAY-231");
});

test("a window opened on #/standup draws Time", async () => {
  await openedOn("#/standup");
  start();
  await settle();
  expect(location.hash).toBe("#/time/standup");
  expect(target.textContent).not.toContain("Nothing lives at");
  expect(current()).toContain("Time");
});

/** The launcher reads its sources' last runs from the shell's own (#1581): the `dialogs` snippet is handed them. */
test("the dialogs snippet receives the sources' run statuses the shell holds (#1581)", async () => {
  let runs: () => SourceSyncStatus[] = () => [];
  const dialogs = createRawSnippet((given: () => SourceSyncStatus[]) => {
    runs = given;
    return { render: () => "<i data-runs></i>" };
  });
  start({ dialogs });
  await settle();
  expect(target.querySelector("[data-runs]")).not.toBeNull();
  expect(runs().map((row) => `${row.source_id}:${row.last_outcome}`)).toEqual(["jira:ok"]);
});

// ---- *Sync now* in every role view's header (#2106) ----

/** Every built-in role, as one source claims it. */
const ALL_ROLES: RoleClaim[] = ["ticket-system", "wiki", "ci", "monitoring", "code-host"].map((role) => ({ role, reads: [] }));

/** The role views, each with the role its page names. */
const ROLE_VIEWS = ["#/tickets", "#/docs", "#/builds", "#/monitors", "#/code"];

/** Role syncs whose `sync_role` answers one run of `mock`, and whose `sync:state` the test sends. */
function roleSyncHarness() {
  const asked: string[] = [];
  const handlers = new Set<(event: { payload: unknown }) => void>();
  const ports: RoleSyncPorts = {
    syncRole: (role) => {
      asked.push(role);
      return Promise.resolve([{ source_id: "mock", run_id: 40 + asked.length }]);
    },
    syncNow: () => Promise.reject(new Error("a role view never runs one source")),
    syncStatus: () => Promise.resolve([]),
    listen: (_event, handler) => {
      handlers.add(handler);
      return Promise.resolve(() => handlers.delete(handler));
    },
  };
  const end = (run_id: number) => {
    const row: SourceSyncStatus = { source_id: "mock", running: false, run_id, started_at: null, last_finished_at: null, last_outcome: "ok", next_run_at: null, backoff_until: null, last_changed: null };
    for (const handler of [...handlers]) handler({ payload: row });
  };
  return { asked, syncs: createRoleSyncs(ports), end };
}

function syncButton(): HTMLButtonElement | null {
  return (
    seen<HTMLButtonElement>("button").find((button) =>
      ["Sync now", "Syncing…"].includes(button.textContent?.trim() ?? ""),
    ) ?? null
  );
}

test("every role view's header draws Sync now, once, and a view of no role draws none", async () => {
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }] });
  for (const view of ROLE_VIEWS) {
    await at(view);
    const buttons = seen("button").filter((button) => button.textContent?.trim() === "Sync now");
    expect(buttons, view).toHaveLength(1);
  }
  await at("#/inbox");
  expect(syncButton()).toBeNull();
});

test("Docs draws its Sync now last in its header (#2286)", async () => {
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }] });
  await at("#/docs");
  expect(syncButton()?.parentElement?.matches(".tf-fhead .tf-acts")).toBe(true);
  expect(syncButton()?.parentElement?.lastElementChild).toBe(syncButton());
});

test("Code's Sync now is a default-size header button, last in the header (#2238, #2295)", async () => {
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }] });
  await at("#/code");
  const acts = seen(".tf-fhead .tf-acts").find((el) => el.contains(syncButton()));
  const names = [...(acts?.children ?? [])].map((el) => el.textContent?.trim());
  // No job here, so no *New pull request* either (F-252): a repository's page offers it. *Clone all…* (PR #2479) before it.
  expect(names).toEqual(["Clone all…", "Sync now"]);
  expect(syncButton()!.classList.contains("tf-btn")).toBe(true);
  expect(syncButton()!.classList.contains("tf-sm"), "a header button is default size").toBe(false);
});

test("every role view's Sync now is a header's default-size button, and Builds' is last in its header (#2287)", async () => {
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }] });
  for (const view of ROLE_VIEWS) {
    await at(view);
    expect(syncButton()?.classList.contains("tf-sm"), view).toBe(false);
  }
  await at("#/builds");
  expect(syncButton()?.closest(".tf-fhead .tf-acts")?.lastElementChild).toBe(syncButton());
});

test("a role with no enabled source draws no Sync now", async () => {
  start({
    sources: [
      { id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: false },
      { id: "jira", display_name: "Jira", roles: [{ role: "ticket-system", reads: [] }], enabled: true },
    ],
  });
  await at("#/tickets");
  expect(syncButton()?.textContent?.trim()).toBe("Sync now");
  for (const view of ROLE_VIEWS.slice(1)) {
    await at(view);
    expect(syncButton(), view).toBeNull();
  }
});

test("Sync now says Syncing… and is off, holding focus, until its runs end, then returns", async () => {
  const { asked, syncs, end } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  await at("#/docs");
  syncButton()!.click();
  await settle();
  expect(asked).toEqual(["wiki"]);
  expect(syncButton()?.textContent?.trim()).toBe("Syncing…");
  expect(syncButton()?.getAttribute("aria-disabled")).toBe("true");

  // Still going on another view of the role? No: each role has its own runs.
  await at("#/builds");
  expect(syncButton()?.textContent?.trim()).toBe("Sync now");
  await at("#/docs");
  expect(syncButton()?.textContent?.trim()).toBe("Syncing…");

  end(41);
  await settle();
  expect(syncButton()?.textContent?.trim()).toBe("Sync now");
  expect(syncButton()?.hasAttribute("aria-disabled")).toBe(false);
});

test("a view not re-read on a run's end reads again when its Sync now runs end", async () => {
  const { asked, syncs, end } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  await at("#/tickets");
  const before = boardReads.n;
  syncButton()!.click();
  await settle();
  expect(asked).toEqual(["ticket-system"]);
  expect(boardReads.n).toBe(before);

  end(41);
  await settle();
  expect(boardReads.n).toBeGreaterThan(before);
});

// ---- ⌘R presses the page's Refresh or Sync now (#2156) ----

/** ⌘R, from the focused element as the webview sends it. */
function cmdR(options: KeyboardEventInit = {}) {
  return press("r", { metaKey: true, ...options });
}

test("⌘R on every role view runs its header's Sync now, as a click does, and the webview never reloads", async () => {
  const { asked, syncs } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  for (const view of ROLE_VIEWS) {
    await at(view);
    expect(cmdR().defaultPrevented, view).toBe(true);
    await settle();
  }
  expect(asked).toEqual(["ticket-system", "wiki", "ci", "monitoring", "code-host"]);
  // Ctrl+R off the Mac, and ⇧⌘R, the webview's other reload.
  await at("#/tickets");
  expect(press("r", { ctrlKey: true }).defaultPrevented).toBe(true);
  expect(press("R", { metaKey: true, shiftKey: true }).defaultPrevented).toBe(true);
});

test("⌘R while Sync now says Syncing… runs nothing more, and a held key presses once", async () => {
  const { asked, syncs, end } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  await at("#/docs");
  cmdR();
  await settle();
  expect(syncButton()?.getAttribute("aria-disabled")).toBe("true");
  expect(cmdR().defaultPrevented).toBe(true);
  await settle();
  expect(asked).toEqual(["wiki"]);

  end(41);
  await settle();
  cmdR({ repeat: true });
  await settle();
  expect(asked).toEqual(["wiki"]);
});

test("⌘R where no button is drawn does nothing, and still never reloads", async () => {
  const { asked, syncs } = roleSyncHarness();
  start({
    sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: false }],
    roleSyncs: syncs,
  });
  for (const view of ["#/docs", "#/settings", "#/time/2026-08-22", "#/inbox"]) {
    await at(view);
    expect(syncButton(), view).toBeNull();
    expect(cmdR().defaultPrevented, view).toBe(true);
    await settle();
  }
  expect(asked).toEqual([]);
});

test("⌘R with the launcher or a dialog open does nothing, and runs again once it closes", async () => {
  const { asked, syncs } = roleSyncHarness();
  const layers = createLayers();
  const offDialog = layers.add({ kind: "dialog", close: () => offDialog() });
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs, layers });
  await at("#/builds");
  expect(cmdR().defaultPrevented).toBe(true);
  await settle();
  expect(asked).toEqual([]);

  offDialog();
  cmdR();
  await settle();
  expect(asked).toEqual(["ci"]);
});

test("⌘R in a text field still presses the page's button", async () => {
  const { asked, syncs } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  await at("#/code");
  const field = filterField("payments");
  expect(cmdR().defaultPrevented).toBe(true);
  await settle();
  expect(asked).toEqual(["code-host"]);
  expect(field.value).toBe("payments");
});

test("⌘R on an item's page runs its Refresh, as a click does", async () => {
  start({ sources: [{ id: "surveys", display_name: "Harbour surveys", roles: [{ role: "wasm-fixture:survey-desk", reads: [] }] }] });
  await at(entityAddress("survey", "surveys:survey-1"));
  const button = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Refresh");
  expect(button).toBeDefined();
  expect(cmdR().defaultPrevented).toBe(true);
  await settle();
  expect(refreshed).toEqual(["surveys:survey-1"]);
  expect(button?.textContent?.trim()).toBe("Refreshing…");
  // Disabled while it reads: a second press asks nothing more.
  cmdR();
  await settle();
  expect(refreshed).toEqual(["surveys:survey-1"]);
});

// ---- a page keep-alive holds hidden (#2247) ----

test("a page kept hidden takes no keys: / focuses nothing in it", async () => {
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }] });
  for (const view of ["#/tickets", "#/docs", "#/builds", "#/sets"]) {
    await at(view);
  }
  for (const view of ["#/time", "#/settings"]) {
    await at(view);
    (document.activeElement as HTMLElement | null)?.blur();
    press("/");
    expect(document.activeElement?.closest("[hidden]") ?? null, view).toBeNull();
  }
});

test("⌘R never presses the Sync now of a page kept hidden", async () => {
  const { asked, syncs } = roleSyncHarness();
  start({ sources: [{ id: "mock", display_name: "Tidewater", roles: ALL_ROLES, enabled: true }], roleSyncs: syncs });
  await at("#/docs");
  await at("#/settings");
  expect(seen(".tf-syncnow")).toHaveLength(0);
  cmdR();
  await settle();
  expect(asked).toEqual([]);
});

test("the stored Pages kept open reaches the page host once the database answers", async () => {
  start({ pagesKeptOpen: () => Promise.resolve(0) });
  await settle();
  await at("#/time");
  await at("#/inbox");
  expect(target.querySelectorAll(".tf-kept"), "none kept besides the page in front").toHaveLength(1);
});

test("a set or a clear of a state colour drops the hidden pages, so each reads its states again on its return; other activity keeps them (spec #2463)", async () => {
  const handlers = new Map<string, (event: { payload: unknown }) => void>();
  start({ listen: (event, handler) => (handlers.set(event, handler), Promise.resolve(() => {})) });
  await settle();
  await at("#/time");
  await at("#/inbox");
  await at("#/settings");
  const kept = target.querySelectorAll(".tf-kept").length;
  expect(kept, "Time and Inbox are kept behind Settings").toBeGreaterThanOrEqual(3);
  const line = (verb: string) => ({ payload: { id: 1, at: "2026-11-03T10:00:00Z", actor: "user", verb, entity_id: null, detail: {} } });

  handlers.get("activity:new")!(line("link_created"));
  await settle();
  expect(target.querySelectorAll(".tf-kept"), "another line is no colour change").toHaveLength(kept);

  handlers.get("activity:new")!(line("state_tone_set"));
  await settle();
  expect(target.querySelectorAll(".tf-kept"), "Settings alone, in front").toHaveLength(1);

  await at("#/inbox");
  handlers.get("activity:new")!(line("state_tone_cleared"));
  await settle();
  expect(target.querySelectorAll(".tf-kept")).toHaveLength(1);
});

test("the saved command renderers are in the registry once the database answers (#2262)", async () => {
  start({
    userRenderers: () =>
      Promise.resolve([{ id: "plantuml", name: "PlantUML", command: "plantuml -tsvg -pipe", patterns: ["*.puml"], fences: ["plantuml"], input: "text", output: "svg", timeout_secs: 10, diff: false }]),
  });
  try {
    await settle();
    expect(renderersForFence("plantuml").map((r) => r.id)).toEqual(["command:plantuml", "source"]);
  } finally {
    installCommands([]);
  }
});

test("the default renderers per file pattern are held once the database answers (#2263)", async () => {
  start({ rendererDefaults: () => Promise.resolve([{ pattern: "*.md", renderer: "source", pipeline: null }]) });
  await settle();
  expect(rendererDefaults.list).toEqual([{ pattern: "*.md", renderer: "source", pipeline: null }]);
});

test("the named pipelines are held once the database answers, and every diff reads its file's default from them (#2265, #2270)", async () => {
  start({
    rendererDefaults: () => Promise.resolve([{ pattern: "*.json.b64", renderer: "", pipeline: "b64" }]),
    namedPipelines: () => Promise.resolve([{ id: "b64", name: "Base64 JSON", steps: [{ step: "base64_decode" }] }]),
  });
  await settle();
  expect(defaultPipelines.of("fixtures/hooks.json.b64")).toEqual({ name: "Base64 JSON", pattern: "*.json.b64", steps: [{ step: "base64_decode" }] });
  expect(defaultPipelines.of("README.md")).toBeNull();
  // An edit in Settings reaches the diffs: the lookup reads the held list at each ask.
  namedPipelines.hold([{ id: "b64", name: "Base64 JSON", steps: [{ step: "base64_decode" }, { step: "pretty", format: "json" }] }]);
  expect(defaultPipelines.of("x.json.b64")?.steps).toHaveLength(2);
});

// ---- Zen mode, everywhere in Code (Z1): the shell owns its key and its Esc rung ----

import { zen } from "./zen.svelte";

test("Zen mode: Z on any Code page, no button in the top bar, held from page to page, Esc leaves it, and leaving Code ends it", async () => {
  start();
  await at("#/code");
  const main = seen("main.tf-main")[0]!;
  expect(seen(".tf-top > .tf-zenbtn")).toHaveLength(0);
  expect(main.classList.contains("tf-zen")).toBe(false);
  press("z");
  expect(zen.shown).toBe(true);
  expect(main.classList.contains("tf-zen")).toBe(true);
  // It holds while the reader moves inside Code.
  await at("#/code/prs");
  expect(main.classList.contains("tf-zen")).toBe(true);
  // Esc leaves it before it leaves the page.
  press("Escape");
  await settle();
  expect(zen.on).toBe(false);
  expect(location.hash).toBe("#/code/prs");
  press("z");
  expect(zen.shown).toBe(true);
  // Another section ends it; Z does nothing outside Code.
  await at("#/tickets");
  expect(zen.on).toBe(false);
  const z = press("z");
  expect(z.defaultPrevented).toBe(false);
  expect(main.classList.contains("tf-zen")).toBe(false);
  // Coming back into Code starts with it off.
  await at("#/code");
  expect(zen.on).toBe(false);
});

test("Zen mode: Z typed in a field is a letter, and a dialog over the page keeps its keys", async () => {
  const layers = createLayers();
  start({ layers });
  await at("#/code");
  const field = seen<HTMLInputElement>("input")[0]!;
  field.focus();
  press("z");
  expect(zen.on).toBe(false);
  field.blur();
  const off = layers.add({ kind: "dialog", close: () => off() });
  press("z");
  expect(zen.on).toBe(false);
  off();
  press("z");
  expect(zen.on).toBe(true);
  zen.on = false;
});

test("Secrets: #/passwords/... redirects cleanly, / and Mod+/ open launcher with #s , and Mod+F focuses the local filter (#2515)", async () => {
  const onsearch = vi.fn();
  start({ onsearch });
  await at("#/passwords");
  expect(location.hash).toBe("#/secrets");
  expect(navEntry("Secrets").getAttribute("aria-current")).toBe("page");
  expect(target.querySelector(".tf-pw-page h1")?.textContent).toBe("Secrets");
  await at("#/passwords/entry/pw%3Ae1");
  expect(location.hash).toBe("#/secrets/entry/pw%3Ae1");
  // `/` outside a text input is not swallowed by TfPasswords and opens the launcher seeded with `#s `.
  press("/");
  expect(onsearch).toHaveBeenLastCalledWith("#s ");
  // The real Secrets filter input rendered by TfPasswords: jsdom lacks layout, so stub `getClientRects` for `shownBox()`.
  const field = target.querySelector<HTMLInputElement>(".tf-pw-filter input")!;
  expect(field).not.toBeNull();
  field.getClientRects = () => [{ width: 120, height: 24 }] as unknown as DOMRectList;
  // `Mod+/` opens the launcher seeded with `#s ` even from inside the filter input.
  field.focus();
  onsearch.mockClear();
  press("/", { metaKey: true });
  expect(onsearch).toHaveBeenLastCalledWith("#s ");
  field.blur();
  // `Mod+F` focuses the real local filter box instead of opening the launcher.
  onsearch.mockClear();
  press("f", { metaKey: true });
  expect(document.activeElement).toBe(field);
  expect(onsearch).not.toHaveBeenCalled();
});
