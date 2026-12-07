/**
 * The Settings sections besides Sources (#831), against stand-ins for every
 * command, so what each control sends is what the test reads.
 */
import { pageContext } from "../kept-pages.svelte";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { BackupStatus } from "../../ipc/backup";
import type { KindStateColours } from "../../ipc/sources";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import { createTheme, type Theme } from "../theme.svelte";
import type { SectionPorts, SettingsPorts } from "./ports";
import TfSettings from "./TfSettings.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  location.hash = "";
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const NOW = new Date(2026, 9, 15, 14, 30);
const DIR = "~/Library/Application Support/knobas/backups";

function status(over: Partial<BackupStatus["schedule"]> = {}): BackupStatus {
  return {
    schedule: { enabled: true, hour: 2, minute: 0, keep: 14, ...over },
    directory: DIR,
    last: { taken_at: new Date(2026, 9, 15, 2, 0).toISOString(), file: "knobas-20261015-020000.knobas", bytes: 48 * 1024 * 1024 },
    next_due_at: null,
    archives: [
      { file: "knobas-20261015-020000.knobas", bytes: 48 * 1024 * 1024, share: false },
      { file: "knobas-share-20261012-101500.knobas", bytes: 2 * 1024 * 1024, share: true },
    ],
  };
}

const sourcePorts: SettingsPorts = {
  listSources: () => Promise.resolve([]),
  listAdapters: () => Promise.resolve([]),
  syncStatus: () => Promise.resolve([]),
  listSyncRuns: () => Promise.resolve([]),
  updateSource: () => Promise.reject(new Error("unused")),
  backfillSource: () => Promise.resolve(0),
  acceptTombstones: () => Promise.resolve(0),
  deleteSource: () => Promise.resolve(),
  setSourceSecret: () => Promise.reject(new Error("unused")),
  testSource: () => Promise.reject(new Error("unused")),
  syncNow: () => Promise.resolve(0),
  watchSync: () => Promise.resolve(null),
  syncAll: () => Promise.resolve([]),
  addSource: () => Promise.reject(new Error("unused")),
  previewInstallAdapter: () => Promise.reject(new Error("unused")),
  installAdapter: () => Promise.reject(new Error("unused")),
  listInstalledAdapters: () => Promise.resolve([]),
  checkAdapterUpdates: () => Promise.resolve([]),
  previewUpdateAdapter: () => Promise.reject(new Error("unused")),
  updateAdapter: () => Promise.reject(new Error("unused")),
  switchAdapterPermission: () => Promise.reject(new Error("unused")),
  installedPages: () => Promise.resolve([]),
  setPageHidden: () => Promise.reject(new Error("unused")),
  countedOnNav: () => Promise.resolve(true),
  setCountedOnNav: () => Promise.reject(new Error("unused")),
  uninstallAdapter: () => Promise.reject(new Error("unused")),
  listen: () => Promise.resolve(() => {}),
  ticketViews: () => Promise.resolve([]),
  hideSavedView: () => Promise.resolve(),
  appStatus: () => Promise.resolve({ secrets_in_memory: false }),
  runEmbeddedHtml: () => Promise.resolve(true),
  setRunEmbeddedHtml: () => Promise.resolve(true),
};

/** Appearance's State colours (#2466): a kind per adapter family, so its board draws. */
function fakeStateColours(): Pick<SectionPorts, "stateColours" | "setToneOverride" | "clearToneOverrides"> {
  const kinds: KindStateColours[] = ["build", "monitor", "pr", "ticket"].map((kind) => ({
    kind,
    has_category: kind === "ticket",
    words: [{ word: "settled", declared: true, declared_tone: "ok", category_tone: null, yours: null, tone: "ok", origin: "adapter" }],
  }));
  return {
    stateColours: vi.fn(() => Promise.resolve(kinds)),
    setToneOverride: vi.fn(() => Promise.resolve(kinds)),
    clearToneOverrides: vi.fn(() => Promise.resolve(kinds)),
  };
}

