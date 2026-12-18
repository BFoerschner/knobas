/**
 * The commands Settings reads and writes, injectable so a component test
 * needs no Tauri bridge: `SettingsPorts` for Sources and a source's page
 * (#830), `SectionPorts` for the other sections (#831). Every one of them
 * already existed, but for `watch_sync`, which #1384 added for the run in
 * flight on a source's page.
 */
import { Channel } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";

import { appStatus, pagesKeptOpen, setPagesKeptOpen, setSmoothScrolling, smoothScrolling, type AppStatus, type InstalledFont } from "../../ipc/app";
import { forgetAnswers } from "../../ipc/answer-cache";
import { monitoringSettings, setMonitoringSettings, type MonitoringSettings } from "../../ipc/assets";
import {
  backupNow,
  backupStatus,
  openBackupFolder,
  restoreBackup,
  setBackupSchedule,
  shareExport,
  type BackupRecord,
  type BackupSchedule,
  type BackupStatus,
  type ShareParts,
} from "../../ipc/backup";
import {
  getEntity,
  linkSets,
  notify,
  setStandupPublishTarget,
  standupPublishTarget,
  type EntityDetail,
  type EntityRow,
  type LinkSetRow,
  type PublishTarget,
} from "../../ipc/entity";
import {
  type Keys,
  favourites,
  hideSavedView,
  keys,
  search,
  smartLists,
  ticketViews,
  type SmartListSummary,
  type TicketViewRow,
} from "../../ipc/search";
import { passiveAttribution, setPassiveAttribution } from "../../ipc/time";
import { kindRegistry } from "../../shell/kind-registry.svelte";
import type { RefusedWritesPort } from "../../shell/refused-writes";
import {
  addSource,
  clearToneOverrides,
  backfillSource,
  acceptTombstones,
  dbStats,
  reindexFts,
  deleteSource,
  demoLoad,
  installAdapter,
  previewInstallAdapter,
  listInstalledAdapters,
  checkAdapterUpdates,
  previewUpdateAdapter,
  updateAdapter,
  switchAdapterPermission,
  uninstallAdapter,
  installedPages,
  setPageHidden,
  countedOnNav,
  setCountedOnNav,
  listAdapters,
  listSources,
  listSyncRuns,
  runEmbeddedHtml,
  setRunEmbeddedHtml,
  setSourceSecret,
  setToneOverride,
  stateColours,
  syncAll,
  syncNow,
  syncStatus,
  testSource,
  updateSource,
  watchSync,
  type ConnectionReport,
  type DbStats,
  type InstalledAdapter,
  type InstalledPage,
  type KindStateColours,
  type ToneChoice,
  type AdapterPreview,
  type AdapterStatus,
  type UpdatePreview,
  type Removal,
  type CredentialHealth,
  type NewSource,
  type SecretInput,
  type SourceDescriptor,
  type SourceDraft,
  type SourcePatch,
  type SourceSummary,
  type SourceSyncStatus,
  type SyncProgress,
  type SyncRunRow,
} from "../../ipc/sources";