function sectionPorts(over: Partial<SectionPorts> = {}) {
  return {
    pagesKeptOpen: vi.fn(() => Promise.resolve(5)),
    setPagesKeptOpen: vi.fn((count: number) => Promise.resolve(Math.min(15, count))),
    smoothScrolling: vi.fn((): Promise<boolean | null> => Promise.resolve(true)),
    setSmoothScrolling: vi.fn((on: boolean): Promise<boolean | null> => Promise.resolve(on)),
    passiveAttribution: vi.fn(() => Promise.resolve(true)),
    setPassiveAttribution: vi.fn((on: boolean) => Promise.resolve(on)),
    notify: vi.fn(() => Promise.resolve()),
    standupPublishTarget: vi.fn(() => Promise.resolve({ source_id: "confluence", parent: "confluence:98400" })),
    setStandupPublishTarget: vi.fn((target) => Promise.resolve(target)),
    getEntity: vi.fn(() =>
      Promise.resolve({
        row: {
          entity_id: "confluence:98400",
          kind: "page",
          source_id: "confluence",
          title: "Standups",
          updated_at: null,
          synced_at: "2026-10-15T00:00:00Z",
          path: "Payments",
          state: null,
        },
      }),
    ),
    search: vi.fn(() => Promise.resolve({ groups: [] })) as unknown as SectionPorts["search"],
    listSources: vi.fn(() => Promise.resolve([])),
    listAdapters: vi.fn(() => Promise.resolve([])),
    monitoringSettings: vi.fn(() => Promise.resolve({ sample_retention_days: 30, response_time_warn_ms: 2000 })),
    setMonitoringSettings: vi.fn((settings) => Promise.resolve(settings)),
    backupStatus: vi.fn(() => Promise.resolve(status())),
    backupNow: vi.fn(() => Promise.resolve({ taken_at: NOW.toISOString(), file: "knobas-new.knobas", bytes: 48 * 1024 * 1024 })),
    setBackupSchedule: vi.fn((schedule) => Promise.resolve({ ...status(), schedule })),
    shareExport: vi.fn(() => Promise.resolve({ taken_at: NOW.toISOString(), file: "knobas-share-new.knobas", bytes: 1024 })),
    restoreBackup: vi.fn(() => Promise.resolve()),
    smartLists: vi.fn(() => Promise.resolve([])),
    favourites: vi.fn(() => Promise.resolve([])),
    keys: vi.fn(() => Promise.resolve({ lists: [], actions: [] })),
    ticketViews: vi.fn(() => Promise.resolve([])),
    linkSets: vi.fn(() => Promise.resolve([])),
    ...fakeStateColours(),
    appStatus: vi.fn(() => Promise.resolve({ app_version: "1.6.0" })),
    dbStats: vi.fn(() =>
      Promise.resolve({
        db_bytes: 1.2 * 1024 ** 3,
        entity_count: 400,
        item_count: 18400,
        per_source: [],
        oldest_synced_at: null,
        newest_synced_at: null,
      }),
    ),
    reindexFts: vi.fn(() => Promise.resolve()),
    openLogs: vi.fn(() => Promise.resolve()),
    openBackupFolder: vi.fn(() => Promise.resolve()),
    ...over,
  } satisfies SectionPorts;
}

async function settle() {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

// A page keep-alive holds hidden (#2249): `open` mounts Settings inside it.
const page = $state({ shown: true });
const hiddenable = pageContext(() => page.shown);

async function open(section: string, p = sectionPorts(), extra: { theme?: Theme } = {}) {
  view = mount(TfSettings, {
    target,
    context: hiddenable,
    props: {
      rest: [section],
      job: null,
      ready: true,
      ports: sourcePorts,
      sectionPorts: p,
      layers: createLayers(),
      now: () => NOW,
      theme: extra.theme ?? createTheme(),
    },
  });
  await settle();
  return p;
}

function button(text: string): HTMLButtonElement {
  const found = [...target.querySelectorAll("button")].find((el) => el.textContent?.trim() === text);
  if (!found) throw new Error(`no button "${text}"`);
  return found;
}

/** The file names the open dialog lists, one pick each. */
const listedFiles = () =>
  [...target.querySelectorAll<HTMLInputElement>('[role="dialog"] [role="radiogroup"] input[type="radio"]')].map((el) => el.value);

/** The radio for one listed file in the open dialog. */
const pickFor = (file: string) =>
  target.querySelector<HTMLInputElement>(`[role="dialog"] [role="radiogroup"] input[type="radio"][value="${file}"]`)!;

/** The section's status with one more archive in the folder, as a later read finds it. */
function statusWith(file: string, share: boolean): BackupStatus {
  const first = status();
  return { ...first, archives: [...first.archives, { file, bytes: 1024, share }] };
}

test("Share ticks map to the export's parts, and a part that does not exist is not drawn", async () => {
  const p = await open("backup");
  const ticks = () => [...target.querySelectorAll(".tf-stg-checks label")].map((el) => el.textContent?.trim());
  // No saved smart list, no ticket view and no link set: no tick for any.
  expect(ticks()).toEqual(["Links", "Contexts", "Assets and routes", "Sources, without passwords", "Notes", "Time"]);
  const notes = [...target.querySelectorAll<HTMLLabelElement>(".tf-stg-checks label")].find((el) =>
    el.textContent?.includes("Notes"),
  )!;
  notes.querySelector("input")!.click();
  flushSync();
  button("Export…").click();
  await settle();
  expect(p.shareExport).toHaveBeenCalledWith({
    links: true,
    contexts: true,
    assets: true,
    sources: true,
    smart_lists: false,
    ticket_views: false,
    link_sets: false,
    state_colours: false,
    notes: true,
    time: false,
  });
  expect(toasts.items.some((toast) => toast.text === `Saved knobas-share-new.knobas to ${DIR}`)).toBe(true);
});

test("Restore from a file… lists the backups and Import… the share exports, each restoring that file", async () => {
  const p = await open("backup");
  button("Restore from a file…").click();
  await settle();
  expect(listedFiles()).toEqual(["knobas-20261015-020000.knobas"]);
  pickFor("knobas-20261015-020000.knobas").click();
  flushSync();
  button("Restore").click();
  await settle();
  expect(p.restoreBackup).toHaveBeenCalledWith("knobas-20261015-020000.knobas");
  expect(target.querySelector('[role="dialog"]')).toBeNull();

  button("Import…").click();
  await settle();
  expect(target.querySelector('[role="dialog"] h2')?.textContent).toBe("Import a share export");
  expect(listedFiles()).toEqual(["knobas-share-20261012-101500.knobas"]);
  pickFor("knobas-share-20261012-101500.knobas").click();
  flushSync();
  button("Import").click();
  await settle();
  expect(p.restoreBackup).toHaveBeenLastCalledWith("knobas-share-20261012-101500.knobas");
});

test("a restore into a knobas that holds data is refused: the dialog stays and says why", async () => {
  const refusal = {
    code: "conflict",
    message: "the database already holds knobas data. Merge-restore is not built yet -- restore into an empty knobas instead",
  };
  const p = await open("backup", sectionPorts({ restoreBackup: vi.fn(() => Promise.reject(refusal)) }));
  // Opening the dialog writes nothing; only a file's own button does.
  button("Restore from a file…").click();
  await settle();
  expect(p.restoreBackup).not.toHaveBeenCalled();
  // The toast store is the app's one, so count only what this press adds.
  const before = toasts.items.length;
  target.querySelector<HTMLInputElement>('[role="dialog"] [role="radiogroup"] input')!.click();
  flushSync();
  button("Restore").click();
  await settle();
  expect(p.restoreBackup).toHaveBeenCalledOnce();
  expect(target.querySelector('[role="dialog"]')).not.toBeNull();
  expect(toasts.items.slice(before).map((toast) => [toast.tone, toast.text])).toEqual([
    ["err", `Restore refused: ${refusal.message}`],
  ]);
});

test("Restore from a file… is a pick and a footer primary, newest first with nothing picked: restoring replaces what is stored (Björn, 2026-11-06, reversing #2343's first pick)", async () => {
  const p = await open("backup", sectionPorts({ backupStatus: vi.fn(() => Promise.resolve(statusWith("knobas-20261014-020000.knobas", false))) }));
  button("Restore from a file…").click();
  await settle();
  expect(target.querySelector('[role="dialog"] [role="radiogroup"]')?.getAttribute("aria-label")).toBe("Backups");
  expect(listedFiles()).toEqual(["knobas-20261015-020000.knobas", "knobas-20261014-020000.knobas"]);
  expect(listedFiles().map((file) => pickFor(file).checked)).toEqual([false, false]);
  expect(button("Restore").disabled).toBe(true);
  expect(target.querySelector('[role="dialog"] .tf-dwhy')?.textContent).toBe("Pick a file.");
  expect(
    [...target.querySelectorAll('[role="dialog"] button')].filter((b) => b.textContent!.trim() === "Restore"),
    "one Restore, the footer's, none per row",
  ).toHaveLength(1);
  pickFor("knobas-20261014-020000.knobas").click();
  flushSync();
  button("Restore").click();
  await settle();
  expect(p.restoreBackup).toHaveBeenCalledExactlyOnceWith("knobas-20261014-020000.knobas");
});