export interface SettingsPorts {
  listSources: () => Promise<SourceSummary[]>;
  /** `demo_load`, *Load the Tidewater dataset* on the demo profile with no source (ux31); `demoLoad` when absent. */
  demoLoad?: () => Promise<unknown>;
  listAdapters: () => Promise<SourceDescriptor[]>;
  syncStatus: () => Promise<SourceSyncStatus[]>;
  listSyncRuns: (sourceId: string, limit: number) => Promise<SyncRunRow[]>;
  updateSource: (id: string, patch: SourcePatch) => Promise<SourceSummary>;
  backfillSource: (sourceId: string) => Promise<number>;
  /** *Accept removal* on a run the tombstone hold held back (#2702): accepts it once and starts the next run. */
  acceptTombstones: (sourceId: string) => Promise<number>;
  deleteSource: (id: string, purgeItems: boolean) => Promise<void>;
  setSourceSecret: (id: string, secret: SecretInput) => Promise<CredentialHealth>;
  testSource: (draft: SourceDraft) => Promise<ConnectionReport>;
  syncNow: (sourceId: string) => Promise<number>;
  /**
   * Watch the source's run in flight (#1384): `onmessage` hears its progress
   * and its ending until `stop` aborts; resolves with its id, or `null` when
   * none is in flight. The channel is built here, so a component test needs
   * no Tauri bridge.
   */
  watchSync: (
    sourceId: string,
    onmessage: (message: SyncProgress) => void,
    stop: AbortSignal,
  ) => Promise<number | null>;
  syncAll: () => Promise<number[]>;
  /** *Add a source* (#903): the secret and the row in one call, as the rooms `AddSource` sent it. */
  addSource: (input: NewSource) => Promise<SourceSummary>;
  /** *Install an adapter* in Add a source (#1202): what it would install, shown before the confirm (#2031). */
  previewInstallAdapter: (manifest: string) => Promise<AdapterPreview>;
  /** The install once confirmed, held to its preview's `confirm_sha256`. */
  installAdapter: (manifest: string, sha256: string, declined: string[]) => Promise<InstalledAdapter>;
  /** *Installed adapters* under Sources (#1209, #1210). */
  listInstalledAdapters: () => Promise<AdapterStatus[]>;
  checkAdapterUpdates: () => Promise<AdapterStatus[]>;
  /** What an *Update* switches to, beside what is installed (#2031). */
  previewUpdateAdapter: (kind: string) => Promise<UpdatePreview>;
  updateAdapter: (kind: string, sha256: string, declined: string[]) => Promise<AdapterStatus>;
  /** An optional permission switched in *Installed adapters* (#2661). */
  switchAdapterPermission: (kind: string, permission: string, held: boolean) => Promise<AdapterStatus>;
  uninstallAdapter: (kind: string, removals: Removal[]) => Promise<void>;
  /** The installed adapter pages (#2725): *Installed adapters* draws a switch per page that hides its entry (#2727). */
  installedPages: () => Promise<InstalledPage[]>;
  /** A page's entry hidden or shown (#2727); answers whether it is now hidden. */
  setPageHidden: (role: string, hidden: boolean) => Promise<boolean>;
  /** *Count on the navigation* for a source that fills a page (#2741): on by default. */
  countedOnNav: (sourceId: string) => Promise<boolean>;
  setCountedOnNav: (sourceId: string, on: boolean) => Promise<boolean>;
  listen: (event: string, handler: (event: { payload: unknown }) => void) => Promise<() => void>;
  /** Every ticket view (#812): a Jira source's page lists its Jira views (#878). */
  ticketViews: () => Promise<TicketViewRow[]>;
  /** *Hide* or *Show* a Jira view (#878). */
  hideSavedView: (id: string, hidden: boolean) => Promise<void>;
  /** Whether credentials live in memory for this session only (#1585): a source's credential row. */
  appStatus: () => Promise<Pick<AppStatus, "secrets_in_memory">>;
  /** *Run embedded HTML* for a wiki source (#2440): on until set. */
  runEmbeddedHtml: (id: string) => Promise<boolean>;
  setRunEmbeddedHtml: (id: string, on: boolean) => Promise<boolean>;
}

/**
 * `command`'s answer; once it is in, the window reads again what the adapters declare about their kinds (#2931), and
 * forgets the answers kept while the command ran, which the old adapters gave.
 */
async function adaptersChange<T>(command: Promise<T>): Promise<T> {
  const answer = await command;
  forgetAnswers();
  void kindRegistry.reload();
  return answer;
}

/**
 * The real commands, each looked up when it is called rather than when this
 * module loads, so a test that mocks `ipc/sources` with only the functions it
 * needs can still mount the shell.
 */
export const realSettingsPorts: SettingsPorts = {
  listSources: () => listSources(),
  demoLoad: () => demoLoad(),
  listAdapters: () => listAdapters(),
  syncStatus: () => syncStatus(),
  listSyncRuns: (sourceId, limit) => listSyncRuns(sourceId, limit),
  updateSource: (id, patch) => updateSource(id, patch),
  backfillSource: (sourceId) => backfillSource(sourceId),
  acceptTombstones: (sourceId) => acceptTombstones(sourceId),
  deleteSource: (id, purgeItems) => deleteSource(id, purgeItems),
  setSourceSecret: (id, secret) => setSourceSecret(id, secret),
  testSource: (draft) => testSource(draft),
  syncNow: (sourceId) => syncNow(sourceId),
  watchSync: (sourceId, onmessage, stop) => {
    const channel = new Channel<SyncProgress>();
    channel.onmessage = onmessage;
    // Tauri keeps a channel's callback registered for as long as the window
    // lives, so a page that left would otherwise stay reachable through it.
    // The backend sink stays enrolled until the run ends; what it sends after
    // this lands nowhere.
    stop.addEventListener("abort", () => (channel.onmessage = () => {}), { once: true });
    return watchSync(sourceId, channel);
  },
  syncAll: () => syncAll(),
  addSource: (input) => addSource(input),
  previewInstallAdapter: (manifest) => previewInstallAdapter(manifest),
  installAdapter: (manifest, sha256, declined) => adaptersChange(installAdapter(manifest, sha256, declined)),
  listInstalledAdapters: () => listInstalledAdapters(),
  checkAdapterUpdates: () => checkAdapterUpdates(),
  previewUpdateAdapter: (kind) => previewUpdateAdapter(kind),
  updateAdapter: (kind, sha256, declined) => adaptersChange(updateAdapter(kind, sha256, declined)),
  switchAdapterPermission: (kind, permission, held) => switchAdapterPermission(kind, permission, held),
  uninstallAdapter: (kind, removals) => adaptersChange(uninstallAdapter(kind, removals)),
  installedPages: () => installedPages(),
  setPageHidden: (role, hidden) => setPageHidden(role, hidden),
  countedOnNav: (sourceId) => countedOnNav(sourceId),
  setCountedOnNav: (sourceId, on) => setCountedOnNav(sourceId, on),
  listen: (event, handler) => tauriListen(event, handler),
  ticketViews: () => ticketViews(),
  hideSavedView: (id, hidden) => hideSavedView(id, hidden),
  appStatus: () => appStatus(),
  runEmbeddedHtml: (id) => runEmbeddedHtml(id),
  setRunEmbeddedHtml: (id, on) => setRunEmbeddedHtml(id, on),
};

/**
 * The commands the other Settings sections read and write (#831): Time,
 * Notifications' test, Standup, Monitoring, Backup and export, and Logs and
 * database. Every one exists already, the rooms UI's settings sections call
 * them: this ticket adds no command. Notifications' switches go through the
 * one store `inbox/notify.svelte.ts` keeps, not through here.
 */
export interface SectionPorts {
  /** *Pages kept open* (#2247), Settings › Performance. */
  pagesKeptOpen: () => Promise<number>;
  setPagesKeptOpen: (count: number) => Promise<number>;
  /** The installed font families, Settings › Appearance › *Code font*; the IPC read when omitted. */
  installedFonts?: () => Promise<InstalledFont[]>;
  /** *Smooth scrolling on 120 Hz displays*, Settings › Performance: `null` where the platform has no switch. */
  smoothScrolling: () => Promise<boolean | null>;
  setSmoothScrolling: (on: boolean) => Promise<boolean | null>;
  passiveAttribution: () => Promise<boolean>;
  setPassiveAttribution: (enabled: boolean) => Promise<boolean>;
  notify: (draft: { title: string; body: string; address: string }) => Promise<void>;
  standupPublishTarget: () => Promise<PublishTarget | null>;
  setStandupPublishTarget: (target: PublishTarget) => Promise<PublishTarget>;
  getEntity: (entityId: string) => Promise<Pick<EntityDetail, "row">>;
  search: typeof search;
  listSources: () => Promise<SourceSummary[]>;
  listAdapters: () => Promise<SourceDescriptor[]>;
  /** Which pages the publish target's picker offers the source's credential cannot add pages under (#2053); the IPC read when omitted. */
  refusedWrites?: RefusedWritesPort;
  monitoringSettings: () => Promise<MonitoringSettings>;
  /** Settings › Docs' spaces (PR #2479, 2026-11-17); the IPC read when omitted. */
  docsOutline?: () => Promise<import("../../ipc/entity").DocsTree>;
  /** Settings › Search's read (the everything-search decisions, D13); the IPC read when omitted. */
  searchSettings?: () => Promise<import("../../ipc/search").SearchSettings>;
  setMonitoringSettings: (settings: MonitoringSettings) => Promise<MonitoringSettings>;
  backupStatus: () => Promise<BackupStatus>;
  backupNow: () => Promise<BackupRecord>;
  setBackupSchedule: (schedule: BackupSchedule) => Promise<BackupStatus>;
  shareExport: (parts: ShareParts) => Promise<BackupRecord>;
  restoreBackup: (file: string) => Promise<void>;
  /** Whether any saved list exists, for the share export's tick (#507). */
  smartLists: () => Promise<Pick<SmartListSummary, "id">[]>;
  /** Whether any favourite exists (#2428): they ride in the saved lists' part, so either one draws its tick. */
  favourites: () => Promise<Pick<EntityRow, "entity_id">[]>;
  /** Whether any key is bound (#2429): the keys ride in the saved lists' part too. */
  keys: () => Promise<Pick<Keys, "lists" | "actions">>;
  /** Whether any ticket view exists, for the share export's tick (#812). */
  ticketViews: () => Promise<Pick<TicketViewRow, "id">[]>;
  /** Whether any link set exists, for the share export's tick (#870). */
  linkSets: () => Promise<Pick<LinkSetRow, "id">[]>;
  /**
   * The offered words per kind and the tone each draws: Settings › Appearance
   * › State colours draws them (#2466), and Settings › Backup reads whether
   * any word is *yours* for the share export's *State colours* tick (#2469).
   */
  stateColours: () => Promise<KindStateColours[]>;
  appStatus: () => Promise<Pick<AppStatus, "app_version">>;
  dbStats: () => Promise<DbStats>;
  reindexFts: () => Promise<void>;
  openLogs: () => Promise<void>;
  /**
   * Open the profile's backup folder (#1471): the share exports and backups
   * the Restore and Import dialogs list live there, under the hidden
   * `~/Library`. No path: the command opens the running profile's (#1704).
   */
  openBackupFolder: () => Promise<void>;
  /** Settings › Renderers (#2262); the IPC when omitted. */
  renderers?: import("./TfRenderersSection.svelte").RendererPorts;
  /** State colours (#2466): set a word's tone, answered with a fresh read. */
  setToneOverride: (kind: string, word: string, tone: ToneChoice) => Promise<KindStateColours[]>;
  /** State colours (#2466): clear one word's tone, or the kind's with `word: null`, answered with a fresh read. */
  clearToneOverrides: (kind: string, word: string | null) => Promise<KindStateColours[]>;
}

/** The real commands, each looked up when it is called (see above). */
export const realSectionPorts: SectionPorts = {
  pagesKeptOpen: () => pagesKeptOpen(),
  setPagesKeptOpen: (count) => setPagesKeptOpen(count),
  smoothScrolling: () => smoothScrolling(),
  setSmoothScrolling: (on) => setSmoothScrolling(on),
  passiveAttribution: () => passiveAttribution(),
  setPassiveAttribution: (enabled) => setPassiveAttribution(enabled),
  notify: (draft) => notify(draft),
  standupPublishTarget: () => standupPublishTarget(),
  setStandupPublishTarget: (target) => setStandupPublishTarget(target),
  getEntity: (entityId) => getEntity(entityId),
  search: (query) => search(query),
  listSources: () => listSources(),
  listAdapters: () => listAdapters(),
  monitoringSettings: () => monitoringSettings(),
  setMonitoringSettings: (settings) => setMonitoringSettings(settings),
  backupStatus: () => backupStatus(),
  backupNow: () => backupNow(),
  setBackupSchedule: (schedule) => setBackupSchedule(schedule),
  shareExport: (parts) => shareExport(parts),
  restoreBackup: (file) => adaptersChange(restoreBackup(file)),
  smartLists: () => smartLists(),
  favourites: () => favourites(),
  keys: () => keys(),
  ticketViews: () => ticketViews(),
  linkSets: () => linkSets(),
  stateColours: () => stateColours(),
  appStatus: () => appStatus(),
  dbStats: () => dbStats(),
  reindexFts: () => reindexFts(),
  setToneOverride: (kind, word, tone) => setToneOverride(kind, word, tone),
  clearToneOverrides: (kind, word) => clearToneOverrides(kind, word),
  // The rooms UI's `LogsSection` (#747): Tauri's path API and the opener,
  // whose `open-path` permission is scoped to `$APPLOG`; loaded on the press.
  openLogs: async () => {
    const { appLogDir } = await import("@tauri-apps/api/path");
    const { openPath } = await import("@tauri-apps/plugin-opener");
    await openPath(await appLogDir());
  },
  // The running profile's folder, chosen in Rust (#1704).
  openBackupFolder: () => openBackupFolder(),
};
