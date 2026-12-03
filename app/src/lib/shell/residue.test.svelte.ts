/**
 * **Nothing a component installs may outlive it.**
 *
 * Three findings in one review of this stream were the same hole: a `$effect`
 * teardown that could be deleted, or gutted to `() => {}`, with the whole
 * suite still green — a `window` listener that accumulates on every context
 * switch, a coalescing timer nothing cancels, and a seed that lands after
 * unmount and arms a `setTimeout` *after* the store was stopped. Each was
 * thoroughly tested for what it *draws*. None was tested for what it *leaves*.
 *
 * That is the same species as the `generate_handler!` survivor this PR was
 * built to close — *nothing pins that the thing which must be called is
 * called* — one layer up. So the answer here is the same kind of answer: not
 * three assertions about three teardowns, but one assertion about the class,
 * which holds for the component nobody has written yet.
 *
 * Every component with a `$effect` is mounted three times:
 *
 * 1. **Used, then unmounted.** The ordinary case: the listener was installed,
 *    the timer was armed, the subscription resolved — and all of it has to be
 *    gone.
 * 2. **Unmounted while its reads are still in flight.** `listen` is itself an
 *    `invoke` and resolves a tick or more later, so a shell that navigates
 *    during bring-up unmounts inside exactly that window. Nothing that lands
 *    afterwards may install anything.
 * 3. **Unmounted between answers.** The gap between those two: bring-up is
 *    past whatever guard it opens with, some answers are in and the rest are
 *    still coming. A subscription whose unlisten arrives after the teardown
 *    has nothing left to call it, so it has to be dropped rather than stored.
 *
 * Only `window` listeners are watched, never `document` — Svelte delegates
 * there and never cleans up, which `residue.ts` explains at length.
 *
 * A Tauri subscription is neither a DOM listener nor a timer, so the mocked
 * `listen` below **models it as one**: it adds a `window` listener under a
 * synthetic `tauri:` type and its unlisten removes it. A forgotten `off?.()`
 * and a forgotten `if (dead) unlisten()` then fail the same assertion as a
 * forgotten `removeEventListener`, which is the whole point of doing this once
 * instead of per component.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test, vi } from "vitest";

import type { CaptureShortcut, EntityDetail, EntityPage, EntityRow, Project } from "../ipc/entity";
import type { QueuedWrite } from "../ipc/sources";
import { sourceFacts } from "../tf/job/source-facts.fixture";
import Booting from "./Booting.svelte";

// ---------------------------------------------------------------------------
// Answers the test hands over on command, never on a timer.
// ---------------------------------------------------------------------------

/**
 * A promise the *test* decides when to resolve.
 *
 * Deliberately not `setTimeout`-based: this file counts outstanding timers, so
 * a mock that answered on one would be indistinguishable from the leak it is
 * looking for.
 */
const pending: { resolve: (value: unknown) => void; value: unknown }[] = [];

/** The spec worker's stand-in for the API explorer's parts (ux31): every call answers late, a spec of one operation. */
const oasEngine = (_session: number, call: { kind: string }) =>
  deferred(
    call.kind === "open"
      ? { ok: true, index: { key: "openapi", version: "3.0.0", title: "T", apiVersion: "1", description: "", servers: [], security: [], info: { contact: null, license: null, terms: "", externalDocs: null }, webhooks: [], tags: [], ops: [], pathRefs: [], schemas: [], schemaBase: "#/components/schemas/", problems: [] } }
      : call.kind === "changes"
        ? { ok: true, changes: { ops: { added: [], removed: [], changed: [] }, schemas: { added: [], removed: [], changed: [] } } }
        : call.kind === "shape"
          ? { props: [], variants: null, items: undefined, extra: undefined, description: "", facts: {}, base: "openapi.yaml" }
          : null,
  );
/** An explorer's state over {@link oasEngine}. */
const oasState = () => new OasState(new SpecSession(oasEngine as never, null), "openapi.yaml");

/** A highlighter that never answers. */
function lateRender() {
  return { highlight: () => ({ focus() {}, cancel() {} }) };
}

/** A command (ADR-0060) and ports that answer late, hearing through a real listener so its removal is seen. */
const ONEOFF = { id: "x", name: "X", command: "x {file}", stdin: "none" as const, files: [], folders: [], has: [], repo_holds: [], repos: [], shows: "auto" as const, start_in: "root" as const, path: [], env: [], colours: true, timeout_secs: 120, wsl_paths: false };
function oneoffPorts() {
  return {
    commands: () => deferred([]),
    run: () => deferred({ started: { run: "r", argv: ["x"], cwd: "/c", branch: null, head: null, started_at: Date.now(), already: false }, stop: () => {} }),
    stop: () => deferred(undefined),
    runs: () => deferred([]),
    lines: () => deferred(null),
    watch: () => deferred({ known: true, stop: () => {} }),
    save: () => deferred(""),
    result: () => deferred(new Uint8Array()),
    copy: () => deferred(undefined),
    setCommands: () => deferred([]),
    forget: () => deferred(undefined),
    shell: () => deferred({ on: true, offered: true, read: null }),
    repoCommands: () => deferred({ file: null, offered: [], failed: null }),
    copyRepoCommands: () => deferred([]),
    moved: () => {
      const heard = () => {};
      window.addEventListener("tauri:oneoff:moved", heard);
      return () => window.removeEventListener("tauri:oneoff:moved", heard);
    },
  };
}

function deferred<T>(value: T): Promise<T> {
  return new Promise<T>((resolve) => {
    pending.push({ resolve: resolve as (v: unknown) => void, value });
  });
}

/** Let every outstanding answer land. Safe to call when there are none. */
function land(): void {
  for (const entry of pending.splice(0)) entry.resolve(entry.value);
}

const ROW: EntityRow = {
  entity_id: "mock:PAY-231",
  kind: "ticket",
  source_id: "mock",
  title: "Retry failed SEPA payouts",
  updated_at: "2026-08-22T11:48:00Z",
  synced_at: "2026-08-22T14:30:00Z",
  path: null,
  state: null,
};

const PAGE: EntityPage = { rows: [ROW], total: 1, tally: null, groups: null };

const DETAIL: EntityDetail = {
  row: ROW,
  source: { id: "mock", display_name: "Tidewater (mock)", adapter_kind: "mock", enabled: true },
  kind_info: null,
  refreshes: true,
  body_text: "body",
  author: "mara",
  payload: { key: "PAY-231" },
  web_url: null,
  deleted_at: null,
  links: [],
  activity: [],
  builds: [],
  status: null,
  issue_type: null,
  priority: null,
  estimate_seconds: null,
  description: null,
  markup: "text",
};

/** What `entity_checkout` answers for the repo the panel case opens (#499). */
const CHECKOUT = {
  repo_entity_id: "mock:tidewater/payout-service",
  repo_url: "https://gitea.example.com/tidewater/payout-service",
  path: "/Users/mara/src/payout-service",
  found_by: "scan" as const,
  clones_root: "/Users/mara/src",
  clone_command: "git clone https://gitea.example.com/tidewater/payout-service",
  tree: null,
};

const NOTE = {
  note: {
    id: "note:7f2c",
    title: "SEPA retry investigation",
    body_md: "the counter starts at zero",
    created_at: "2026-08-22T11:48:00Z",
    updated_at: "2026-08-22T14:30:00Z",
  },
  refs: [],
  links: [],
};

vi.mock("../ipc/entity", () => ({
  // *Try it on* (#2562): nothing is pressed while the pages mount.
  openTry: () => deferred([]),
  // Where Docs opens and the spaces it hides (PR #2479, 2026-11-17), which the shell reads once ready: none chosen.
  docsChoices: () => Promise.resolve({ home: null, hidden: [] }),
  setDocsHome: () => Promise.resolve({ home: null, hidden: [] }),
  setDocsSpaceHidden: () => Promise.resolve({ home: null, hidden: [] }),
  // What a capture would attach (#503): the main window records its room and
  // its foreground here whenever either changes. Nothing in this file opens a
  // capture window, so it only has to answer.
  recordCaptureContext: () => Promise.resolve(),
  // The capture shortcut the settings section draws (#503). Nothing set, which
  // is the default, and no refusal to explain.
  captureShortcut: () => Promise.resolve({ accelerator: null, refusal: null }),
  setCaptureShortcut: () => Promise.reject(new Error("no shortcut is set in this test")),
  // The write the ticket detail's status select queues (#179). Not what this
  // file is about, so it refuses.
  submitWrite: () => Promise.reject(new Error("no write in this test")),
  // The asset editor's *Depends on* links (#875). Nothing here saves one.
  createLink: () => Promise.reject(new Error("no link in this test")),
  // The attachment preview's Download and the previews' default read (#2415). The case hands its own; these refuse.
  downloadAttachment: () => Promise.reject(new Error("no download in this test")),
  attachmentBytes: () => Promise.reject(new Error("no attachment read in this test")),
  // The pipeline page's two live reads (#851), answering late.
  pipelineSettings: () => deferred(null),
  olderPipelineRuns: () => deferred([]),
  runChain: () => deferred([]),
  // The run page's log read for its steps bar (#1003), answering late.
  runLog: () => deferred(null),
  // The desktop notification send (#339): the notifier store imports it at
  // module level. Nothing here notifies, so it refuses.
  notify: () => Promise.reject(new Error("no notification in this test")),
  // Contexts (#47): the store imports these at module level, so every mock of
  // this module has to define them even where no context is ever made.
  listContexts: () => Promise.resolve([]),
  // The project census the switcher's third derived population is built from
  // (#209). Empty here: this file is not about which rooms exist.
  listProjects: () => Promise.resolve([]),
  promoteContext: () => Promise.reject(new Error("no promotion in this test")),
  listEntities: () => deferred(PAGE),
  // What a ticket reaches (#817): the Tickets preview's default ports name it (#1030).
  jobReach: () => deferred([]),
  // A job's pipelines (#850).
  jobPipelines: () => deferred([]),
  // The standup digest (#288). The `ports` prop is what the case below drives
  // the view through; this is here because the module-level import resolves
  // whether or not a prop overrides it.
  standupDigest: () =>
    deferred({ yesterday_day: null, yesterday: [], today: [], blockers: [], infrastructure: [] }),
  // The standup protocol under the digest (#289), deferred like the rest so
  // the view can be unmounted with its reads in flight.
  standupProtocol: () =>
    deferred({
      day: "2026-09-03",
      note_id: "note:1",
      page_title: "2026-09-03",
      publication: null,
      owed_tickets: [],
      changed_since: false,
      page_moved: false,
      again: null,
    }),
  standupPublishTarget: () => deferred(null),
  setStandupPublishTarget: () => deferred(null),
  publishStandupProtocol: () => deferred(null),
  publishStandupProtocolAgain: () => deferred(null),
  createActionItemTicket: () => deferred(null),
  actionItemTicket: () => deferred(null),
  // The Tickets tile's read (#178). Deferred like the rest, so the tile is
  // unmounted mid-flight by the test that checks it leaves nothing behind.
  miniBoard: () => deferred({ columns: [], sources: [] }),
  // No source view (#661): the panel is the mirror's, as before.
  entityView: () => Promise.resolve(null),
  getEntity: () => deferred(DETAIL),
  // What many ids are in one read (the query audit): deferred like `getEntity`.
  entityBriefs: () => deferred([]),
  batchedBrief: () => () => deferred(null),
  cardReads: () => deferred({ reached: [], sections: [] }),
  getNote: () => deferred(NOTE),
  saveNote: () => deferred(NOTE),
  deleteNote: () => deferred(true),
  unlink: () => deferred(undefined),
  // The start-work stepper's reads, deferred like everything else, so it can be
  // unmounted with both still in flight.
  startWorkFlow: () => deferred([]),
  startWorkRun: () => deferred([]),
  startWorkRetry: () => deferred([]),
  startWorkSkip: () => deferred([]),
  startWorkAmend: () => deferred([]),
  // The checkout panel's read and its two writes (#499), deferred like the
  // rest so the panel can be unmounted with the read still in flight -- which
  // is the case that matters, because the panel's effect *is* that read.
  entityCheckout: () => deferred(CHECKOUT),
  setCheckoutOverride: () => deferred(CHECKOUT),
  setClonesRoot: () => deferred(undefined),
  openCheckout: () => deferred(undefined),
}));

/**
 * The sources view's IPC.
 *
 * Every read answers through `deferred`, so `land()` decides when it lands —
 * which is what lets the second pass unmount the view *inside* the window
 * where its `list_sources` is still in flight.
 */
vi.mock("../ipc/sources", () => ({
  listSources: () => deferred([]),
  // What knobas looks at again (#2595), read once by the first item page that says *Looking for changes…* (#2615).
  lookingAgain: () => deferred([]),
  syncNow: () => deferred(1),
  syncAll: () => deferred([1]),
  deleteSource: () => deferred(undefined),
  setSourceSecret: () =>
    deferred({
      source_id: "mock",
      state: "ok",
      checked_at: null,
      detail: null,
      secret_expires_at: null,
    }),
  credentialHealth: () => deferred([]),
  syncStatus: () => deferred([]),
  listSyncRuns: () => deferred([]),
  dbStats: () =>
    deferred({
      db_bytes: 0,
      entity_count: 0,
      item_count: 0,
      per_source: [],
      oldest_synced_at: null,
      newest_synced_at: null,
    }),
  listAdapters: () => deferred([]),
  addSource: () => deferred(undefined),
  testSource: () => deferred({ ok: true, account: null, server_version: null, secret_expires_at: null, error: null, code: null, elapsed_ms: 1, detail: null, discovered: {} }),
  reindexFts: () => deferred(undefined),
  pendingWrites: () => deferred([]),
  // The installed adapter pages and a page's view (#2726): none installed.
  installedPages: () => deferred([]),
  setPageHidden: () => deferred(false),
  pageCounts: () => deferred([]),
  countedOnNav: () => deferred(true),
  setCountedOnNav: (_id: string, on: unknown) => deferred(on),
  pageView: () => deferred(null),
  pageHeld: () => deferred(null),
  pageRail: () => deferred(null),
  pageRailDrawn: () => deferred(null),
  pageOlder: () => deferred(null),
  pageRows: () => deferred(null),
  pageCatchUp: () => deferred({ asked: [], run_in_flight: false }),
  pagePace: () => deferred(null),
  setPagePace: (_id: string, pace: unknown) => deferred(pace),
  sourceKeeps: () => deferred([]),
  setSourceKeep: () => deferred([]),
  parentKeeps: () => deferred([]),
  setParentKeep: () => deferred([]),
  pageAsksFirst: () => deferred(false),
  setPageAsksFirst: (_id: string, on: unknown) => deferred(on),
}));

/**
 * The boot channel, so `App.svelte` can be mounted like any other case.
 *
 * `app_status` answers ready at once: the interesting residue is the three
 * subscriptions the shell installs around it, not the boot screen.
 */
vi.mock("../ipc/app", () => ({
  appStatus: () =>
    deferred({
      db: { state: "ready", detail: null },
      app_version: "0.0.0-test",
      demo: false,
    }),
  frontendReady: () => deferred(undefined),
  retryDatabase: () => deferred(undefined),
  ping: () => deferred("pong"),
  // The pick per folder (ux26): read once by the Files tree, nothing kept.
  folderRenderPicks: () => deferred([]),
  setFolderRenderPick: () => deferred([]),
  pagesKeptOpen: () => deferred(5),
  setPagesKeptOpen: (count: number) => deferred(count),
  smoothScrolling: () => deferred(true),
  setSmoothScrolling: (on: boolean) => deferred(on),
  installedFonts: () => deferred([{ family: "Menlo", monospace: true, serif: false, narrows: false, x_height: 0.547 }]),
  diffPipelines: () => deferred(true),
  setDiffPipelines: (on: boolean) => deferred(on),
  userRenderers: () => deferred([]),
  rendererDefaults: () => deferred([]),
  setRendererDefaults: (list: unknown[]) => deferred(list),
  namedPipelines: () => deferred([]),
  setNamedPipelines: (list: unknown[]) => deferred(list),
  commandSteps: () => deferred([]),
  setCommandSteps: (list: unknown[]) => deferred(list),
  folderRenderers: () => deferred([]),
  setFolderRenderers: (list: unknown[]) => deferred(list),
  folderRender: () => new Promise(() => {}),
  // *Try it on* (#2562): nothing is pressed while these mount, so nothing is read.
  tryBytes: () => deferred(new Uint8Array()),
  tryPiped: () => deferred({ outcome: "done", name: "a", output: { kind: "text", text: "" } }),
  tryFolderRender: () => new Promise(() => {}),
  pickPath: () => deferred(null),
  TRY_ENTITY: "~try",
  TRY_LANE: "try",
  folderRenderStop: () => deferred(undefined),
  folderRenderLeave: () => deferred(undefined),
  folderRenderOutput: () => deferred(new Uint8Array()),
  folderRenderFrame: () => deferred(""),
  folderRenderMarks: () => deferred([]),
  folderRenderTree: () => deferred({ dir: "/s/knobas-rendered/x/f.site.0123abcd", files: [{ path: "README.md", size: 1 }], bytes: 1, left_out: [], left_out_total: 0 }),
  folderRenderFile: () => new Promise(() => {}),
  folderRenderFileBytes: () => deferred(new Uint8Array()),
  folderRenderArchiveOpen: () => new Promise(() => {}),
  folderRenderOpen: () => deferred([]),
  folderRenderStore: () =>
    deferred({ dir: "/s/knobas-rendered", set: null, default_dir: "/s", place: "clones", folders: 0, bytes: 0, cap_bytes: 4 * 1024 ** 3 }),
  setFolderRenderStore: () => new Promise(() => {}),
  clearFolderRenderStore: () => new Promise(() => {}),
  sourceLinkHandoff: (source: string) => deferred({ source, enabled: false, scope: "known_items" }),
  setSourceLinkHandoff: (source: string, enabled: boolean, scope: string) => deferred({ source, enabled, scope }),
  firefoxHostStatus: () =>
    deferred({
      installed: false,
      supported: true,
      host_name: "dev.knobas.desktop",
      extension_id: "link-handoff@knobas.dev",
      manifest_path: "/tmp/dev.knobas.desktop.json",
      executable_path: null,
      matches_current: false,
    }),
  installFirefoxHost: () =>
    deferred({
      installed: true,
      supported: true,
      host_name: "dev.knobas.desktop",
      extension_id: "link-handoff@knobas.dev",
      manifest_path: "/tmp/dev.knobas.desktop.json",
      executable_path: "/tmp/knobas",
      matches_current: true,
    }),
  uninstallFirefoxHost: () =>
    deferred({
      installed: false,
      supported: true,
      host_name: "dev.knobas.desktop",
      extension_id: "link-handoff@knobas.dev",
      manifest_path: "/tmp/dev.knobas.desktop.json",
      executable_path: null,
      matches_current: false,
    }),
  recordBrowserBypass: () => deferred(true),
}));

/**
 * The settings view's backup IPC, deferred like the sources view's, so the
 * section is mounted and unmounted with `backup_status` still in flight —
 * the state a component is in when this harness counts its residue.
 *
 * What is checked here is listeners and timers, nothing else. The section is
 * walked because this file's rule is that every component with an `$effect`
 * is, not because it is suspected of leaking one.
 */
// The API explorer's commands (ux31): every read answers late, nothing is sent.
vi.mock("../ipc/api", () => ({
  apiServers: () => deferred({ servers: [], last: {} }),
  apiSetServers: () => deferred(undefined),
  apiSent: () => deferred([]),
  apiHeld: () => deferred([]),
  apiSend: () => deferred({ kind: "failed", id: 0, stage: "stopped", words: "" }),
  apiCancel: () => deferred(undefined),
  apiAnswerBody: () => deferred(new Uint8Array()),
  apiSaveAnswer: () => deferred(""),
  apiAnswerPiped: () => deferred({ outcome: "done", name: "answer-200.json", output: { kind: "text", text: "{}" } }),
  apiAnswerPipedSave: () => deferred(""),
  jsonQueryOpen: () => deferred(1),
  imageFetch: () => deferred({ url: "", mime: "image/png", size: 0, base64: "" }),
  imageHosts: () => deferred({ hosts: [] }),
  xmlCheck: () => deferred({ on: true }),
  xsdLocations: () => deferred({ pointed: [] }),
  setImageHosts: () => deferred({ hosts: [] }),
  apiHoldSecret: () => deferred(undefined),
  apiForgetHeld: () => deferred(undefined),
  apiClientsFound: () => deferred({ bruno: false }),
  apiOpenIn: () => deferred({ argv: [], folder: "", wrote: false, left_out: [] }),
  apiScratchSize: () => deferred(0),
  apiScratchClear: () => deferred(0),
}));

vi.mock("../ipc/backup", () => ({
  backupStatus: () =>
    deferred({
      schedule: { enabled: true, hour: 3, minute: 0, keep: 7 },
      directory: "/tmp/knobas-backups",
      last: null,
      next_due_at: null,
      archives: [],
    }),
  backupNow: () => deferred({ taken_at: "2026-08-29T01:00:00Z", file: "knobas-x.knobas", bytes: 1 }),
  setBackupSchedule: () => deferred(undefined),
  // The section reads these on mount to seed the share dialog; a mock that
  // replaces the module has to carry them or the component throws.
  // Copied and not imported, and it could not be imported: this factory
  // *replaces* `../ipc/backup`, so a `shareDefaults` read from there inside it
  // would be this object. `BackupSection.test.svelte.ts` carries the same copy
  // and the same reason; what keeps all of them honest is the Rust-side pin
  // `commands::backup::tests::the_share_parts_serialise_the_keys_the_mirror_declares`,
  // which reads the real `ShareParts` against the real mirror.
  shareDefaults: {
    links: true,
    assets: true,
    contexts: true,
    notes: false,
    time: false,
    sources: true,
    smart_lists: true,
  },
  shareExport: () =>
    deferred({ taken_at: "2026-08-29T01:00:00Z", file: "knobas-share-x.knobas", bytes: 1 }),
  restoreBackup: () => deferred(undefined),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: (payload: { payload: unknown }) => void) => {
    // Modelled as a real `window` listener so that failing to unsubscribe is
    // the same failure as failing to remove a listener. See the module docs.
    const relay = (raised: Event) => handler({ payload: (raised as CustomEvent).detail });
    window.addEventListener(`tauri:${event}`, relay);
    return deferred(() => window.removeEventListener(`tauri:${event}`, relay));
  },
}));

const { trackResidue } = await import("./residue");
const { createTestNav } = await import("../assets/test-nav.svelte");

const App = (await import("../../App.svelte")).default;
const TfShell = (await import("../tf/TfShell.svelte")).default;
const TicketsPage = (await import("../tf/tickets/TicketsPage.svelte")).default;
const TfMenuFixture = (await import("../tf/TfMenu.fixture.svelte")).default;
const TfContextMenu = (await import("../tf/context/TfContextMenu.svelte")).default;
const { realMenuPorts } = await import("../tf/context/ports");
const TfZoomLevel = (await import("../tf/TfZoomLevel.svelte")).default;
const TfSite = (await import("../tf/site/TfSite.svelte")).default;
const TfSiteBar = (await import("../tf/site/TfSiteBar.svelte")).default;
const TfSiteVeil = (await import("../tf/site/TfSiteVeil.svelte")).default;
const { createSiteStore } = await import("../tf/site/site.svelte");
const SITE_STATUS = {
  source: "wiki",
  phase: "live",
  url: "https://wiki.example/x",
  title: "x",
  own: true,
  loading: false,
  can_back: true,
  can_forward: false,
  shown: false,
  keyboard: "site",
  asks_origin: null,
  failure: null,
  esc_again_ms: 500,
  fill: false,
} as const;
const siteResidueStore = createSiteStore();
const TfAck = (await import("../tf/TfAck.svelte")).default;
const TfThemeKeep = (await import("../tf/TfThemeKeep.svelte")).default;
const { createThemes: createWindowThemes } = await import("../tf/themes.svelte");
const { acknowledge } = await import("./ack.svelte");
const { createZoom } = await import("../tf/zoom.svelte");
/** A zoom of its own whose frames and layouts land at once: what is counted is the plate's, not the webview's. */
const plateZoom = createZoom({ storage: () => null, apply: () => {}, frame: (draw) => draw(), settled: (done) => done() });
const TfRailBar = (await import("../tf/TfRailBar.svelte")).default;
const TfSideEdgeFixture = (await import("../tf/TfSideEdge.fixture.svelte")).default;
const ViewMenu = (await import("../tf/tickets/ViewMenu.svelte")).default;
const StatusMenu = (await import("../tf/tickets/StatusMenu.svelte")).default;
const TfPeoplePick = (await import("../tf/job/TfPeoplePick.svelte")).default;
const TfLabelsPick = (await import("../tf/job/TfLabelsPick.svelte")).default;
const ValuePicker = (await import("../tf/tickets/ValuePicker.svelte")).default;
const TfXsdPoint = (await import("../tf/render/xsd/TfXsdPoint.svelte")).default;
const TfFactControl = (await import("../tf/job/TfFactControl.svelte")).default;
const TfDocMore = (await import("../tf/docs/TfDocMore.svelte")).default;
const TfFileMore = (await import("../tf/repo/TfFileMore.svelte")).default;
const ViewEditor = (await import("../tf/tickets/ViewEditor.svelte")).default;
const { draftNew } = await import("../tf/tickets/views");
const { createBadges } = await import("../tf/badges.svelte");
const TfJob = (await import("../tf/job/TfJob.svelte")).default;
const TfBuilds = (await import("../tf/builds/TfBuilds.svelte")).default;
const TfPipeline = (await import("../tf/builds/TfPipeline.svelte")).default;
const TfRun = (await import("../tf/builds/TfRun.svelte")).default;
const TfRunChain = (await import("../tf/builds/TfRunChain.svelte")).default;
const TfRunTicket = (await import("../tf/builds/TfRunTicket.svelte")).default;
const TfCreateTicket = (await import("../tf/TfCreateTicket.svelte")).default;
const { echoWrite } = await import("../tf/queued.svelte");
const TfRunLog = (await import("../tf/builds/TfRunLog.svelte")).default;
const TfRunTests = (await import("../tf/builds/TfRunTests.svelte")).default;
const TfRecent = (await import("../tf/builds/TfRecent.svelte")).default;
const TfRunDialog = (await import("../tf/oneoff/TfRunDialog.svelte")).default;
const TfRunLines = (await import("../tf/oneoff/TfRunLines.svelte")).default;
const TfRunChip = (await import("../tf/oneoff/TfRunChip.svelte")).default;
const TfRunHost = (await import("../tf/oneoff/TfRunHost.svelte")).default;
const TfRunMenu = (await import("../tf/oneoff/TfRunMenu.svelte")).default;
const TfRunResult = (await import("../tf/oneoff/TfRunResult.svelte")).default;
const TfRunFiles = (await import("../tf/oneoff/TfRunFiles.svelte")).default;
const { OneOffs } = await import("../render/oneoff.svelte");
const TfRunArtifacts = (await import("../tf/builds/TfRunArtifacts.svelte")).default;
const TfOpenIn = (await import("../tf/openin/TfOpenIn.svelte")).default;
const TfMadeOpenIn = (await import("../tf/openin/TfMadeOpenIn.svelte")).default;
const TfCloneSign = (await import("../tf/repo/TfCloneSign.svelte")).default;
const TfChainSign = (await import("../tf/builds/TfChainSign.svelte")).default;
const TfAppPage = (await import("../tf/openin/TfAppPage.svelte")).default;
const TfOpenObject = (await import("../tf/openin/TfOpenObject.svelte")).default;
const TfRepoLocal = (await import("../tf/repo/TfRepoLocal.svelte")).default;
const TfCommandOutput = (await import("../tf/render/TfCommandOutput.svelte")).default;
const TfFolderRender = (await import("../tf/render/TfFolderRender.svelte")).default;
const TfFolderRendererPage = (await import("../tf/settings/TfFolderRendererPage.svelte")).default;
const TfCommandsSection = (await import("../tf/settings/TfCommandsSection.svelte")).default;
const TfCommandPage = (await import("../tf/settings/TfCommandPage.svelte")).default;
const TfFolderRenderersTable = (await import("../tf/settings/TfFolderRenderersTable.svelte")).default;
const { createFolderRenderers } = await import("../render/folders.svelte");
const TfDocEmbed = (await import("../tf/docs/TfDocEmbed.svelte")).default;
const TfPdf = (await import("../tf/render/TfPdf.svelte")).default;
const TfOpenApi = (await import("../tf/render/TfOpenApi.svelte")).default;
const TfOasAnswer = (await import("../tf/render/TfOasAnswer.svelte")).default;
const TfOasBody = (await import("../tf/render/TfOasBody.svelte")).default;
const TfLines = (await import("../tf/code/TfLines.svelte")).default;
const TfDocView = (await import("../tf/render/doc/TfDocView.svelte")).default;
const TfDocRail = (await import("../tf/render/doc/TfDocRail.svelte")).default;
const TfXsd = (await import("../tf/render/xsd/TfXsd.svelte")).default;
const TfXsdPage = (await import("../tf/render/xsd/TfXsdPage.svelte")).default;
const TfXsdRail = (await import("../tf/render/xsd/TfXsdRail.svelte")).default;
const TfXsdExample = (await import("../tf/render/xsd/TfXsdExample.svelte")).default;
const TfXsdDiff = (await import("../tf/render/xsd/TfXsdDiff.svelte")).default;
const TfDocDiff = (await import("../tf/render/doc/TfDocDiff.svelte")).default;
const TfXsdInline = (await import("../tf/render/xsd/TfXsdInline.svelte")).default;
const { XS: XS_NS } = await import("../render/xsd-xml");
const { XsdState } = await import("../tf/render/xsd/xsd.svelte");
const { XsdPort } = await import("../render/xsd-port");
const TfDocResults = (await import("../tf/render/doc/TfDocResults.svelte")).default;
const TfValueViewer = (await import("../tf/render/TfValueViewer.svelte")).default;
const { DocState } = await import("../tf/render/doc/doc.svelte");
const { DocSession } = await import("../render/doc-port");
const TfOasInline = (await import("../tf/render/TfOasInline.svelte")).default;
const TfOasDiff = (await import("../tf/render/TfOasDiff.svelte")).default;
const TfOasMedia = (await import("../tf/render/TfOasMedia.svelte")).default;
const TfOasShape = (await import("../tf/render/TfOasShape.svelte")).default;
const TfOasSchemaPage = (await import("../tf/render/TfOasSchemaPage.svelte")).default;
const TfOasRequest = (await import("../tf/render/TfOasRequest.svelte")).default;
const TfOasRail = (await import("../tf/render/TfOasRail.svelte")).default;
const TfApiServersSection = (await import("../tf/settings/TfApiServersSection.svelte")).default;
const { OasState } = await import("../tf/render/oas.svelte");
const { SpecSession } = await import("../render/openapi-port");
const TfJar = (await import("../tf/render/TfJar.svelte")).default;
const TfJarCode = (await import("../tf/render/TfJarCode.svelte")).default;
const TfDecompilerSetting = (await import("../tf/settings/TfDecompilerSetting.svelte")).default;
const TfPdfDiff = (await import("../tf/render/TfPdfDiff.svelte")).default;
const TfJarDiff = (await import("../tf/diff/TfJarDiff.svelte")).default;
const TfBytesImage = (await import("../tf/render/TfBytesImage.svelte")).default;
const TfHtmlPage = (await import("../tf/render/TfHtmlPage.svelte")).default;
const TfMadeBar = (await import("../tf/render/TfMadeBar.svelte")).default;
const TfMadeList = (await import("../tf/render/TfMadeList.svelte")).default;
const TfDiffFolder = (await import("../tf/diff/TfDiffFolder.svelte")).default;
const { FolderCompare } = await import("../render/folder-compare.svelte");
const { fakeCompareBackend } = await import("../render/folder-compare.test-support");
const TfRendererSwitch = (await import("../tf/render/TfRendererSwitch.svelte")).default;
const TfPrPicker = (await import("../tf/pr/TfPrPicker.svelte")).default;
const TfFilePipeline = (await import("../tf/render/TfFilePipeline.svelte")).default;
const TfTryDraw = (await import("../tf/render/TfTryDraw.svelte")).default;
const TfPipelinesSettings = (await import("../tf/settings/TfPipelinesSettings.svelte")).default;
const { createNamedPipelines, createCommandSteps } = await import("../render/pipelines.svelte");
const { createRendererDefaults } = await import("../render/defaults.svelte");
const TfCheckoutsSection = (await import("../tf/settings/TfCheckoutsSection.svelte")).default;
const TfCloneAll = (await import("../tf/openin/TfCloneAll.svelte")).default;
const { createCloneAll } = await import("../tf/openin/clone-all.svelte");
const { createApps } = await import("../tf/openin/apps.svelte");
const { createClones } = await import("../tf/openin/clones.svelte");

/** An *Open in…* list whose reads land when the test says (#844). */
function residueApps() {
  return createApps({
    checkoutSettings: () =>
      deferred({
        clones_root: "/src",
        git: { status: "found" as const, path: "/usr/bin/git" },
        default_application: "vscode",
        applications: [{ id: "vscode", name: "VS Code", command: "code {path}", file_command: null }],
      }),
    setCheckoutApplications: () => deferred({} as never),
    openCheckout: () => deferred([]),
  });
}

const CLONED = {
  repo_entity_id: "mock:tidewater/payout-service",
  repo_url: null,
  path: "/src/payout-service",
  found_by: "scan" as const,
  clones_root: "/src",
  clone_command: null,
  tree: null,
};
const TfConnections = (await import("../tf/job/TfConnections.svelte")).default;
const TfStartWork = (await import("../tf/job/TfStartWork.svelte")).default;
const TfJobCard = (await import("../tf/job/TfJobCard.svelte")).default;
const TfConversation = (await import("../tf/job/TfConversation.svelte")).default;
const TfInbox = (await import("../tf/inbox/TfInbox.svelte")).default;
const TfCode = (await import("../tf/code/TfCode.svelte")).default;
const TfRepo = (await import("../tf/repo/TfRepo.svelte")).default;
const TfPr = (await import("../tf/pr/TfPr.svelte")).default;
const TfPrCreating = (await import("../tf/pr/TfPrCreating.svelte")).default;
const TfPrFiles = (await import("../tf/pr/TfPrFiles.svelte")).default;
const TfDiffView = (await import("../tf/diff/TfDiffView.svelte")).default;
const TfFindBar = (await import("../tf/TfFindBar.svelte")).default;
const TfDiffRendered = (await import("../tf/diff/TfDiffRendered.svelte")).default;
const TfItem = (await import("../tf/item/TfItem.svelte")).default;
const TfAdapterPage = (await import("../tf/adapter-page/TfAdapterPage.svelte")).default;
const TfLive = (await import("../tf/adapter-page/TfLive.svelte")).default;
const { PageWatch } = await import("../tf/adapter-page/watch.svelte");
const TfBlockTable = (await import("../tf/blocks/TfBlockTable.svelte")).default;
const TfBlockFilters = (await import("../tf/blocks/TfBlockFilters.svelte")).default;
const { holdPages } = await import("../tf/adapter-page/pages.svelte");
const TfDetailRefresh = (await import("../tf/TfDetailRefresh.svelte")).default;
const { createDetailRefresh } = await import("../tf/refresh.svelte");
const { refreshProbe } = await import("../tf/refresh.fixture");
const TfSyncNow = (await import("../tf/TfSyncNow.svelte")).default;
const { createRoleSyncs } = await import("../tf/role-sync.svelte");
const { sourceRoles } = await import("../tf/roles.svelte");
const TfCodeRow = (await import("../tf/code-row/TfCodeRow.svelte")).default;
const TfDiffPage = (await import("../tf/diff/TfDiffPage.svelte")).default;
const TfNote = (await import("../tf/note/TfNote.svelte")).default;
const { createPendingComments } = await import("../detail/view/pending-comments.svelte");
const TfMonitors = (await import("../tf/monitors/TfMonitors.svelte")).default;
const TfSets = (await import("../tf/sets/TfSets.svelte")).default;
const TfSetEditor = (await import("../tf/sets/TfSetEditor.svelte")).default;
const TfSetPicker = (await import("../tf/sets/TfSetPicker.svelte")).default;
const TfSetPattern = (await import("../tf/sets/TfSetPattern.svelte")).default;
const TfApplySet = (await import("../tf/job/TfApplySet.svelte")).default;
const TfSaveSet = (await import("../tf/job/TfSaveSet.svelte")).default;
const TfAttachmentPreview = (await import("../tf/job/TfAttachmentPreview.svelte")).default;
const TfFileViewer = (await import("../tf/render/TfFileViewer.svelte")).default;
const { createAttachmentPreviews } = await import("../tf/job/attachment-previews.svelte");
const { createLayers } = await import("../tf/layers.svelte");
const TfSettings = (await import("../tf/settings/TfSettings.svelte")).default;
const TfNotesSection = (await import("../tf/settings/TfNotesSection.svelte")).default;
const TfSourcePage = (await import("../tf/settings/TfSourcePage.svelte")).default;
const WriteQueuePanel = (await import("./WriteQueue.svelte")).default;
const TfBoardsAndFilters = (await import("../tf/settings/TfBoardsAndFilters.svelte")).default;
const TfAddSource = (await import("../tf/settings/TfAddSource.svelte")).default;
const TfSecretPromptHost = (await import("../tf/settings/TfSecretPromptHost.svelte")).default;
const TfInstalledAdapters = (await import("../tf/settings/TfInstalledAdapters.svelte")).default;
const { listen: mockedListen } = await import("@tauri-apps/api/event");
const TimerPicker = (await import("./TimerPicker.svelte")).default;
const Launcher = (await import("../launcher/Launcher.svelte")).default;
const QueryBox = (await import("../launcher/QueryBox.svelte")).default;
const Results = (await import("../launcher/Results.svelte")).default;
const LinkDialog = (await import("../detail/LinkDialog.svelte")).default;
const TfLinkTo = (await import("../tf/job/TfLinkTo.svelte")).default;
const TfBlockDialog = (await import("../tf/time/TfBlockDialog.svelte")).default;
const TfDay = (await import("../tf/time/TfDay.svelte")).default;
const TfWeek = (await import("../tf/time/TfWeek.svelte")).default;
const TfStandup = (await import("../tf/time/TfStandup.svelte")).default;
const TfDocs = (await import("../tf/docs/TfDocs.svelte")).default;
const TfDocTree = (await import("../tf/docs/TfDocTree.svelte")).default;
const TfDocsSpace = (await import("../tf/docs/TfDocsSpace.svelte")).default;
const TfDocBody = (await import("../tf/docs/TfDocBody.svelte")).default;
const TfDocBlocks = (await import("../tf/docs/TfDocBlocks.svelte")).default;
const TfNewPage = (await import("../tf/docs/TfNewPage.svelte")).default;
const PublishTargetPicker = (await import("../standup/PublishTargetPicker.svelte")).default;
const AssetsView = (await import("../assets/AssetsView.svelte")).default;
const TfAssetTree = (await import("../tf/asset-tree/TfAssetTree.svelte")).default;
const MoveDialog = (await import("../assets/MoveDialog.svelte")).default;
const LinkAssetDialog = (await import("../assets/LinkAssetDialog.svelte")).default;
const RouteDialog = (await import("../assets/RouteDialog.svelte")).default;
const ImportDialog = (await import("../assets/ImportDialog.svelte")).default;
const TfPasswords = (await import("../tf/passwords/TfPasswords.svelte")).default;
const TfPwCode = (await import("../tf/passwords/TfPwCode.svelte")).default;
const TfPwComb = (await import("../tf/passwords/TfPwComb.svelte")).default;
const TfPwWrite = (await import("../tf/passwords/TfPwWrite.svelte")).default;
const TfPwFile = (await import("../tf/passwords/TfPwFile.svelte")).default;
const { model: passwordModel } = await import("../tf/passwords/model");
const TfPasswordsSection = (await import("../tf/settings/TfPasswordsSection.svelte")).default;
const TfLinkHandoffSection = (await import("../tf/settings/TfLinkHandoffSection.svelte")).default;
const TfKeepsSection = (await import("../tf/settings/TfKeepsSection.svelte")).default;
const TfKeepDialog = (await import("../tf/adapter-page/TfKeepDialog.svelte")).default;

/** The Passwords page's reads (ADR-0056), answering late: one source, one folder, one entry with a code. */
function passwordPorts() {
  const offers = { one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: false, access_requests: false, marks_protected_fields: false, writes: [], otp_formats: [] };
  return {
    held: () =>
      deferred({
        sources: [{ id: "pw", name: "Team passwords", account: "mara", by_hand: true, synced_at: "2026-11-22T10:22:00Z", down_at: null, never_synced: false, offers, skipped_root: null, adapter_name: "Pleasant Password Server", web: { entry: true, folder: true } }],
        folders: [{ id: "pw:f1", source: 0, parent: null, name: "Payments", comment_read: false, can_add: true }],
        entries: [["pw:e1", 0, "pw:f1", "payout db", "payout_svc", null, null, 1, null, []]],
        recent: [],
      } as never),
    entry: () =>
      deferred({
        id: "pw:e1", source: "pw", title: "payout db", username: "payout_svc", address: null, folder: "pw:f1", notes: null, fields: [],
        otp: { format: "keepass", digits: 6, period: 30, algorithm: "SHA1" }, expires: null, changed: null, changed_by: null,
        comment: { read: false, modify: false }, approval: { state: "none" }, attachments: { state: "none" }, can_read: true, can_modify: true,
      } as never),
    show: () => deferred({ kind: "not_offered" } as never),
    write: () => deferred({ kind: "unreachable", message: "" } as never),
    copySecret: async () => {},
    attachment: () => deferred({ kind: "not_offered" } as never),
    saveAttachment: async () => "",
    webLink: () => deferred(null as never),
    openWeb: () => {},
    copy: () => deferred({ kind: "not_offered" } as never),
    hide: () => deferred(undefined),
    code: () => deferred({ kind: "code", code: "123456", digits: 6, period: 30, left_ms: 20_000 } as never),
    copyCode: () => deferred({ kind: "not_offered" } as never),
    copyPlain: () => deferred(undefined),
    openExternal: () => deferred(undefined),
  };
}
const { createInbox } = await import("../inbox/inbox.svelte");

/** The estate's browse, answering with nothing: this file tests teardowns. */
const EMPTY_SEARCH = {
  interpreted: {
    text: "",
    prefix: null,
    filters: { sources: [], kinds: ["asset"], updated_within_days: null, mine: false, authors: [] },
    unknown_tokens: [],
    left_out_tokens: [],
  },
  groups: [],
  total: 0,
  took_ms: 1,
  coverage: [],
};

/**
 * The launcher's IPC, injected.
 *
 * Its two commands are stream E's and are not in the `../ipc/entity` mock
 * above; the component takes a `ports` prop for exactly this. Both answer
 * through `deferred`, so `land()` decides when — a mock resolving on a timer
 * would be indistinguishable from the leak this file looks for.
 */
const LAUNCHER_PORTS = {
  search: () =>
    deferred({
      interpreted: {
        text: "sepa",
        prefix: null,
        filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] },
        unknown_tokens: [],
        left_out_tokens: [],
      },
      groups: [],
      total: 0,
      took_ms: 1,
      coverage: [],
    }),
  launcherHome: () =>
    deferred({ recent: [], favourites: [], sources: [], pending_writes: 0, notes_shown: true }),
};

/** Settings' commands (#830), every one answering through `deferred`. */
function settingsPorts() {
  return {
    listSources: () => deferred([]),
    listAdapters: () => deferred([]),
    syncStatus: () => deferred([]),
    listSyncRuns: () => deferred([]),
    updateSource: () => new Promise<never>(() => {}),
    backfillSource: () => deferred(1),
    acceptTombstones: () => deferred(1),
    deleteSource: () => deferred(undefined),
    setSourceSecret: () => new Promise<never>(() => {}),
    testSource: () => new Promise<never>(() => {}),
    syncNow: () => deferred(1),
    watchSync: () => deferred(null),
    syncAll: () => deferred([]),
    addSource: () => new Promise<never>(() => {}),
    previewInstallAdapter: () => new Promise<never>(() => {}),
    installAdapter: () => new Promise<never>(() => {}),
    listInstalledAdapters: () => deferred([]),
    checkAdapterUpdates: () => deferred([]),
    previewUpdateAdapter: () => new Promise<never>(() => {}),
    updateAdapter: () => new Promise<never>(() => {}),
    switchAdapterPermission: () => new Promise<never>(() => {}),
    uninstallAdapter: () => new Promise<never>(() => {}),
    installedPages: () => deferred([]),
    setPageHidden: () => new Promise<never>(() => {}),
    countedOnNav: () => deferred(true),
    setCountedOnNav: () => new Promise<never>(() => {}),
    listen: (event: string, handler: (event: { payload: unknown }) => void) => mockedListen(event, handler),
    ticketViews: () => deferred([]),
    hideSavedView: () => deferred(undefined),
    appStatus: () => deferred({ secrets_in_memory: false }),
    runEmbeddedHtml: () => deferred(true),
    setRunEmbeddedHtml: () => deferred(true),
  };
}

/** The other Settings sections' commands (#831), every read late. */
function sectionPorts() {
  return {
    pagesKeptOpen: () => deferred(5),
    setPagesKeptOpen: (count: number) => deferred(count),
    smoothScrolling: () => deferred(true),
    setSmoothScrolling: (on: boolean) => deferred(on),
    passiveAttribution: () => deferred(true),
    setPassiveAttribution: (on: boolean) => deferred(on),
    notify: () => deferred(undefined),
    standupPublishTarget: () => deferred({ source_id: "mock", parent: "mock:PAY-231" }),
    setStandupPublishTarget: (target: { source_id: string; parent: string }) => deferred(target),
    getEntity: () => deferred(DETAIL),
    search: () => new Promise<never>(() => {}),
    listSources: () => deferred([]),
    listAdapters: () => deferred([]),
    monitoringSettings: () => deferred({ sample_retention_days: 30, response_time_warn_ms: 2000 }),
    docsOutline: () => deferred({ spaces: [{ source_id: "confluence", source_name: "Confluence", key: "ENG", name: "Engineering", pages: [] }], last_read: null, for_you: [] }),
    searchSettings: () =>
      deferred({
        everything: { ticket_text: true, pr_text: true, page_text: true, build_logs: true, file_names: true, file_text: true },
        tickets: 3,
        pull_requests: 2,
        pages: 1,
        pipelines: 1,
        files: 4,
        text_files: 3,
        kept_mb: 2048,
        text_bytes: 1024,
        repositories_read: 1,
        repositories: 2,
        left_out: {},
      }),
    setMonitoringSettings: (settings: { sample_retention_days: number; response_time_warn_ms: number }) => deferred(settings),
    backupStatus: () =>
      deferred({
        schedule: { enabled: true, hour: 2, minute: 0, keep: 14 },
        directory: "/backups",
        last: null,
        next_due_at: null,
        archives: [],
      }),
    backupNow: () => new Promise<never>(() => {}),
    setBackupSchedule: () => new Promise<never>(() => {}),
    shareExport: () => new Promise<never>(() => {}),
    restoreBackup: () => new Promise<never>(() => {}),
    smartLists: () => deferred([]),
    favourites: () => deferred([]),
    keys: () => deferred({ lists: [], actions: [] }),
    ticketViews: () => deferred([]),
    linkSets: () => deferred([]),
    stateColours: () => deferred([]),
    setToneOverride: () => deferred([]),
    clearToneOverrides: () => deferred([]),
    appStatus: () => deferred({ app_version: "1.6.0" }),
    dbStats: () =>
      deferred({ db_bytes: 1, entity_count: 0, item_count: 0, per_source: [], oldest_synced_at: null, newest_synced_at: null }),
    reindexFts: () => deferred(undefined),
    openLogs: () => deferred(undefined),
    openBackupFolder: () => deferred(undefined),
  };
}

/** Settings opened on one of #831's sections, every read late. */
function sectionCase(name: string, section: string | string[], exercise?: (target: HTMLElement) => void): Case {
  return {
    name,
    source: `lib/tf/settings/${name}.svelte`,
    open: (target) => ({
      app: mount(TfSettings, {
        target,
        props: {
          rest: Array.isArray(section) ? section : [section],
          job: null,
          ready: true,
          ports: settingsPorts(),
          sectionPorts: sectionPorts(),
          notifications: {
            kinds: [],
            loaded: false,
            permission: null,
            error: null,
            busy: false,
            reseed: () => deferred(undefined),
            choose: () => deferred(undefined),
          },
          layers: createLayers(),
        },
      }),
    }),
    ...(exercise ? { exercise } : {}),
  };
}

/** Settings › Appearance › Code colours with a copy of the theme drawn now in the editor (ADR-0051). */
function ownThemeShown(target: HTMLElement): void {
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Duplicate and edit")?.click();
  flushSync();
}

function sourcePageProps() {
  return {
    source: {
      id: "jira",
      adapter_kind: "jira",
      display_name: "Jira",
      base_url: "https://jira.tidewater.example",
      enabled: true,
      sync_interval_secs: 300,
      sync_by_hand: false,
      config: {},
      health: { source_id: "jira", state: "ok" as const, checked_at: null, detail: null, secret_expires_at: null },
      last_run: null,
      next_run_at: null,
      item_count: 0,
      auth_kind: "UserPassword" as const,
      kinds: [],
      roles: [],
      role_misses: [],
    },
    adapter: null,
    health: null,
    status: null,
    finished: 0,
    now: new Date(),
    ports: settingsPorts(),
    layers: createLayers(),
    onhealth: () => {},
    onchanged: () => {},
    onstarted: () => {},
    onstopped: () => {},
    onremoved: () => {},
  };
}

/** A lifecycle that is up, so the components that gate on it actually read. */
function readyLifecycle() {
  return {
    db: { state: "ready" as const },
    status: {
      db: { state: "ready" as const },
      demo: true,
      source_count: 1,
      app_version: "0.1.0",
    },
    ready: true,
    error: null,
    start: async () => {},
    stop: () => {},
    retry: async () => {},
  };
}

/** A keystroke into the input `selector` names, so a debounce is armed. */
function typeInto(target: HTMLElement, selector: string): void {
  const input = target.querySelector<HTMLInputElement>(selector);
  if (!input) throw new Error(`no input matches ${selector}`);
  input.value = "sep";
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

/**
 * One component under test.
 *
 * `source` is the file it lives in, and it is what the coverage guard at the
 * bottom matches against — so a new component with an effect or a `Session`
 * fails this suite until somebody puts it here on purpose.
 */
interface Case {
  name: string;
  source: string;
  open(target: HTMLElement): { app: Record<string, unknown> };
  /** Drive it into the state where it has actually installed something. */
  exercise?(target: HTMLElement): void;
}

/** Link sets' ports (#866), every read answering late. */
function setPorts() {
  const set = {
    id: "payout-stack",
    name: "Payout stack",
    description: "",
    members: [],
    patterns: [],
    rules: [{ kind: "epic" as const, value: "jira:PAY-200", title: null }],
    tickets: 0,
    mine: 0,
    shows_on: [],
  };
  return {
    linkSets: () => deferred([set]),
    linkSetHints: () => deferred([]),
    assetTypeNames: () => deferred({}),
    monitors: () => deferred([]),
    linkSet: () => deferred(set),
    saveLinkSet: () => deferred(set),
    deleteLinkSet: () => deferred(undefined),
    previewLinkSetRule: () => deferred([]),
    previewLinkSetPattern: () => deferred({ count: 0, matches: [], projects: [], refusal: null }),
    parentLinks: () => deferred(true),
    setParentLinks: () => deferred(true),
    candidates: () => deferred([]),
    ruleChoices: () => deferred({ tickets: [], parents: [], projects: [] }),
  };
}

const CASES: Case[] = [
  {
    /**
     * The root, and the reason this scan reaches outside `lib/`.
     *
     * `App.svelte` installs the longest-lived subscriptions in the window —
     * the `source:health` listener, the inbox, the timer and the capture
     * window's channel — and it was the one component the walk below could
     * not see, because it is the only one that does not live in `lib/`.
     */
    name: "App",
    source: "App.svelte",
    open: (target) => ({ app: mount(App, { target, props: {} }) }),
  },
  {
    /** The one menu: its outside-click, address, scroll and resize listeners live while it is open. */
    name: "TfMenu",
    source: "lib/tf/TfMenu.svelte",
    open: (target) => ({ app: mount(TfMenuFixture, { target, props: { layers: createLayers() } }) }),
    exercise: (target) => target.querySelector<HTMLButtonElement>(".face")?.click(),
  },
  {
    /** The right-click menu: its window listeners, and while it is open its menu's and its submenu's. */
    name: "TfContextMenu",
    source: "lib/tf/context/TfContextMenu.svelte",
    open: (target) => {
      target.innerHTML = '<a class="ctx-t" href="#/ticket/jira%3APAY-1">PAY-1</a>';
      return {
        app: mount(TfContextMenu, { target, props: { onsearch: () => {}, layers: createLayers(), ports: { ...realMenuPorts, sources: () => Promise.resolve([]), head: () => Promise.reject(new Error("none")) } } }),
      };
    },
    exercise: (target) => target.querySelector(".ctx-t")?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 10 })),
  },
  {
    /** The fold bar: an open fold is a panel on the layer stack (F-619). */
    name: "TfRailBar",
    source: "lib/tf/TfRailBar.svelte",
    open: (target) => ({
      app: mount(TfRailBar, { target, props: { label: "Section", value: "Sources", open: true, controls: "rail", onpress: () => {}, onclose: () => {}, layers: createLayers() } }),
    }),
  },
  {
    /** A sidebar's edge: a drag's pointer and blur listeners on the window, and its cover, live while the pointer is down. */
    name: "TfSideEdge",
    source: "lib/tf/TfSideEdge.svelte",
    open: (target) => ({ app: mount(TfSideEdgeFixture, { target, props: { side: "builds" } }) }),
    exercise: (target) =>
      void target
        .querySelector("[role=separator]")
        ?.dispatchEvent(new MouseEvent("pointerdown", { button: 0, clientX: 300, bubbles: true, cancelable: true })),
  },
  {
    /** A ticket view's ⋯ menu (#812): its outside-click listener lives while it is open. */
    name: "ViewMenu",
    source: "lib/tf/tickets/ViewMenu.svelte",
    open: (target) => ({
      app: mount(ViewMenu, { target, props: { name: "My work", onedit: () => {}, onduplicate: () => {}, ondelete: () => {} } }),
    }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button[aria-haspopup]")?.click(),
  },
  {
    /** A ticket's status menu (ADR-0054): its menu's listeners live while it is open. */
    name: "StatusMenu",
    source: "lib/tf/tickets/StatusMenu.svelte",
    open: (target) => ({
      app: mount(StatusMenu, { target, props: { open: true, opener: null, at: { x: 10, y: 10 }, ticketKey: "PAY-1", status: "To Do", source: "Jira", reach: { statuses: ["In Progress"], standing: "exact" }, onpick: () => {} } }),
    }),
  },
  {
    /** The people picker (ADR-0054): on the layer stack and listening for a press outside while it stands. */
    name: "TfPeoplePick",
    source: "lib/tf/job/TfPeoplePick.svelte",
    open: (target) => ({
      app: mount(TfPeoplePick, {
        target,
        props: { open: true, opener: null, label: "Assignee", current: null, options: [], complete: false, sourceName: "Jira", scope: "PAY", onpick: () => {} },
      }),
    }),
  },
  {
    /** The labels picker (ADR-0054): as the people picker. */
    name: "TfLabelsPick",
    source: "lib/tf/job/TfLabelsPick.svelte",
    open: (target) => ({
      app: mount(TfLabelsPick, { target, props: { open: true, opener: null, label: "Labels", carried: ["sepa"], offered: ["bank"], create: true, ontoggle: () => {} } }),
    }),
  },
  {
    /** The view editor's value search (#2535): its ranked list, held by the app while it stands. */
    name: "ValuePicker",
    source: "lib/tf/tickets/ValuePicker.svelte",
    open: (target) => ({
      app: mount(ValuePicker, {
        target,
        props: {
          options: Array.from({ length: 12 }, (_, n) => [`P${n}`, `Project ${n}`] as [string, string]),
          label: "Project",
          many: "projects",
          isPicked: () => false,
          ontoggle: () => {},
        },
      }),
    }),
  },
  {
    /** *Point to a file…* (#2535): its ranked list, held by the app while it stands. */
    name: "TfXsdPoint",
    source: "lib/tf/render/xsd/TfXsdPoint.svelte",
    open: (target) => ({
      app: mount(TfXsdPoint, {
        target,
        props: { namespace: "urn:a", location: "a.xsd", candidates: [{ repo: "r", repoName: null, path: "a.xsd", declares: "urn:a" }], onpick: () => {}, onclose: () => {} },
      }),
    }),
  },
  {
    /** A fact's control (ADR-0054): asks its field's list when it opens. */
    name: "TfFactControl",
    source: "lib/tf/job/TfFactControl.svelte",
    open: (target) => ({
      app: mount(TfFactControl, { target, props: { edits: null, id: "assignee", name: "Assignee", sourceName: "Jira", children: (() => {}) as never } }),
    }),
  },
  {
    /** The Docs reader's More menu (#2082): its outside-click listener lives while it is open. */
    name: "TfDocMore",
    source: "lib/tf/docs/TfDocMore.svelte",
    open: (target) => ({ app: mount(TfDocMore, { target, props: { oncopy: () => {}, onexport: () => {} } }) }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button[aria-haspopup]")?.click(),
  },
  {
    /** Docs' rail (the instant-open pass, 2026-11-12): a fold drawn open whose pages are not read yet asks for them. */
    name: "TfDocTree",
    source: "lib/tf/docs/TfDocTree.svelte",
    open: (target) => ({
      app: mount(TfDocTree, {
        target,
        props: {
          space: { source_id: "c", source_name: "C", key: "OPS", name: null, page_count: 3, pages: [{ entity_id: "c:1", title: "Home", parent: null, children: 2, ord: 0 }] },
          current: "c:1",
          need: () => {},
        },
      }),
    }),
  },
  {
    /** A space's page drawn before its every page is read: its list's skeleton waits on a timer. */
    name: "TfDocsSpace",
    source: "lib/tf/docs/TfDocsSpace.svelte",
    open: (target) => ({
      app: mount(TfDocsSpace, {
        target,
        props: { space: { source_id: "c", source_name: "C", key: "OPS", name: null, page_count: 3, pages: [] }, whole: false },
      }),
    }),
  },
  {
    /** The file header's More menu (#2311): its outside-click listener lives while it is open. */
    name: "TfFileMore",
    source: "lib/tf/repo/TfFileMore.svelte",
    open: (target) => ({
      app: mount(TfFileMore, { target, props: { edit: "#/e", history: "#/h" } }),
    }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button[aria-haspopup]")?.click(),
  },
  {
    /** The view editor (#814): its preview read waits a moment after each change, on a timer. */
    name: "ViewEditor",
    source: "lib/tf/tickets/ViewEditor.svelte",
    open: (target) => ({
      app: mount(ViewEditor, {
        target,
        props: {
          draft: draftNew(),
          groups: ["Mine"],
          fields: [],
          parents: [],
          board: () =>
            Promise.resolve({
              columns: [{ status: "To Do", cards: [], total: 0 }],
              sources: [],
              lanes: [],
              more_lanes: 0,
            }),
          onsave: () => Promise.resolve(),
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /**
     * The ticket-first shell (#809): its keyboard and address listeners, the
     * status bar's three subscriptions and the badges' two, all behind a
     * ready lifecycle so each of them is actually installed.
     */
    name: "TfShell",
    source: "lib/tf/TfShell.svelte",
    open: (target) => ({
      app: mount(TfShell, {
        target,
        props: {
          lifecycle: readyLifecycle(),
          onsearch: () => {},
          ontimer: undefined,
          // A role page (Tickets, where a blank address lands, 2026-11-20) reads its role's runs from the window's
          // role syncs, which hear `sync:state` for as long as the window lives (`role-sync.svelte.ts`): the window's
          // listener, not the shell's, so a store of the case's own that installs none stands in for it.
          roleSyncs: createRoleSyncs({
            syncRole: () => deferred([]),
            syncNow: () => deferred(0),
            syncStatus: () => deferred([]),
            listen: () => Promise.resolve(() => {}),
          }),
          badges: createBadges({
            readBuilds: () => deferred(undefined),
            builds: () => null,
            monitorsDown: () => deferred(0),
            listen: (event, handler) => mockedListen(event, handler),
          }),
        },
      }),
    }),
  },
  {
    /**
     * Tickets in the ticket-first shell (#810): its `Enter` and the filter
     * bar's `/` on the window, and the board, contexts, suggestions and
     * preview reads behind a ready database, each answering late.
     */
    name: "TicketsPage",
    source: "lib/tf/tickets/TicketsPage.svelte",
    open: (target) => ({
      app: mount(TicketsPage, {
        target,
        props: {
          ready: true,
          timedTicket: null,
          ports: {
            board: () =>
              deferred({
                columns: [
                  {
                    status: "To Do",
                    total: 1,
                    cards: [
                      {
                        entity_id: "mock:PAY-231",
                        source_id: "mock",
                        key: "PAY-231",
                        title: "Retry failed SEPA payouts",
                        status: "To Do",
                        priority: null,
                        issue_type: null,
                        assignee: null,
                        updated_at: null,
                        path: null,
                        parent_title: null,
                        comment_count: null,
                        mine: false, labels: [], signals: [],
                      },
                    ],
                  },
                ],
                sources: [],
                lanes: [],
                more_lanes: 0,
              }),
            detail: () => deferred({ description: null, markup: "text" }),
            contexts: () => deferred([]),
            listEntities: () => deferred({ rows: [], total: 0, tally: null, groups: null }),
            jobReach: () => deferred([]),
            suggestions: () => deferred({ fields: [], parents: [] }),
            views: () => deferred([]),
            saveView: () => new Promise(() => {}),
            deleteView: () => new Promise(() => {}),
            hideView: () => new Promise(() => {}),
            openView: () => new Promise(() => {}),
            translateView: () => new Promise(() => {}),
          },
        },
      }),
    }),
  },
  {
    /**
     * Builds (#848): the filter's `/` on the window, and the pipelines and
     * runs reads answering late.
     */
    name: "TfBuilds",
    source: "lib/tf/builds/TfBuilds.svelte",
    open: (target) => ({
      app: mount(TfBuilds, {
        target,
        props: {
          ready: true,
          head: "builds",
          rest: [],
          job: null,
          ports: {
            pipelines: () =>
              deferred([
                {
                  entity_id: "teamcity:buildType:A",
                  source_id: "teamcity",
                  source_name: "TeamCity",
                  name: "A",
                  group: null,
                  path: [],
                  pinned: false,
                  web_url: null,
                  recent: [],
                  commits: [],
                },
              ]),
            runs: () => deferred([]),
          },
        },
      }),
    }),
  },
  {
    /**
     * The pipeline page (#851): the runs, the settings, the job's branches
     * and the sources' facts all answering late, through the real ports.
     */
    name: "TfPipeline",
    source: "lib/tf/builds/TfPipeline.svelte",
    open: (target) => ({
      app: mount(TfPipeline, {
        target,
        props: {
          pipeline: {
            entity_id: "teamcity:buildType:A",
            source_id: "teamcity",
            source_name: "TeamCity",
            name: "A",
            group: null,
            path: [],
            pinned: false,
            web_url: null,
            recent: [],
          },
          rest: ["teamcity:buildType:A"],
          job: "PAY-231",
          runs: () => deferred([]),
        },
      }),
    }),
  },
  {
    /**
     * The run page (#853): the runs, the run's view, the settings, the job's
     * branches and the sources' facts all answering late, through the real ports.
     */
    name: "TfRun",
    source: "lib/tf/builds/TfRun.svelte",
    open: (target) => ({
      app: mount(TfRun, {
        target,
        props: {
          pipeline: {
            entity_id: "teamcity:buildType:A",
            source_id: "teamcity",
            source_name: "TeamCity",
            name: "A",
            group: null,
            path: [],
            pinned: false,
            web_url: null,
            recent: [],
          },
          rest: ["teamcity:buildType:A", "teamcity:build:1"],
          job: "PAY-231",
          runs: () => deferred([]),
          crumbs: createRawSnippet(() => ({ render: () => "<nav></nav>" })),
        },
      }),
    }),
  },
  {
    /** The run's chain panel (#857): its `run_chain` read answering late, through the real bridge. */
    name: "TfRunChain",
    source: "lib/tf/builds/TfRunChain.svelte",
    open: (target) => ({
      app: mount(TfRunChain, { target, props: { runId: "teamcity:build:1", branch: "main" } }),
    }),
  },
  {
    /**
     * *Create ticket* on a failed run (#1451): its links, owed tickets
     * (#1953) and projects reads answering late, and the sync listen it
     * holds while a ticket filed from the run is queued.
     */
    name: "TfRunTicket",
    source: "lib/tf/builds/TfRunTicket.svelte",
    open: (target) => {
      echoWrite("teamcity:build:1", "ticket", "A failing test fails in A #1");
      return {
        app: mount(TfRunTicket, {
          target,
          props: {
            runId: "teamcity:build:1",
            href: "#/build/teamcity%3AbuildType%3AA/teamcity%3Abuild%3A1",
            draft: { project: null, type: "Task", title: "A failing test fails in A #1", body: "" },
            sources: [],
            ports: {
              projects: () => deferred([]),
              links: () => deferred([]),
              owedTickets: () => deferred([]),
              submitWrite: () => deferred({ id: 1 } as QueuedWrite),
              listen: (event, handler) => mockedListen(event, handler),
              follower: () => ({ follow: () => () => {} }),
              refusedWrites: () => deferred([]),
            },
          },
        }),
      };
    },
  },
  {
    /**
     * The create-ticket dialog (#1451): what its projects' credentials cannot
     * file (#2052) answering late.
     */
    name: "TfCreateTicket",
    source: "lib/tf/TfCreateTicket.svelte",
    open: (target) => ({
      app: mount(TfCreateTicket, {
        target,
        props: {
          draft: { project: "jira:PAY", type: "Task", title: "A failing test", body: "" },
          projects: [{ source_id: "jira", key: "PAY", name: "Payments" } as Project],
          refusedWrites: () => deferred([]),
          onclose: () => {},
          onfile: () => {},
        },
      }),
    }),
  },
  {
    /** The run's Log tab (#854): the log and a download answering late. */
    name: "TfRunLog",
    source: "lib/tf/builds/TfRunLog.svelte",
    open: (target) => ({
      app: mount(TfRunLog, {
        target,
        props: {
          runId: "teamcity:build:1",
          inFlight: false,
          failed: true,
          ports: { log: () => deferred(null), download: () => deferred(null) },
        },
      }),
    }),
  },
  {
    /** Builds' *Recent* (2026-11-25): its page, the job's branches and the sources answering late. */
    name: "TfRecent",
    source: "lib/tf/builds/TfRecent.svelte",
    open: (target) => ({
      app: mount(TfRecent, {
        target,
        props: {
          ready: true,
          job: "PAY-231",
          crumbs: createRawSnippet(() => ({ render: () => "<nav></nav>" })),
          title: "All pipelines",
          ports: {
            recent: () => deferred({ runs: [], pipelines: [], next: null }),
            jobBranches: () => deferred([]),
            sources: () => deferred([]),
            status: () => deferred([]),
            syncNow: () => deferred(1),
            follow: () => deferred(null),
            listen: () => deferred(() => {}),
            focused: () => true,
          },
        },
      }),
    }),
  },
  {
    /** The run's Tests tab (#855): the tests and each history answering late. */
    name: "TfRunTests",
    source: "lib/tf/builds/TfRunTests.svelte",
    open: (target) => ({
      app: mount(TfRunTests, {
        target,
        props: {
          runId: "teamcity:build:1",
          branch: null,
          logHref: "#/",
          ports: {
            tests: () =>
              deferred({
                tests: [{ id: "1", name: "a::b", module: "a", status: "failed" as const, muted: false, new_failure: false, duration_ms: 1, details: null }],
                truncated: false,
              }),
            history: () => deferred([]),
          },
        },
      }),
    }),
  },
  {
    /** A command's run dialog (ADR-0060): the run going, its start answering late, its clock ticking. */
    name: "TfRunDialog",
    source: "lib/tf/oneoff/TfRunDialog.svelte",
    open: (target) => {
      const store = new OneOffs(oneoffPorts());
      store.openRun(ONEOFF, "gitea:t/p", "p", { kind: "file", path: "a.ts", lines: null, at: null });
      return { app: mount(TfRunDialog, { target, props: { run: store.open!, store } }) };
    },
  },
  {
    /** A run's rows (ADR-0060): following a run that prints. */
    name: "TfRunLines",
    source: "lib/tf/oneoff/TfRunLines.svelte",
    open: (target) => {
      const store = new OneOffs(oneoffPorts());
      const run = store.openRun(ONEOFF, "gitea:t/p", "p", { kind: "file", path: "a.ts", lines: null, at: null });
      run.take({ run: "r", lines: [{ n: 0, stream: "out", text: "a.ts:1:1: x" }], changed: [], total: 1, dropped: 0, tail_from: 1, bytes: 12, findings: 0, elapsed_ms: 1, ended: null });
      return { app: mount(TfRunLines, { target, props: { run, onplace: () => {}, onurl: () => {} } }) };
    },
  },
  {
    /** A run left running (ADR-0060): the status bar's clock ticking. */
    name: "TfRunChip",
    source: "lib/tf/oneoff/TfRunChip.svelte",
    open: (target) => {
      const store = new OneOffs(oneoffPorts());
      store.rows = [{ id: "r", command: "x", name: "X", entity_id: "gitea:t/p", target: { kind: "repository" }, argv: [], cwd: "", started_at: Date.now(), lines: 0, findings: 0, kept: true, ended: null, duration_ms: null }];
      return { app: mount(TfRunChip, { target, props: { store } }) };
    },
  },
  {
    /** A command's result (ADR-0060): its bytes answering late, an image's blob address. */
    name: "TfRunResult",
    source: "lib/tf/oneoff/TfRunResult.svelte",
    open: (target) => ({ app: mount(TfRunResult, { target, props: { kind: { kind: "image" as const, mime: "image/png" }, bytes: () => deferred(new Uint8Array([0x89, 0x50])), name: "out.png", bytesSize: 2, frame: () => deferred("") } }) }),
  },
  {
    /** A command's files (ADR-0060): the picked file's bytes answering late. */
    name: "TfRunFiles",
    source: "lib/tf/oneoff/TfRunFiles.svelte",
    open: (target) => ({
      app: mount(TfRunFiles, {
        target,
        props: { result: { from: "files" as const, files: [{ path: "a.txt", size: 1 }], bytes: 1, left_out: [], left_out_total: 0 }, bytes: () => deferred(new TextEncoder().encode("a")) },
      }),
    }),
  },
  {
    /** *Run…* (ADR-0060): it stands for `X` while it is there, its menu open. */
    name: "TfRunMenu",
    source: "lib/tf/oneoff/TfRunMenu.svelte",
    open: (target) => ({ app: mount(TfRunMenu, { target, props: { entityId: "gitea:t/p", repo: "p", target: { kind: "repository" as const }, checkout: undefined, store: new OneOffs(oneoffPorts()) } }) }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button")?.click(),
  },
  {
    /** Where the run dialog stands (ADR-0060): it hears runs move while it is there. */
    name: "TfRunHost",
    source: "lib/tf/oneoff/TfRunHost.svelte",
    open: (target) => ({ app: mount(TfRunHost, { target, props: { store: new OneOffs(oneoffPorts()) } }) }),
  },
  {
    /** The run's Artifacts tab (#856): the folders, a preview and downloads answering late. */
    name: "TfRunArtifacts",
    source: "lib/tf/builds/TfRunArtifacts.svelte",
    open: (target) => ({
      app: mount(TfRunArtifacts, {
        target,
        props: {
          runId: "teamcity:build:1",
          sourceName: "TeamCity",
          ports: {
            artifacts: () => deferred([{ path: "logs", name: "logs", size: null, folder: true, children: 1 }]),
            bytes: () => Promise.resolve(null),
            preview: () => deferred(null),
            download: () => deferred(null),
          },
        },
      }),
    }),
  },
  {
    /**
     * The job (#816): its reads are answers that land after the case opens,
     * so an unmount before them must drop them rather than draw into nothing.
     */
    name: "TfJob",
    source: "lib/tf/job/TfJob.svelte",
    open: (target) => ({
      app: mount(TfJob, {
        target,
        props: {
          segment: "mock:PAY-231",
          tab: null,
          timer: { current: null, elapsed: null },
          layers: createLayers(),
          ontimer: undefined,
          onstarttimer: () => {},
          ports: {
            listSources: () => deferred([]),
            getEntity: () => deferred(DETAIL),
            promoteContext: () =>
              deferred({ id: "ctx:pay", kind: "ticket" as const, title: "", anchor_id: "mock:PAY-231", created_at: "", archived_at: null }),
            listEntities: () => deferred({ rows: [], total: 0, tally: null, groups: null }),
            reachableTransitions: () => deferred([]),
            submitWrite: () => new Promise(() => {}),
            entityCheckout: () => new Promise(() => {}),
            openCheckout: () => deferred(undefined),
            weekTimesheet: () => deferred({ days: [], rows: [], past_horizon: [] }),
            visitEntity: () => deferred(null),
            entityThread: () => deferred({ comments: [], me: [] }),
            createLink: () => new Promise(() => {}),
            unlink: () => new Promise(() => {}),
            search: () => new Promise(() => {}),
            launcherHome: () => new Promise(() => {}),
            jobReach: () => deferred([]),
            jobLinkSets: () => deferred({ sets: [], parent: null }),
            hideLinkSetMember: () => new Promise(() => {}),
            getAsset: () => new Promise(() => {}),
            credentialHealth: () => deferred([]),
            syncStatus: () => deferred([]),
            startWork: {
              flow: () => deferred([]),
              run: () => deferred([]),
              retry: () => deferred([]),
              skip: () => deferred([]),
              amend: () => deferred([]),
            },
          },
        },
      }),
    }),
  },
  {
    /**
     * The job's *Start work* (#818): its proposing effect and the flow's
     * read, `deferred` so the answer lands after the unmount.
     */
    name: "TfStartWork",
    source: "lib/tf/job/TfStartWork.svelte",
    open: (target) => ({
      app: mount(TfStartWork, {
        target,
        props: {
          detail: DETAIL,
          repos: [{ entity_id: "mock:tidewater/payout-service", title: "tidewater/payout-service" }],
          suggested: null,
          timer: { current: null },
          api: {
            flow: () => deferred([]),
            run: () => deferred([]),
            retry: () => deferred([]),
            skip: () => deferred([]),
            amend: () => deferred([]),
          },
          onstarttimer: () => {},
        },
      }),
    }),
  },
  {
    /** The ticket page's card (#816, spec #2396), in its reading mood with its one button. */
    name: "TfJobCard",
    source: "lib/tf/job/TfJobCard.svelte",
    open: (target) => ({
      app: mount(TfJobCard, {
        target,
        props: {
          detail: DETAIL,
          pinned: false,
          action: { label: "Work on this" },
          onaction: () => {},
          table: { rows: [], settled: false },
          onlink: () => {},
        },
      }),
    }),
  },
  {
    /** The job's Conversation tab (#819): its one effect takes *Edit and resend*'s request for the box (#1424). */
    name: "TfConversation",
    source: "lib/tf/job/TfConversation.svelte",
    open: (target) => ({
      app: mount(TfConversation, {
        target,
        props: {
          jobKey: "PAY-231",
          entityId: DETAIL.row.entity_id,
          thread: null,
          lastVisit: null,
          failure: null,
          now: new Date(2026, 9, 15, 14, 0),
          oncomment: () => new Promise<boolean>(() => {}),
        },
      }),
    }),
  },
  {
    /** The application page (PR #2479, 2026-11-13): it reads the repositories and their checkouts, and its leaving takes a try back. */
    name: "TfAppPage",
    source: "lib/tf/openin/TfAppPage.svelte",
    open: (target) => ({
      app: mount(TfAppPage, {
        target,
        props: {
          at: { app: null, repo: "mock:tidewater/payout-service", kind: null, value: null },
          apps: residueApps(),
          reads: {
            repos: () => Promise.resolve([]),
            checkouts: () => Promise.resolve([]),
            files: () => Promise.resolve(null),
            commits: () => Promise.resolve([]),
            prs: () => Promise.resolve([]),
            prEnds: () => Promise.resolve(null),
            page: () => Promise.resolve(null),
          },
          leave: () => {},
        },
      }),
    }),
  },
  {
    /**
     * *Open in…* (#844): open, its menu registers a layer and a window click
     * listener; *Clone* (#846) subscribes to `clone:progress`.
     */
    name: "TfOpenIn",
    source: "lib/tf/openin/TfOpenIn.svelte",
    open: (target) => ({
      app: mount(TfOpenIn, {
        target,
        props: {
          entityId: "mock:tidewater/payout-service",
          title: "tidewater/payout-service",
          checkout: CLONED,
          apps: residueApps(),
          // The real ports: `listen` is this file's mock, a window listener.
          clones: createClones(undefined, residueApps()),
          layers: createLayers(),
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /** *Open in…* on a generated folder (ADR-0046): it reads the applications, and its menu registers a layer. */
    name: "TfMadeOpenIn",
    source: "lib/tf/openin/TfMadeOpenIn.svelte",
    open: (target) => ({
      app: mount(TfMadeOpenIn, {
        target,
        props: { token: "t", dir: "/s/knobas-rendered/x/flows.site.0123abcd", apps: residueApps(), run: () => deferred([]), layers: createLayers() },
      }),
    }),
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /**
     * The clone's sign (the clone-path pass, 2026-11-16): hover arms a timer, the open bubble registers a layer and a
     * window mousedown and hashchange listener, and *Copy path* arms the *Copied* timer.
     */
    name: "TfCloneSign",
    source: "lib/tf/repo/TfCloneSign.svelte",
    open: (target) => ({
      app: mount(TfCloneSign, {
        target,
        props: {
          entityId: "mock:tidewater/payout-service",
          checkout: CLONED,
          source: "Tidewater Gitea",
          apps: residueApps(),
          layers: createLayers(),
          copy: () => Promise.resolve(),
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector(".tf-clonesign")?.dispatchEvent(new PointerEvent("pointerenter"));
      target.querySelector<HTMLButtonElement>(".tf-signbtn")?.click();
      [...target.querySelectorAll<HTMLButtonElement>(".tf-signbubble button")].find((b) => b.textContent === "Copy path")?.click();
    },
  },
  {
    /** A pipeline's chain sign (the build-header pass, 2026-11-20): `TfSign`'s, pinned open, a layer and window listeners. */
    name: "TfChainSign",
    source: "lib/tf/TfSign.svelte",
    open: (target) => ({
      app: mount(TfChainSign, {
        target,
        props: {
          chain: [
            { pipeline: "teamcity:buildType:A", name: "A" },
            { pipeline: "teamcity:buildType:B", name: "B" },
          ],
          pipelineId: "teamcity:buildType:B",
          layers: createLayers(),
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector(".tf-chainsign")?.dispatchEvent(new PointerEvent("pointerenter"));
      target.querySelector<HTMLButtonElement>(".tf-signbtn")?.click();
    },
  },
  {
    /** *Open in…* on a code object (#2274): open, its menu registers a layer and a window click listener. */
    name: "TfOpenObject",
    source: "lib/tf/openin/TfOpenObject.svelte",
    open: (target) => ({
      app: mount(TfOpenObject, {
        target,
        props: {
          entityId: "mock:tidewater/payout-service",
          object: { kind: "commit", sha: "c90d11e4a7b2" },
          apps: residueApps(),
          layers: createLayers(),
          ports: {
            entityCheckout: () => deferred(CLONED),
            objectPage: () => deferred(null),
            openExternal: () => deferred(undefined),
            diffTool: () => deferred(null),
            openDiffTool: () => deferred([]),
          },
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /** *Local changes* (#847) reads the diff again when the window gets focus. */
    name: "TfRepoLocal",
    source: "lib/tf/repo/TfRepoLocal.svelte",
    open: (target) => ({
      app: mount(TfRepoLocal, {
        target,
        props: {
          repoId: "mock:tidewater/payout-service",
          title: "tidewater/payout-service",
          checkout: CLONED,
          readDiff: () => deferred({ status: "no_git" as const }),
          setPath: () => deferred(undefined),
        },
      }),
    }),
  },
  {
    /** A command renderer's run (#2262), answering late. */
    name: "TfCommandOutput",
    source: "lib/tf/render/TfCommandOutput.svelte",
    open: (target) => ({
      app: mount(TfCommandOutput, {
        target,
        props: {
          renderer: { id: "command:cat", name: "Cat", patterns: [], fences: [], input: "text", output: "html", diff: false },
          text: "<p>x</p>",
          commands: { run: () => deferred({ outcome: "drawn", output: "html", body: "<p>x</p>" }) },
        },
      }),
    }),
  },
  {
    /** *Try it on*'s drawing (#2562): a chosen file's read and a pipeline's run, both answering late. */
    name: "TfTryDraw",
    source: "lib/tf/render/TfTryDraw.svelte",
    open: (target) => ({
      app: mount(TfTryDraw, {
        target,
        props: {
          on: { kind: "path", path: "/Users/mara/examples/a.md" },
          pipeline: "p",
          defaults: [],
          pipelines: [{ id: "p", name: "Upper", steps: [{ step: "base64_decode" }], fields: [] }],
          ports: {
            bytes: () => deferred(new TextEncoder().encode("# A")),
            piped: () => deferred({ outcome: "done", name: "a.md", output: { kind: "text", text: "# A" } }),
            commands: { run: () => deferred({ outcome: "drawn", output: "html", body: "<p>x</p>" }) },
            frame: () => deferred("t"),
          },
        },
      }),
    }),
  },
  {
    /** A folder drawn by a folder renderer (ADR-0044): its ask, its event listener, the run's clock and the drawing's read, answering late. */
    name: "TfFolderRender",
    source: "lib/tf/render/TfFolderRender.svelte",
    open: (target) => ({
      app: mount(TfFolderRender, {
        target,
        props: {
          entityId: "mock:tidewater/payout-service",
          renderer: { id: "lister", name: "Lister", command: "tree {path}", holds: [], folders: [], output: "text", timeout_secs: 30 },
          folder: "src",
          ports: {
            render: () =>
              deferred({
                renderer: "lister",
                folder: "src",
                drawn: { token: "t", kind: { kind: "text" }, size: 1, commit: null, from: "clone", took_ms: 1, drawn_at: "2026-11-16T12:00:00Z" },
                current: true,
                running: { state: "running", elapsed_ms: 0 },
                failure: null,
                from: "clone",
                commit: null,
              }),
            stop: () => deferred(undefined),
            leave: () => deferred(undefined),
            output: () => deferred(new TextEncoder().encode("x")),
            frame: () => deferred("t"),
            listen: () => deferred(() => {}),
          },
        },
      }),
    }),
  },
  {
    /** A folder renderer's page (ADR-0044): it reads the list, the repositories and their checkouts, and its leaving takes a try back. */
    name: "TfFolderRendererPage",
    source: "lib/tf/settings/TfFolderRendererPage.svelte",
    open: (target) => ({
      app: mount(TfFolderRendererPage, {
        target,
        props: {
          at: { renderer: null, repo: "mock:tidewater/payout-service", folder: "src" },
          folders: createFolderRenderers({ read: () => deferred([]), save: (list) => deferred(list as never) }),
          reads: { repos: () => deferred([]), checkouts: () => deferred([]), files: () => deferred(null) },
          leave: () => {},
        },
      }),
    }),
  },
  {
    /** Settings › Commands (ADR-0060): its reads of the list, the runs and the shell's PATH. */
    name: "TfCommandsSection",
    source: "lib/tf/settings/TfCommandsSection.svelte",
    open: (target) => ({ app: mount(TfCommandsSection, { target, props: { store: new OneOffs(oneoffPorts()) } }) }),
  },
  {
    /** A command's page (ADR-0060): it reads the list, the repositories and their files. */
    name: "TfCommandPage",
    source: "lib/tf/settings/TfCommandPage.svelte",
    open: (target) => ({
      app: mount(TfCommandPage, {
        target,
        props: {
          at: { command: null, repo: "mock:tidewater/payout-service", on: "src" },
          store: new OneOffs(oneoffPorts()),
          reads: { repos: () => deferred([]), checkouts: () => deferred([]), files: () => deferred(null) },
        },
      }),
    }),
  },
  {
    /** Settings › Renderers' folder renderers (ADR-0044): its read of the list. */
    name: "TfFolderRenderersTable",
    source: "lib/tf/settings/TfFolderRenderersTable.svelte",
    open: (target) => ({
      app: mount(TfFolderRenderersTable, { target, props: { folders: createFolderRenderers({ read: () => deferred([]), save: (list) => deferred(list as never) }) } }),
    }),
  },
  {
    /** A page's embed (#2440): its frame's report timer and the window's message and network listeners. */
    name: "TfDocEmbed",
    source: "lib/tf/docs/TfDocEmbed.svelte",
    open: (target) => ({
      app: mount(TfDocEmbed, {
        target,
        props: { content: { kind: "html", html: "<p>x</p>" }, sourceName: "Confluence", webUrl: null, onopen: () => {} },
      }),
    }),
  },
  {
    /** An OpenAPI spec (ux18): its parse answers late, the *Reading the spec…* clock armed meanwhile. */
    name: "TfOpenApi",
    source: "lib/tf/render/TfOpenApi.svelte",
    open: (target) => ({
      app: mount(TfOpenApi, {
        target,
        props: {
          path: "openapi.yaml",
          text: "openapi: 3.0.0\n",
          engine: (_session: number, call: { kind: string }) =>
            deferred(
              call.kind === "open"
                ? {
                    ok: true,
                    index: {
                      key: "openapi",
                      version: "3.0.0",
                      title: "T",
                      apiVersion: "1",
                      description: "",
                      servers: [],
                      security: [],
                      info: { contact: null, license: null, terms: "", externalDocs: null },
                      webhooks: [],
                      tags: [],
                      ops: [{ i: 0, method: "get", path: "/a", summary: "", operationId: null, tags: [], deprecated: false, anchor: "get /a" }],
                      pathRefs: [],
                      schemas: [],
                      schemaBase: "#/components/schemas/",
                      problems: [],
                    },
                  }
                : null,
            ),
        },
      }),
    }),
  },
  {
    /** A file's lines (the XML view's step X1): its colours answer late, and ⌘F's overlay is on the ladder. */
    name: "TfLines",
    source: "lib/tf/code/TfLines.svelte",
    open: (target) => ({ app: mount(TfLines, { target, props: { text: "a\nb", path: "a.xml", render: lateRender(), find: "overlay", rows: new Uint32Array([1, 2]), scrolls: true } }) }),
  },
  {
    /** The XML view: its outline answers late; the pane's resize listener and its observer go with it. */
    name: "TfDocView",
    source: "lib/tf/render/doc/TfDocView.svelte",
    open: (target) => ({ app: mount(TfDocView, { target, props: { text: "<a>\n<b/>\n</a>", path: "a.xml", render: lateRender(), engine: () => deferred(null) } }) }),
  },
  {
    /** The XML view's rail: what the outline says lands late. */
    name: "TfDocRail",
    source: "lib/tf/render/doc/TfDocRail.svelte",
    open: (target) => ({ app: mount(TfDocRail, { target, props: { st: new DocState(new DocSession(() => deferred(null)), "r\na.xml", "c", 3), ongo: () => {} } }) }),
  },
  {
    /** The schema explorer: the set answers late; the pane's resize listener and its observer go with it. */
    name: "TfXsd",
    source: "lib/tf/render/xsd/TfXsd.svelte",
    open: (target) => ({ app: mount(TfXsd, { target, props: { text: "<a/>", path: "a.xsd", read: () => deferred(null), paths: () => deferred([]), engine: () => deferred(null) } }) }),
  },
  {
    /** A schema's page: its rows land a screenful first, the rest a frame at a time. */
    name: "TfXsdPage",
    source: "lib/tf/render/xsd/TfXsdPage.svelte",
    open: (target) => ({ app: mount(TfXsdPage, { target, props: { st: new XsdState(new XsdPort(() => deferred(null))), ongo: () => {}, onback: () => {}, onfile: () => {} } }) }),
  },
  {
    /** A schema on a Docs page (D1): the block's set is read in the worker, which answers late. */
    name: "TfXsdInline",
    source: "lib/tf/render/xsd/TfXsdInline.svelte",
    open: (target) => ({ app: mount(TfXsdInline, { target, props: { text: `<xs:schema xmlns:xs="${XS_NS}"/>`, engine: () => deferred(null) } }) }),
  },
  {
    /** XML or JSON in a comparison (C1): compared in the document worker, which answers late. */
    name: "TfDocDiff",
    source: "lib/tf/render/doc/TfDocDiff.svelte",
    open: (target) => ({ app: mount(TfDocDiff, { target, props: { before: "<a/>", after: "<b/>", kind: "xml", engine: () => deferred(null) } }) }),
  },
  {
    /** A schema in a comparison (S7): both sides' sets are read and compared in the worker, which answers late. */
    name: "TfXsdDiff",
    source: "lib/tf/render/xsd/TfXsdDiff.svelte",
    open: (target) => ({ app: mount(TfXsdDiff, { target, props: { before: `<xs:schema xmlns:xs="${XS_NS}"/>`, after: `<xs:schema xmlns:xs="${XS_NS}"/>`, path: "a.xsd", read: () => deferred(null), engine: () => deferred(null) } }) }),
  },
  {
    /** An example: made in the schema's worker, which answers late; a setting changed meanwhile asks again. */
    name: "TfXsdExample",
    source: "lib/tf/render/xsd/TfXsdExample.svelte",
    open: (target) => {
      const st = new XsdState(new XsdPort(() => deferred(null)));
      st.page = { key: "el {urn:a}A" } as unknown as import("../render/xsd-answer").PageAnswer;
      return { app: mount(TfXsdExample, { target, props: { st, render: { highlight: () => ({ focus: () => {}, cancel: () => {} }) }, ongo: () => {} } }) };
    },
  },
  {
    /** A schema's rail: the page it follows answers late. */
    name: "TfXsdRail",
    source: "lib/tf/render/xsd/TfXsdRail.svelte",
    open: (target) => {
      const st = new XsdState(new XsdPort(() => deferred(null)));
      st.index = { listing: [], entry: "a.xsd", home: "", version: null, v11: false, head: null, files: [], lost: [], decls: [], roots: [], under: [], underOneOf: false, seen: [], ownElements: 0, ownTypes: 0, total: 0, reading: 0, ms: { read: 0, compile: 0 }, perFile: [] };
      return { app: mount(TfXsdRail, { target, props: { st, ranked: null, onpick: () => {} } }) };
    },
  },
  {
    /** A query's results: the examples answer late. */
    name: "TfDocResults",
    source: "lib/tf/render/doc/TfDocResults.svelte",
    open: (target) => ({ app: mount(TfDocResults, { target, props: { st: new DocState(new DocSession(() => deferred(null)), "r\na.xml", "c", 3), ongo: () => {}, onask: () => {} } }) }),
  },
  {
    /** The value viewer: its chain's run answers late. */
    name: "TfValueViewer",
    source: "lib/tf/render/TfValueViewer.svelte",
    open: (target) => ({
      app: mount(TfValueViewer, {
        target,
        props: {
          value: { from: 0, to: 4, read: "xml_text", name: "MIME_DATA", field: "A/MIME_DATA", length: 4, fileName: null, line: 1 },
          path: "a.xml",
          pipelines: [],
          run: () => deferred({ outcome: "done", name: "value", output: { kind: "text", text: "abc" } }),
          save: () => deferred("/tmp/x"),
          keep: () => deferred([]),
          render: lateRender(),
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /** An answer's box (ux31): nothing sent, nothing to read. */
    name: "TfOasAnswer",
    source: "lib/tf/render/TfOasAnswer.svelte",
    open: (target) => ({ app: mount(TfOasAnswer, { target, props: { sending: undefined } }) }),
  },
  {
    /** An answer's body (#2533): its bytes, and a pipeline's run, answer late. */
    name: "TfOasBody",
    source: "lib/tf/render/TfOasBody.svelte",
    open: (target) => ({ app: mount(TfOasBody, { target, props: { answer: { id: 1, status: 200, content_type: "application/json", bytes: 2 }, view: { steps: [{ step: "gunzip" }], as: null } } }) }),
  },
  {
    /** A spec drawn small (ux31): its parse answers late. */
    name: "TfOasInline",
    source: "lib/tf/render/TfOasInline.svelte",
    open: (target) => ({ app: mount(TfOasInline, { target, props: { text: "openapi: 3.0.0\n", engine: oasEngine } }) }),
  },
  {
    /** A spec in a comparison (ux31): both parses and the marks answer late. */
    name: "TfOasDiff",
    source: "lib/tf/render/TfOasDiff.svelte",
    open: (target) => ({ app: mount(TfOasDiff, { target, props: { before: "openapi: 3.0.0\n", after: "openapi: 3.0.1\n", path: "openapi.yaml", engine: oasEngine } }) }),
  },
  {
    /** A body's media (ux31): its example made from the schema answers late. */
    name: "TfOasMedia",
    source: "lib/tf/render/TfOasMedia.svelte",
    open: (target) => ({
      app: mount(TfOasMedia, {
        target,
        props: { st: oasState(), list: [{ type: "application/json", schema: { type: "object" }, example: undefined, examples: [] }], k: "get /a/r200", base: "openapi.yaml", onfollow: () => {} },
      }),
    }),
  },
  {
    /** A schema's rows (ux31): a choice's shape answers late. */
    name: "TfOasShape",
    source: "lib/tf/render/TfOasShape.svelte",
    open: (target) => ({
      app: mount(TfOasShape, {
        target,
        props: { st: oasState(), shape: { props: [], variants: null, items: undefined, extra: undefined, description: "", facts: {}, base: "openapi.yaml" }, k: "schemas/A", onfollow: () => {} },
      }),
    }),
  },
  {
    /** A schema's page (the ux30 end gate): a screenful first, the rest a step a frame; the frame asked for is given back. */
    name: "TfOasSchemaPage",
    source: "lib/tf/render/TfOasSchemaPage.svelte",
    open: (target) => ({
      app: mount(TfOasSchemaPage, {
        target,
        props: {
          st: oasState(),
          name: "A",
          node: { type: "object" },
          shape: { props: Array.from({ length: 60 }, (_, i) => ({ name: `p${i}`, node: { type: "string" }, required: false, words: "" })), variants: null, items: undefined, extra: undefined, description: "", facts: {}, base: "openapi.yaml" },
          uses: { ops: [], schemas: [] },
          sample: null,
          screenful: true,
          onfollow: () => {},
          ongo: () => {},
        },
      }),
    }),
  },
  {
    /** A request (ux31): its servers and held secrets answer late; nothing is sent. */
    name: "TfOasRequest",
    source: "lib/tf/render/TfOasRequest.svelte",
    open: (target) => ({
      app: mount(TfOasRequest, {
        target,
        props: {
          st: oasState(),
          op: { method: "get", path: "/a", summary: "", description: "", operationId: null, tags: [], deprecated: false, parameters: [], body: null, responses: [], security: [], servers: [], callbacks: [], externalDocs: null, ref: null } as never,
          place: "get /a",
          index: { servers: [], security: [] } as never,
          file: "repo\nopenapi.yaml",
        },
      }),
    }),
  },
  {
    /**
     * The explorer's rail (ux31): its row widths are read on resize through a `ResizeObserver` it disconnects, its
     * window of rows listens on the window, and a place it did not pick scrolls its row into view after a tick.
     */
    name: "TfOasRail",
    source: "lib/tf/render/TfOasRail.svelte",
    open: (target) => {
      const st = oasState();
      st.take({
        key: "openapi",
        version: "3.0.0",
        title: "T",
        apiVersion: "1",
        description: "",
        servers: [],
        security: [],
        info: { contact: null, license: null, terms: "", externalDocs: null },
        webhooks: [],
        tags: [],
        ops: [{ i: 0, method: "get", path: "/a", summary: "", operationId: null, tags: [], deprecated: false, anchor: "get /a" }],
        pathRefs: [],
        schemas: [],
        schemaBase: "#/components/schemas/",
        problems: [],
      } as never);
      st.current = "get /a";
      return { app: mount(TfOasRail, { target, props: { st, ranked: null, onpick: () => {}, onpref: () => {} } }) };
    },
  },
  {
    /** Settings › API servers (ux31): the saved servers answer late. */
    name: "TfApiServersSection",
    source: "lib/tf/settings/TfApiServersSection.svelte",
    open: (target) => ({ app: mount(TfApiServersSection, { target, props: {} }) }),
  },
  {
    /** A Java archive (ux19): its listing and the Java it decompiles with answer late, the *Reading …* clock armed. */
    name: "TfJar",
    source: "lib/tf/render/TfJar.svelte",
    open: (target) => ({
      app: mount(TfJar, {
        target,
        props: {
          path: "build/app.jar",
          render: { highlight: () => ({ focus() {}, cancel() {} }) },
          ports: {
            open: () =>
              deferred({
                handle: "a1", kind: "jar", size: 10, total: 5, packed: 5, names: "a.txt", sizes: [5], packed_sizes: [5], crcs: [0], flags: [0],
                manifest: [], maven: [], release: null, releases: [], libs: [], prefix: 0, warnings: [],
              }),
            nested: () => deferred(null as never),
            entry: () => deferred(new Uint8Array([104, 105])),
            cls: () => deferred(null as never),
            decompile: () => deferred(""),
            download: () => deferred(""),
            java: () => deferred({ java: null, decompiler: null, needs: null, can_decompile: false, reason: null, set_path: null }),
          },
        },
      }),
    }),
  },
  {
    /** A JAR in a comparison (2026-11-22): a changed entry opened, both sides' reads answering late. */
    name: "TfJarDiff",
    source: "lib/tf/diff/TfJarDiff.svelte",
    open: (target) => {
      const side = (handle: string, crc: number) => ({
        handle, kind: "jar", size: 10, total: 5, packed: 5, names: "a.txt", sizes: [5], packed_sizes: [5], crcs: [crc], flags: [0],
        manifest: [], maven: [], release: null, releases: [], libs: [], prefix: 0, warnings: [],
      });
      const row = { key: "a.txt", change: "changed" as const, kind: "file" as const, old: { path: "a.txt", size: 5, members: ["a.txt"] }, new: { path: "a.txt", size: 5, members: ["a.txt"] }, lib: null };
      const app = mount(TfJarDiff, {
        target,
        props: {
          path: "build/app.jar",
          before: side("a1", 1),
          after: side("a2", 2),
          compare: { rows: [row], same: 0, changed: 1, added: 0, removed: 0 },
          java: null,
          mode: "source",
          render: { highlight: () => ({ focus() {}, cancel() {} }) },
          archives: {
            nested: () => deferred(null as never),
            entry: () => deferred(new Uint8Array([104, 105])),
            cls: () => deferred(null as never),
            decompile: () => deferred(""),
            download: () => deferred(""),
            java: () => deferred({ java: null, decompiler: null, needs: null, can_decompile: false, reason: null, set_path: null }),
          },
        },
      });
      flushSync();
      target.querySelector<HTMLButtonElement>(".tf-jdiff-row")?.click();
      return { app };
    },
  },
  {
    /** Text inside a JAR (ux19): its highlighting answers late, a job held meanwhile. */
    name: "TfJarCode",
    source: "lib/tf/render/TfJarCode.svelte",
    open: (target) => ({
      app: mount(TfJarCode, {
        target,
        props: { text: "a: 1\nb: 2\n", path: "app.yml", render: { highlight: () => ({ focus() {}, cancel() {} }) } },
      }),
    }),
  },
  {
    /** Settings' decompiler line (ux19): what Java is here answers late. */
    name: "TfDecompilerSetting",
    source: "lib/tf/settings/TfDecompilerSetting.svelte",
    open: (target) => ({
      app: mount(TfDecompilerSetting, {
        target,
        props: {
          ports: {
            java: () => deferred({ java: null, decompiler: "Vineflower 1.12.0", needs: 17, can_decompile: false, reason: null, set_path: null }),
            setPath: () => deferred({ java: null, decompiler: null, needs: null, can_decompile: false, reason: null, set_path: null }),
          },
        },
      }),
    }),
  },
  {
    /** A PDF (#2260): its bytes and its document answer late; the page draws through a held observer. */
    name: "TfPdf",
    source: "lib/tf/render/TfPdf.svelte",
    open: (target) => ({
      app: mount(TfPdf, {
        target,
        props: {
          read: () => deferred(new Uint8Array([37, 80, 68, 70])),
          size: 4,
          render: {
            highlight: () => ({ focus() {}, cancel() {} }),
            pdf: () =>
              deferred({
                pdf: {
                  pages: 1,
                  page: () =>
                    deferred({
                      width: 816,
                      height: 1056,
                      draw: () => ({ done: deferred(undefined), cancel() {} }),
                      text: () => deferred(undefined),
                      links: () => deferred([{ rect: [0, 0, 10, 10] as [number, number, number, number], target: { url: "https://psp.example.com/" } }]),
                      lines: () => deferred(["Retries"]),
                      print: () => deferred({ key: "page", unsure: false }),
                      pixels: () => deferred(null),
                    }),
                  close() {},
                },
              }),
          },
          openExternal: () => deferred(undefined),
        },
      }),
    }),
  },
  {
    /** The file viewer (#2415, D1): a file named as XML loads the XML view's code with the press that opened it. */
    name: "TfFileViewer",
    source: "lib/tf/render/TfFileViewer.svelte",
    open: (target) => ({ app: mount(TfFileViewer, { target, props: { name: "junit.xml", kind: "XML", content: { kind: "reading" }, download: () => {}, onclose: () => {} } }) }),
  },
  {
    /** The attachment preview (#2415): its dialog's layer, and the PDF's bytes asked and answered late. */
    name: "TfAttachmentPreview",
    source: "lib/tf/job/TfAttachmentPreview.svelte",
    open: (target) => {
      const file = {
        id: "50002",
        name: "codes.pdf",
        mime: "application/pdf",
        size: 4,
        author: null,
        created: null,
        content_url: "https://jira.example/secure/attachment/50002/codes.pdf",
        thumbnail_url: null,
      };
      const previews = createAttachmentPreviews({
        entityId: "jira:PAY-231",
        files: [file],
        source: "Tidewater Jira",
        read: () => deferred({ mime: "application/pdf", data: "JVBERg==" }),
        observe: null,
      });
      return {
        app: mount(TfAttachmentPreview, {
          target,
          props: { file, previews, source: "Tidewater Jira", layers: createLayers(), download: () => deferred("/tmp/codes.pdf"), onclose: () => {} },
        }),
      };
    },
  },
  {
    /** A PDF's diff (#2282): both documents answer late, their pages compared, a page drawn through a held observer. */
    name: "TfPdfDiff",
    source: "lib/tf/render/TfPdfDiff.svelte",
    open: (target) => ({
      app: mount(TfPdfDiff, {
        target,
        props: {
          before: new Uint8Array([37, 80, 68, 70]),
          after: new Uint8Array([37, 80, 68, 70, 49]),
          path: "spec.pdf",
          render: {
            highlight: () => ({ focus() {}, cancel() {} }),
            pdf: () =>
              deferred({
                pdf: {
                  pages: 1,
                  page: () =>
                    deferred({
                      width: 816,
                      height: 1056,
                      draw: () => ({ done: deferred(undefined), cancel() {} }),
                      text: () => deferred(undefined),
                      links: () => deferred([]),
                      lines: () => deferred(["Retries"]),
                      print: () => deferred({ key: "page", unsure: false }),
                      pixels: () => deferred(null),
                    }),
                  close() {},
                },
              }),
          },
        },
      }),
    }),
  },
  {
    /** A binary image (#2260): its bytes answer late, then a blob URL it lets go. */
    name: "TfBytesImage",
    source: "lib/tf/render/TfBytesImage.svelte",
    open: (target) => ({
      app: mount(TfBytesImage, { target, props: { read: () => deferred(new Uint8Array([0x89, 0x50])), path: "logo.png", size: 2 } }),
    }),
  },
  {
    /** A page (ADR-0046): its frame's token is asked of the backend, and the answer lands after the page left. */
    name: "TfHtmlPage",
    source: "lib/tf/render/TfHtmlPage.svelte",
    open: (target) => ({
      app: mount(TfHtmlPage, {
        target,
        props: {
          html: "<h1>Made</h1>",
          title: "index.html, drawn as a page",
          frame: () => deferred("t"),
          room: ".tf-fileview",
          bridge: { isTauri: () => true, convertFileSrc: (path: string, scheme: string) => `${scheme}://localhost/${path}` },
        },
      }),
    }),
  },
  {
    /** Try it's list of a generated folder (ADR-0046): it reads the tree by its token, and a file's bytes for the viewer. */
    name: "TfMadeList",
    source: "lib/tf/render/TfMadeList.svelte",
    open: (target) => ({
      app: mount(TfMadeList, {
        target,
        props: {
          drawn: { token: "t", kind: { kind: "folder", files: 1, bytes: 1, left_out: 0 }, size: 1, commit: null, from: "clone", took_ms: 1, drawn_at: "2026-11-20T08:00:00Z" },
          ports: {
            tree: () => deferred({ dir: "/s/x", files: [{ path: "a/README.md", size: 1 }], bytes: 1, left_out: [], left_out_total: 0 }),
            file: () => new Promise(() => {}),
            fileBytes: () => deferred(new TextEncoder().encode("# a")),
          },
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>(".tf-madelist-file")?.click();
    },
  },
  {
    /** The made bar (ADR-0046): its panel's effect closes what a new answer no longer has. */
    name: "TfMadeBar",
    source: "lib/tf/render/TfMadeBar.svelte",
    open: (target) => ({
      app: mount(TfMadeBar, {
        target,
        props: { folder: "src", renderer: "site", name: "Site", view: null, onpress: () => {}, onreal: () => {} },
      }),
    }),
  },
  {
    /** A grouped folder's bar in a comparison (ux26): its effect opens what a failure that answers a press said. */
    name: "TfDiffFolder",
    source: "lib/tf/diff/TfDiffFolder.svelte",
    open: (target) => {
      const fake = fakeCompareBackend();
      const renderer = { id: "site", name: "Site", command: "site {path} --out {outdir}", holds: [], folders: ["docs"], output: "folder" as const, timeout_secs: 30 };
      // The compare is the view's (an effect root per grouped folder); here it outlives the bar, as the view's does.
      let compare!: InstanceType<typeof FolderCompare>;
      $effect.root(() => {
        compare = new FolderCompare(() => ({ entityId: "repo", renderer, folder: "docs", before: "a".repeat(40), after: "~working-tree" }), fake.ports);
      });
      return { app: mount(TfDiffFolder, { target, props: { folder: "docs", renderer, compare, ends: { old: "main", new: "your working tree" }, onreal: () => {} } }) };
    },
  },
  {
    /** The renderer switcher (#2263): open, its menu registers a layer and a window click listener. */
    name: "TfRendererSwitch",
    source: "lib/tf/render/TfRendererSwitch.svelte",
    open: (target) => {
      const source = { id: "source", name: "Source", patterns: ["*"], fences: ["*"], input: "text", output: "lines", diff: true } as const;
      return {
        app: mount(TfRendererSwitch, {
          target,
          props: {
            opened: { offered: [source], renderer: source, pattern: null },
            shown: source,
            pattern: "*.rs",
            onpick: () => {},
            onmakedefault: () => {},
            layers: createLayers(),
          },
        }),
      };
    },
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /** Settings › Renderers' pipelines half (#2265): its effect reads both lists; the pipeline editor opens inside it. */
    name: "TfPipelinesSettings",
    source: "lib/tf/settings/TfPipelinesSettings.svelte",
    open: (target) => ({
      app: mount(TfPipelinesSettings, {
        target,
        props: {
          pipelines: createNamedPipelines({ read: () => deferred([]), save: (list) => deferred(list.map((d) => ({ ...d, id: d.id ?? "p" }))) }),
          stepCommands: createCommandSteps({ read: () => deferred([]), save: () => deferred([]) }),
          defaults: createRendererDefaults({ read: () => deferred([]), save: (list) => deferred(list) }),
        },
      }),
    }),
    exercise: (target) => {
      [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Add a pipeline…")?.click();
    },
  },
  {
    /** A pull request's commit picker (#2273): open, its menu registers a layer and a window click listener. */
    name: "TfPrPicker",
    source: "lib/tf/pr/TfPrPicker.svelte",
    open: (target) => ({
      app: mount(TfPrPicker, {
        target,
        props: {
          range: { repository: "g:o/r", base: "b", head: "h", commits: [{ sha: "h", title: "t", meta: null }], reviewed: "b" },
          choice: { kind: "all" },
          onchoose: () => {},
          layers: createLayers(),
        },
      }),
    }),
    exercise: (target) => {
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /** The pipeline bar (#2264): *Add step* registers a layer and a window click listener; a typed filter a timer. */
    name: "TfFilePipeline",
    source: "lib/tf/render/TfFilePipeline.svelte",
    open: (target) => ({
      app: mount(TfFilePipeline, {
        target,
        props: {
          steps: [{ step: "gunzip" }, { step: "jq", filter: "." }],
          path: "events.json.gz",
          shownAs: "Source",
          onchange: () => {},
          onreset: () => {},
          layers: createLayers(),
        },
      }),
    }),
    exercise: (target) => {
      const filter = target.querySelector<HTMLInputElement>("input[aria-label='jq filter']");
      if (filter !== null) {
        filter.value = ".a";
        filter.dispatchEvent(new Event("input", { bubbles: true }));
      }
      target.querySelector<HTMLButtonElement>("button[aria-haspopup='menu']")?.click();
    },
  },
  {
    /** Settings › Checkouts (#844) reads the list when it opens. */
    name: "TfCheckoutsSection",
    source: "lib/tf/settings/TfCheckoutsSection.svelte",
    open: (target) => ({
      app: mount(TfCheckoutsSection, {
        target,
        props: {
          apps: residueApps(),
          saveRoot: () => deferred(undefined),
          worktreePorts: { list: () => deferred([]), remove: () => deferred([]) },
          layers: createLayers(),
        },
      }),
    }),
  },
  {
    /**
     * *Clone all…* (PR #2479) reads where a run is when it is drawn. With none going it hears nothing: the store's
     * ear is for a run, which outlives the button by design.
     */
    name: "TfCloneAll",
    source: "lib/tf/openin/TfCloneAll.svelte",
    open: (target) => ({
      app: mount(TfCloneAll, {
        target,
        props: {
          store: createCloneAll({
            plan: () => deferred({ root: "~/code", names: [], sources: [], already: 0, skipped: [] }),
            start: () => deferred({ run: 1, total: 0, cloned: 0, adopted: 0, failed: [], current: [], finished: true }),
            state: () => deferred(null),
            listen: () => deferred(() => {}),
          }),
          layers: createLayers(),
        },
      }),
    }),
  },
  {
    /** The Connections drawer (#820) registers a drawer layer while it is open. */
    name: "TfConnections",
    source: "lib/tf/job/TfConnections.svelte",
    open: (target) => ({
      app: mount(TfConnections, {
        target,
        props: {
          jobKey: "PAY-231",
          links: [],
          layers: createLayers(),
          onclose: () => {},
          onunlink: () => {},
          onlinkto: () => {},
        },
      }),
    }),
  },
  {
    /**
     * The Inbox (#834): the filter bar's `/` on the window, its clock interval
     * (#1681), the store's read and the jobs' reach reads behind a ready
     * database, answering late.
     */
    name: "TfInbox",
    source: "lib/tf/inbox/TfInbox.svelte",
    open: (target) => ({
      app: mount(TfInbox, {
        target,
        props: {
          ready: true,
          job: "PAY-231",
          inbox: createInbox({
            inboxItems: () => deferred([]),
            inboxCount: () => deferred(0),
            snoozeInboxItem: () => deferred(undefined),
            completeInboxItem: () => deferred(undefined),
            ackAlert: () => deferred(undefined),
            unackAlert: () => deferred(undefined),
            listen: () => deferred(() => {}),
          }),
          ports: {
            listContexts: () => deferred([]),
            listSources: () => deferred([sourceFacts("jira")]),
            getEntity: () => deferred({ row: { entity_id: "jira:PAY-231", kind: "ticket" } } as never),
            jobReach: () => deferred([]),
            submitWrite: () => deferred({ id: 1 } as never),
          },
        },
      }),
    }),
  },
  {
    /**
     * Code (#837): the filter bar's `/` on the window, the list reads, the
     * checkouts and the jobs' reach reads behind a ready database, answering
     * late.
     */
    name: "TfCode",
    source: "lib/tf/code/TfCode.svelte",
    open: (target) => ({
      app: mount(TfCode, {
        target,
        props: {
          ready: true,
          rest: [],
          job: "PAY-231",
          ports: {
            listEntities: () =>
              deferred({
                rows: [
                  {
                    entity_id: "gitea:tidewater/payout-service",
                    kind: "repo",
                    source_id: "gitea",
                    title: "tidewater/payout-service",
                    updated_at: null,
                    synced_at: "2026-08-22T14:30:00Z",
                    path: null,
                    state: null,
                  },
                ],
                total: 1,
                tally: null,
                groups: null,
              }),
            entityCheckouts: () => deferred([]),
            codeFacts: () => deferred([]),
            listSources: () => deferred([{ ...sourceFacts("jira"), base_url: "" }]),
            listContexts: () => deferred([]),
            getEntity: () => deferred({ row: { entity_id: "jira:PAY-231", kind: "ticket" } } as never),
            jobReach: () => deferred([]),
          },
        },
      }),
    }),
  },
  // The repository page (#838): its own reads and each tab's, behind a ready
  // database, answering late. A tab mounts once the branches answer, so each
  // tab's component is reached through the page at that tab's address.
  ...(
    [
      ["TfRepo", "lib/tf/repo/TfRepo.svelte", []],
      ["TfRepoFiles", "lib/tf/repo/TfRepoFiles.svelte", ["files", "src", "lib.rs"]],
      ["TfRepoLastCommit", "lib/tf/repo/TfRepoLastCommit.svelte", []],
      ["TfRepoCommits", "lib/tf/repo/TfRepoCommits.svelte", ["commits"]],
      ["TfRepoCommit", "lib/tf/repo/TfRepoCommit.svelte", ["commits", "gitea:tidewater/payout-service@c90d11"]],
      ["TfRepoPrs", "lib/tf/repo/TfRepoPrs.svelte", ["prs"]],
      ["TfRepoBranches", "lib/tf/repo/TfRepoBranches.svelte", ["branches"]],
      ["TfRepoCompare", "lib/tf/repo/TfRepoCompare.svelte", ["compare", "feature", "PAY-231-x"]],
      ["TfRepoCompareWorking", "lib/tf/repo/TfRepoCompareWorking.svelte", ["compare", "~working-tree"]],
      ["TfRepoBuilds", "lib/tf/repo/TfRepoBuilds.svelte", ["builds"]],
    ] as const
  ).map(
    ([name, source, tail]): Case => ({
      name,
      source,
      open: (target) => ({
        app: mount(TfRepo, {
          target,
          props: {
            ready: true,
            rest: ["gitea:tidewater/payout-service", ...tail],
            job: "PAY-231",
            ports: {
              getEntity: () =>
                deferred({
                  row: { entity_id: "gitea:tidewater/payout-service", kind: "repo", source_id: "gitea", title: "tidewater/payout-service" },
                  source: { id: "gitea", display_name: "Tidewater Gitea", adapter_kind: "gitea", enabled: true },
                  refreshes: true,
                  deleted_at: null,
                } as never),
              listEntities: () => deferred({ rows: [], total: 0, tally: null, groups: null }),
              entityView: (_id: string, section: string | null) =>
                deferred(
                  section === "files"
                    ? {
                        sections: [
                          {
                            id: "files",
                            title: "Files",
                            count: null,
                            deferred: false,
                            blocks: [
                              {
                                type: "tree",
                                trail: [],
                                entries: [{ name: "src", kind: "dir", size: null, section: "files:src" }],
                                truncated: false,
                                url: null,
                              },
                            ],
                          },
                        ],
                        actions: [],
                      }
                    : null,
                ) as never,
              entityCheckout: () => deferred({ path: null, tree: null } as never),
              entityCheckoutDiff: () => deferred({ status: "no_git" } as never),
              setCheckoutOverride: () => deferred({} as never),
              listContexts: () => deferred([]),
              listSources: () => deferred([]),
              jobReach: () => deferred([]),
              submitWrite: () => deferred({} as never),
              codeFacts: () => deferred([]),
              repoPipelines: () => deferred({ pipelines: [], pull_requests: [] }),
              repoBranchPulls: () => deferred([]),
              // The page's own walk of its repository once it drew (the pr-state fix).
              walk: () => deferred({ outcome: "refreshed" } as never),
            },
          },
        }),
      }),
    }),
  ),
  // The pull request page (#841): its one view, the repository and its
  // checkout and each check's run, behind a ready database, answering late.
  {
    name: "TfPr",
    source: "lib/tf/pr/TfPr.svelte",
    open: (target) => ({
      app: mount(TfPr, {
        target,
        props: {
          ready: true,
          rest: ["gitea:tidewater/payout-service#142"],
          job: "PAY-231",
          ports: {
            getEntity: () =>
              deferred({
                row: { entity_id: "gitea:tidewater/payout-service#142", kind: "pr", source_id: "gitea", title: "Retry", path: "tidewater/payout-service" },
                source: { id: "gitea", display_name: "Tidewater Gitea", adapter_kind: "gitea", enabled: true },
                refreshes: true,
                deleted_at: null,
                author: "mara",
              } as never),
            entityView: () =>
              deferred({
                sections: [
                  {
                    id: "overview",
                    title: "Overview",
                    count: null,
                    deferred: false,
                    blocks: [{ type: "entities", title: "Checks", rows: [{ entity_id: null, title: "Build", meta: null, tone: "ok", chip: "success", url: "https://ci.example.test/1" }] }],
                  },
                ],
                actions: [],
              } as never),
            listEntities: () =>
              deferred({
                rows: [{ entity_id: "gitea:tidewater/payout-service", kind: "repo", source_id: "gitea", title: "tidewater/payout-service" }],
                total: 1,
                tally: null,
                groups: null,
              } as never),
            entityCheckout: () => deferred({ path: null, tree: null } as never),
            resolveUrl: () => deferred(null),
            listSources: () => deferred([]),
            submitWrite: () => deferred({} as never),
            prViewedFiles: () => deferred([]),
            setPrFileViewed: () => deferred([]),
          },
        },
      }),
    }),
  },
  // A pull request being created (#2584): its write followed, modelled as a window listener, and its repository read late.
  {
    name: "TfPrCreating",
    source: "lib/tf/pr/TfPrCreating.svelte",
    open: (target) => ({
      app: mount(TfPrCreating, {
        target,
        props: {
          write: 1,
          ports: {
            follower: {
              follow: () => {
                const heard = () => {};
                window.addEventListener("tauri:activity:new", heard);
                return () => window.removeEventListener("tauri:activity:new", heard);
              },
            },
            getEntity: () => deferred({ row: { entity_id: "gitea:tidewater/payout-service", title: "tidewater/payout-service" } } as never),
            applyHeldWrite: () => deferred(undefined),
            discardWrite: () => deferred(undefined),
            readAhead: () => deferred(undefined),
          },
        },
      }),
    }),
  },
  // A note's page (#1504): the setting and the note, answering late.
  {
    name: "TfNote",
    source: "lib/tf/note/TfNote.svelte",
    open: (target) => ({
      app: mount(TfNote, {
        target,
        props: {
          id: "note:7a1",
          ready: true,
          job: null,
          ports: {
            notesShown: () => deferred(true),
            getNote: () =>
              deferred({
                note: { id: "note:7a1", title: "Retry backoff", body_md: "Jitter it.", created_at: "", updated_at: "" },
                refs: [],
                links: [],
              }),
            deleteNote: () => deferred(true),
            replace: () => {},
            canGoBack: () => false,
            back: () => {},
          },
        },
      }),
    }),
  },
  // A branch's or commit's address (#1440): the mirror row and its source's repositories, answering late.
  {
    name: "TfCodeRow",
    source: "lib/tf/code-row/TfCodeRow.svelte",
    open: (target) => ({
      app: mount(TfCodeRow, {
        target,
        props: {
          head: "branch",
          id: "gitea:tidewater/payout-service@refs/heads/main",
          ready: true,
          ports: {
            getEntity: () =>
              deferred({
                row: { entity_id: "gitea:tidewater/payout-service@refs/heads/main", kind: "branch", source_id: "gitea", title: "main", path: "tidewater/payout-service" },
              } as never),
            listEntities: () =>
              deferred({ rows: [{ entity_id: "gitea:tidewater/payout-service", kind: "repo", source_id: "gitea", title: "tidewater/payout-service" }], total: 1 } as never),
            replace: () => {},
          },
        },
      }),
    }),
  },
  // An item's page (#1201): the mirror row and the source's view, answering late.
  {
    name: "TfItem",
    source: "lib/tf/item/TfItem.svelte",
    open: (target) => ({
      app: mount(TfItem, {
        target,
        props: {
          id: "surveys:survey-1",
          ready: true,
          ports: {
            getEntity: () =>
              deferred({
                row: { entity_id: "surveys:survey-1", kind: "survey", source_id: "surveys", title: "Quay crane 4 inspection" },
                source: { id: "surveys", display_name: "Harbour surveys", enabled: true },
                kind_info: null,
                refreshes: true,
                deleted_at: null,
                body_text: "",
                web_url: null,
              } as never),
            entityView: () =>
              deferred({
                sections: [{ id: "survey", title: "Survey", count: null, deferred: false, blocks: [{ type: "text", text: "Hoist brake worn", markdown: false }] }],
                actions: [],
              } as never),
            submitWrite: () => deferred({} as never),
          },
          job: null,
        },
      }),
    }),
  },
  // An adapter page (#2726): the installed page held, and its source's view of the address, answering late.
  {
    name: "TfAdapterPage",
    source: "lib/tf/adapter-page/TfAdapterPage.svelte",
    open: (target) => {
      holdPages([{ role: "wasm-fixture:survey-desk", name: "Survey desk", adapter_kind: "wasm-fixture", pace: "5s", sources: [{ id: "yard", display_name: "Harbour yard" }], item_paths: {}, hidden: false }]);
      return {
        app: mount(TfAdapterPage, {
          target,
          props: {
            section: "wasm-fixture.survey-desk",
            rest: [],
            ready: true,
            ports: {
              pageView: () =>
                deferred({
                  sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [{ type: "page_head", crumbs: [], title: "Yard", chip: null, tone: null, sub: null, facts: [], actions: [] }] }],
                  actions: [],
                } as never),
              // Its held answer (#2730), answering late too.
              pageHeld: () => deferred(null as never),
              // Its source's rail (#2735), answering late too.
              pageRail: () => deferred(null as never),
              pageRailDrawn: () => deferred(null as never),
              pageOlder: () => deferred(null as never),
              pageRows: () => deferred(null as never),
              pageCatchUp: () => deferred(null as never),
              // Its write queue (#2748), asked nothing here.
              submitWrite: () => deferred(null as never),
            },
          },
        }),
      };
    },
  },
  // A page's *Live* control (#2742, #2743): its menu open, asking when the source last synced, answering late.
  {
    name: "TfLive",
    source: "lib/tf/adapter-page/TfLive.svelte",
    open: (target) => ({
      app: mount(TfLive, {
        target,
        props: { watch: new PageWatch({ read: () => deferred("answered" as const) }), source: "Harbour yard", sourceId: "yard", fallback: "5s", choice: null, own: null },
      }),
    }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button.tf-live")?.click(),
  },
  // A page's table (#2732, #2733): a running row's clock ticking, and the row left on a walk back picked and focused.
  {
    name: "TfBlockTable",
    source: "lib/tf/blocks/TfBlockTable.svelte",
    open: (target) => ({
      app: mount(TfBlockTable, {
        target,
        props: {
          block: {
            type: "table",
            columns: [{ label: "Took", kind: "duration", width: null }],
            rows: [{ key: "a", path: "transfer/a", cells: [{ type: "duration", seconds: 4, since: new Date().toISOString() }] }],
            empty: "Nothing.",
            no_match: null,
          },
          host: { hrefOf: () => "#", hrefOfPath: () => "#/page/a", place: null, viewState: null, act: () => {}, openRow: () => {}, leftRow: () => "a" },
        },
      }),
    }),
  },
  // A page's filters (#2734): the `/` key on the window, and the search's pause left running by words just typed.
  {
    name: "TfBlockFilters",
    source: "lib/tf/blocks/TfBlockFilters.svelte",
    open: (target) => ({
      app: mount(TfBlockFilters, {
        target,
        props: {
          block: {
            type: "filters",
            pills: [{ label: "Failed", key: "state", value: "failed", count: 1, tone: "err" }],
            search: { key: "q", label: "Find" },
            range: null,
            note: null,
          },
          place: { values: () => [], href: () => "#/page/a", go: () => {}, enter: () => {} },
        },
      }),
    }),
    exercise: (target) => {
      const box = target.querySelector<HTMLInputElement>("input")!;
      box.value = "ree";
      box.dispatchEvent(new Event("input", { bubbles: true }));
    },
  },
  // A detail's *Sync now* (#2107): its source's run, listened for on `sync:state`, which never ends here.
  {
    name: "TfDetailRefresh",
    source: "lib/tf/TfDetailRefresh.svelte",
    open: (target) => ({
      app: mount(TfDetailRefresh, {
        target,
        props: {
          detail: {
            row: { entity_id: "kuma:1", kind: "monitor", source_id: "kuma", title: "payout-api" },
            source: { id: "kuma", display_name: "Tidewater Kuma", adapter_kind: "kuma", enabled: true },
            refreshes: false,
            deleted_at: null,
          } as never,
          refresh: createDetailRefresh(refreshProbe({ hold: deferred }).ports),
          reread: () => {},
          page: true,
        },
      }),
    }),
    exercise: (target) => target.querySelector<HTMLButtonElement>("button")?.click(),
  },
  // A role view's *Sync now* (#2106), registered for ⌘R while drawn (#2156): its runs, listened for, which never end here.
  {
    name: "TfSyncNow",
    source: "lib/tf/TfSyncNow.svelte",
    open: (target) => {
      sourceRoles.take([{ id: "kuma", display_name: "Tidewater Kuma", enabled: true, roles: [{ role: "monitoring", reads: [] }], role_misses: [] }] as never);
      return {
        app: mount(TfSyncNow, {
          target,
          props: {
            sync: createRoleSyncs({
              syncRole: () => deferred([{ source_id: "kuma", run_id: 7 }]),
              syncNow: () => deferred(7),
              syncStatus: () => deferred([]),
              listen: () => deferred(() => {}),
            }).of("monitoring"),
          },
        }),
      };
    },
    exercise: (target) => target.querySelector<HTMLButtonElement>("button")?.click(),
  },
  // *Files changed* (#842): the deferred Files read and the viewed ticks, answering late.
  {
    name: "TfPrFiles",
    source: "lib/tf/pr/TfPrFiles.svelte",
    open: (target) => ({
      app: mount(TfPrFiles, {
        target,
        props: {
          prId: "gitea:tidewater/payout-service#142",
          entityView: () =>
            deferred({
              sections: [
                {
                  id: "files",
                  title: "Files",
                  count: 1,
                  deferred: false,
                  blocks: [{ type: "diff", files: [], truncated: false, commentable: null, gone: [] }],
                },
              ],
              actions: [],
            } as never),
          viewedFiles: () => deferred([]),
          setViewed: () => deferred([]),
          pending: createPendingComments(() => null),
        },
      }),
    }),
  },
  // The diff address (#2271): the repository's row and its compare, answering late.
  {
    name: "TfDiffPage",
    source: "lib/tf/diff/TfDiffPage.svelte",
    open: (target) => ({
      app: mount(TfDiffPage, {
        target,
        props: {
          repoId: "gitea:tidewater/payout-service",
          base: "main",
          head: "feature/x",
          ports: {
            getEntity: () => deferred({ row: { title: "tidewater/payout-service" } } as never),
            entityView: () => deferred({ sections: [], actions: [] } as never),
            rangeDiff: () => deferred({ files: [], truncated: false, range: null, read_at: "source" } as never),
          },
        },
      }),
    }),
  },
  // ⌘F's bar on a page with no box: on the ladder until it goes.
  {
    name: "TfFindBar",
    source: "lib/tf/TfFindBar.svelte",
    open: (target) => ({ app: mount(TfFindBar, { target, props: { root: () => target } }) }),
  },
  // The one diff component (#2266): a highlight job per file side, cancelled with it.
  {
    name: "TfDiffView",
    source: "lib/tf/diff/TfDiffView.svelte",
    open: (target) => ({
      app: mount(TfDiffView, {
        target,
        props: {
          files: [
            {
              path: "src/retry.rs",
              old_path: null,
              change: "modified",
              additions: 1,
              deletions: 0,
              hunks: [{ header: "@@ -0,0 +1 @@", lines: [{ kind: "add", old: null, new: 1, text: "fn retry() {}" }] }],
              truncated: false,
              threads: [],
            },
          ],
        },
      }),
    }),
  },
  // A rendered diff (#2279): asks the view for its sides; the view keeps them.
  {
    name: "TfDiffRendered",
    source: "lib/tf/diff/TfDiffRendered.svelte",
    open: (target) => ({
      app: mount(TfDiffRendered, {
        target,
        props: {
          plan: { renderer: { id: "markdown", name: "Markdown", patterns: ["*.md"], fences: [], input: "text", output: "html", diff: true }, sides: ["old", "new"] },
          path: "README.md",
          sides: ["old", "new"],
          sideOf: (side: "old" | "new") => ({ kind: "drawn", content: side === "old" ? "# Before" : "# After" }),
          load: () => {},
        },
      }),
    }),
  },
  {
    /** Monitors (#864): the roster, the unwatched list, the sources and the jobs' reach, answering late. */
    name: "TfMonitors",
    source: "lib/tf/monitors/TfMonitors.svelte",
    open: (target) => ({
      app: mount(TfMonitors, {
        target,
        props: {
          ready: true,
          rest: [],
          job: "PAY-231",
          ports: {
            monitorRoster: () => deferred([]),
            unmonitoredAssets: () => deferred([]),
            openAlerts: () => deferred([]),
            ackAlert: () => deferred({} as never),
            unackAlert: () => deferred({} as never),
            setMonitorHidden: () => deferred(false),
            submitWrite: () => deferred({ id: 1 } as never),
            getAsset: () => deferred({} as never),
            editAsset: () => deferred({} as never),
            getRoute: () => deferred({} as never),
            editRoute: () => deferred({} as never),
            listSources: () => deferred([sourceFacts("jira")]),
            listContexts: () => deferred([]),
            getEntity: () => deferred({ row: { entity_id: "jira:PAY-231", kind: "ticket" } } as never),
            jobReach: () => deferred([]),
            listen: () => deferred(() => {}),
            follower: () => ({ follow: () => () => {} }),
          },
        },
      }),
    }),
  },
  {
    /** Link sets (#866): the list's two reads, answering late. */
    name: "TfSets",
    source: "lib/tf/sets/TfSets.svelte",
    open: (target) => ({ app: mount(TfSets, { target, props: { ready: true, rest: [], ports: setPorts() } }) }),
  },
  {
    /** The set editor (#866): the set, the rule choices and each rule's count, answering late. */
    name: "TfSetEditor",
    source: "lib/tf/sets/TfSetEditor.svelte",
    open: (target) => ({
      app: mount(TfSetEditor, { target, props: { ready: true, id: "payout-stack", ports: setPorts() } }),
    }),
  },
  {
    /** The *Add…* picker (#866): its one read, answering late. */
    name: "TfSetPicker",
    source: "lib/tf/sets/TfSetPicker.svelte",
    open: (target) => ({
      app: mount(TfSetPicker, {
        target,
        props: {
          kind: "page",
          setName: "Payout stack",
          have: new Set<string>(),
          read: () => deferred([{ entity_id: "confluence:1", name: "PSP error codes", sub: "" }]),
          onadd: () => {},
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /** *Apply a link set…* (#869): its one read, answering late. */
    name: "TfApplySet",
    source: "lib/tf/job/TfApplySet.svelte",
    open: (target) => ({
      app: mount(TfApplySet, {
        target,
        props: {
          jobKey: "PAY-231",
          applied: new Set<string>(),
          read: () => deferred([]),
          layers: createLayers(),
          onapply: () => {},
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /** *Save as a link set…* (#869): the counts and the epic's title, answering late. */
    name: "TfSaveSet",
    source: "lib/tf/job/TfSaveSet.svelte",
    open: (target) => ({
      app: mount(TfSaveSet, {
        target,
        props: {
          ticket: { entity_id: "jira:PAY-231", source_id: "jira", path: "PAY-200", title: "Retry failed SEPA payouts" },
          links: [],
          ports: {
            linkSets: () => new Promise(() => {}),
            saveLinkSet: () => new Promise(() => {}),
            previewLinkSetRule: () => deferred([]),
            getEntity: () => new Promise(() => {}),
          },
          layers: createLayers(),
          onsaved: () => {},
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /** *Add a pattern…* (#868): its preview, answering late. */
    name: "TfSetPattern",
    source: "lib/tf/sets/TfSetPattern.svelte",
    open: (target) => ({
      app: mount(TfSetPattern, {
        target,
        props: {
          kind: "page",
          setName: "Payout stack",
          preview: () => deferred({ count: 0, matches: [], projects: [{ source_id: "wiki", key: "OPS", name: "OPS", path: [] }], refusal: null }),
          onadd: () => {},
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /**
     * Settings in the ticket-first shell (#830): the `sync:state` listener,
     * the 30 s clock and three reads behind a ready database, each late.
     */
    name: "TfSettings",
    source: "lib/tf/settings/TfSettings.svelte",
    open: (target) => ({
      app: mount(TfSettings, {
        target,
        props: { rest: [], job: null, ready: true, ports: settingsPorts(), layers: createLayers() },
      }),
    }),
  },
  {
    /** Settings › Notes and capture (#832): its one read lands after the unmount. */
    name: "TfNotesSection",
    source: "lib/tf/settings/TfNotesSection.svelte",
    open: (target) => ({
      app: mount(TfNotesSection, {
        target,
        props: {
          ports: {
            captureShortcut: () =>
              deferred<CaptureShortcut>({
                accelerator: null,
                refusal: null,
                shown: false,
                note_count: 0,
                last_note_at: null,
              }),
            setNotesShown: () => Promise.reject(new Error("no write in this test")),
            setCaptureShortcut: () => Promise.reject(new Error("no write in this test")),
            exportNotes: () => Promise.reject(new Error("no export in this test")),
            moveNotes: () => Promise.reject(new Error("no move in this test")),
            listSources: () => Promise.reject(new Error("no picker in this test")),
            listAdapters: () => Promise.reject(new Error("no picker in this test")),
            search: () => Promise.reject(new Error("no picker in this test")),
          },
        },
      }),
    }),
  },
  {
    /** A source's page (#830): its sync-runs read lands after the case opens. */
    name: "TfSourcePage",
    source: "lib/tf/settings/TfSourcePage.svelte",
    open: (target) => ({ app: mount(TfSourcePage, { target, props: sourcePageProps() }) }),
  },
  {
    /** *Boards and filters* (#878): its ticket views read lands after the unmount. */
    name: "TfBoardsAndFilters",
    source: "lib/tf/settings/TfBoardsAndFilters.svelte",
    open: (target) => ({
      app: mount(TfBoardsAndFilters, {
        target,
        props: {
          source: sourcePageProps().source,
          system: "Jira",
          ports: settingsPorts(),
          saving: false,
          finished: 0,
          onsave: () => Promise.resolve(null),
        },
      }),
    }),
  },
  {
    /** *Installed adapters* (#1209): its list read lands after the unmount. */
    name: "TfInstalledAdapters",
    source: "lib/tf/settings/TfInstalledAdapters.svelte",
    open: (target) => ({
      app: mount(TfInstalledAdapters, {
        target,
        props: { ports: settingsPorts(), layers: createLayers(), onremoved: () => {}, onchanged: () => {} },
      }),
    }),
  },
  {
    /** *Add a source* (#903): its adapters read lands after the unmount. */
    name: "TfAddSource",
    source: "lib/tf/settings/TfAddSource.svelte",
    open: (target) => ({
      app: mount(TfAddSource, {
        target,
        props: { ports: settingsPorts(), layers: createLayers(), onclose: () => {}, onsaved: () => {} },
      }),
    }),
  },
  {
    /** The credential prompt over a page (F-048): its reads land after the unmount. */
    name: "TfSecretPromptHost",
    source: "lib/tf/settings/TfSecretPromptHost.svelte",
    open: (target) => ({
      app: mount(TfSecretPromptHost, {
        target,
        props: { sourceId: "jira", layers: createLayers(), ports: settingsPorts() },
      }),
    }),
  },
  // The other Settings sections (#831): reads only, each landing late.
  sectionCase("TfTimeSection", "time"),
  sectionCase("TfNotificationsSection", "notifications"),
  sectionCase("TfStandupSection", "standup"),
  sectionCase("TfMonitoringSection", "monitoring"),
  // Settings › Docs (PR #2479, 2026-11-17): its spaces' read lands late.
  sectionCase("TfDocsSection", "docs"),
  // Settings › Search (the everything-search decisions, D13): its read lands late.
  sectionCase("TfSearchSection", "search"),
  sectionCase("TfBackupSection", "backup"),
  sectionCase("TfLogsSection", "logs"),
  sectionCase("TfPerformanceSection", "performance"),
  // Settings › Updates (ADR-0052): its notes' read.
  sectionCase("TfUpdatesSection", "updates"),
  {
    /**
     * The start screen's update line (ADR-0052): the effect that installs once a pressed download is ready. And
     * *Copy details* (ux28), which arms the timer that puts its word back while the copy answers late: a reader who
     * presses it and the window moves on before either is done.
     */
    name: "Booting",
    source: "lib/shell/Booting.svelte",
    open: (target) => ({
      app: mount(Booting, {
        target,
        props: {
          db: { state: "failed", message: "migration 102 failed", details: "details" },
          version: "3.2.9-ux28",
          demo: false,
          onretry: () => {},
          update: { state: null, check: () => deferred(undefined), download: () => deferred(undefined), install: () => deferred(undefined) },
          copy: () => deferred<void>(undefined),
        },
      }),
    }),
    exercise: (target) => {
      [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Copy details")?.click();
    },
  },
  sectionCase("TfRenderersSection", "renderers"),
  // Appearance's State colours (#2466): its read lands late.
  sectionCase("TfStateColours", "appearance"),
  // Settings › Fonts (2026-11-18; Appearance's Code font from 2026-11-16): the installed fonts' read lands late.
  sectionCase("TfFontRole", "fonts"),
  // Code colours' editor (ADR-0051): a rename's field is a panel on the layers until it ends.
  sectionCase("TfThemeEditor", ["appearance", "code-colours"], (target) => {
    ownThemeShown(target);
    [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Rename…")?.click();
    flushSync();
  }),
  // A swatch's panel: a panel on the layers and a press listener on the window while it is open.
  sectionCase("TfThemeSwatch", ["appearance", "code-colours"], (target) => {
    ownThemeShown(target);
    target.querySelector<HTMLButtonElement>("button.tf-thm-sw")?.click();
    flushSync();
  }),
  // Settings › Appearance › Theme (ADR-0055): a copy's rename is a panel on the layers until it ends.
  sectionCase("TfAppThemeEditor", ["appearance", "theme"], (target) => {
    ownThemeShown(target);
    [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Rename…")?.click();
    flushSync();
  }),
  // The preview's pick mode: a panel on the layers while it is on.
  sectionCase("TfAppThemePreview", ["appearance", "theme"], (target) => {
    flushSync();
    [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Pick from the preview")?.click();
    flushSync();
  }),
  {
    /** The keep plate (ADR-0055): its countdown's interval and its layer go with it, a theme on trial. */
    name: "TfThemeKeep",
    source: "lib/tf/TfThemeKeep.svelte",
    open: (target) => {
      const data = new Map<string, string>([["knobas.themes", JSON.stringify([{ id: "own-residue1", name: "Faint", kind: "light", app: { sheet: "#FAFAFA", ink: "#AAAAAA" }, syntax: {} }])]]);
      // The store's own 15 s timer is the store's, not the plate's: it runs on timers of its own here, so what is
      // counted is what the plate itself leaves.
      const storeTimers = { set: (() => 0) as unknown as typeof setTimeout, clear: (() => {}) as typeof clearTimeout, frame: () => 0 };
      const themes = createWindowThemes(() => ({ getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v), removeItem: (k: string) => void data.delete(k) }), () => null, storeTimers);
      themes.useAsIs("own-residue1");
      return { app: mount(TfThemeKeep, { target, props: { themes } }) };
    },
  },
  {
    /** An opening's chip (ux21): the window's press listeners go with it; a chip shown and answered. */
    name: "TfAck",
    source: "lib/tf/TfAck.svelte",
    open: (target) => ({ app: mount(TfAck, { target }) }),
    exercise: () => {
      window.dispatchEvent(new PointerEvent("pointerdown", { clientX: 200, clientY: 200 }));
      acknowledge("Opening in VS Code").settle();
      flushSync();
    },
  },
  {
    /** A source's site (ADR-0050): shown and hidden under a layer; its observer and its ⌘R go with the page. */
    name: "TfSite",
    source: "lib/tf/site/TfSite.svelte",
    open: (target) => {
      siteResidueStore.update({ ...SITE_STATUS });
      const layers = createLayers();
      const ports = { show: () => {}, hide: () => {}, open: () => {}, browse: () => {}, answer: () => Promise.resolve(null), measure: () => ({ top: 93, right: 0, bottom: 28, left: 0 }) };
      return { app: mount(TfSite, { target, props: { source: "wiki", visible: true, back: null, layers, ports, store: siteResidueStore } }) };
    },
    exercise: () => {
      siteResidueStore.update({ ...SITE_STATUS, title: "y", loading: true });
      flushSync();
    },
  },
  {
    /** A site's bar: the first Esc's cap, and the question's focus, gone with it. */
    name: "TfSiteBar",
    source: "lib/tf/site/TfSiteBar.svelte",
    open: (target) => {
      siteResidueStore.update({ ...SITE_STATUS });
      return { app: mount(TfSiteBar, { target, props: { source: "wiki", name: "Wiki", status: { ...SITE_STATUS }, setting: undefined, back: { hash: "#/inbox", name: "Inbox", opened: true }, store: siteResidueStore } }) };
    },
    exercise: () => {
      siteResidueStore.ask("wiki", { kind: "close" });
      flushSync();
      siteResidueStore.ask("wiki", null);
      flushSync();
    },
  },
  {
    /** What a site's rectangle says; the question's focus goes with it. */
    name: "TfSiteVeil",
    source: "lib/tf/site/TfSiteVeil.svelte",
    open: (target) => ({
      app: mount(TfSiteVeil, {
        target,
        props: { name: "Wiki", status: { ...SITE_STATUS, phase: "asks", asks_origin: "https://idp.example" }, setting: undefined, covered: false, onopen: () => {}, onbrowse: () => {}, oncontinue: () => {}, ondecline: () => {}, onreload: () => {} },
      }),
    }),
    exercise: () => flushSync(),
  },
  {
    /** The zoom's level as it changes (2026-11-16): a step shows it, and its timer to hide it goes with the plate. */
    name: "TfZoomLevel",
    source: "lib/tf/TfZoomLevel.svelte",
    open: (target) => ({ app: mount(TfZoomLevel, { target, props: { zoom: plateZoom } }) }),
    exercise: () => {
      plateZoom.step(1);
      flushSync();
    },
  },
  {
    /**
     * The write queue panel (#1425): a layer on the stack, and a title read
     * per monitor row, answering after the unmount.
     */
    name: "WriteQueue",
    source: "lib/shell/WriteQueue.svelte",
    open: (target) => ({
      app: mount(WriteQueuePanel, {
        target,
        props: {
          queue: {
            counts: { pending: 1, held: 0, refused: 0 },
            rows: [
              {
                id: 1, source_id: "kuma", entity_id: "kuma:8", op: "pause_monitor", payload: { PauseMonitor: { entity: "kuma:8" } },
                target_snapshot: null, state: "pending", wait_reason: null, detail: null, queued_at: "2026-08-29T11:57:00Z",
                attempted_at: null, attempts: 0, held_snapshot: null, settled_at: null, source_enabled: true,
              },
            ],
            error: null, answered: true, busy: false, flushing: false,
            refresh: () => Promise.resolve(), flush: () => Promise.resolve(), apply: () => Promise.resolve(),
            discard: () => Promise.resolve(), amend: () => Promise.resolve(true),
          },
          onclose: () => {},
          layers: createLayers(),
          nameOf: () => deferred("Payments API"),
        },
      }),
    }),
  },
  {
    /** The dialog registers a layer and moves focus while it is open (#830). */
    name: "TfDialog",
    source: "lib/tf/settings/TfDialog.svelte",
    open: (target) => ({ app: mount(TfSourcePage, { target, props: sourcePageProps() }) }),
    exercise: (target) => {
      [...target.querySelectorAll("button")].find((el) => el.textContent?.trim() === "Remove…")?.click();
    },
  },
  {
    /**
     * The new shell's Day tab (#827): its clock interval and the day's read,
     * `deferred` so the answer lands after the unmount.
     */
    name: "TfDay",
    source: "lib/tf/time/TfDay.svelte",
    open: (target) => ({
      app: mount(TfDay, {
        target,
        props: {
          day: "2026-08-22",
          timer: { current: null },
          ontimer: undefined,
          ports: {
            dayBlocks: () => deferred({ blocks: [], past_horizon: false, open: [] }),
            weekTimesheet: () => deferred({ days: [], rows: [], past_horizon: [] }),
            adHocBlock: () => Promise.reject(new Error("no offer in this test")),
          },
        },
      }),
    }),
  },
  {
    /**
     * The new shell's Week tab (#828): its clock interval and the week's read,
     * `deferred` so the answer lands after the unmount.
     */
    name: "TfWeek",
    source: "lib/tf/time/TfWeek.svelte",
    open: (target) => ({
      app: mount(TfWeek, {
        target,
        props: {
          week: "2026-08-22",
          timer: { current: null },
          ports: {
            weekTimesheet: () => deferred({ days: [], rows: [], past_horizon: [] }),
            pendingWrites: () => deferred([]),
          },
        },
      }),
    }),
  },
  {
    /**
     * The new shell's Standup tab (#829): the digest, the protocol and the
     * publish target, all `deferred`; nothing is followed until a write.
     */
    name: "TfStandup",
    source: "lib/tf/time/TfStandup.svelte",
    open: (target) => ({
      app: mount(TfStandup, {
        target,
        props: {
          ports: {
            standupDigest: () => deferred({ yesterday_day: null, yesterday: [], today: [], blockers: [], infrastructure: [] }),
            standupProtocol: () => deferred({ day: "2026-08-22", note_id: "note:p", page_title: "2026-08-22", publication: null, owed_tickets: [], changed_since: false, page_moved: false, again: null }),
            getNote: () => deferred({ note: { id: "note:p", title: "", body_md: "", created_at: "", updated_at: "" }, refs: [], links: [] }),
            standupPublishTarget: () => deferred(null),
            follower: { follow: () => () => {} },
          },
        },
      }),
    }),
  },
  {
    /**
     * A page's blocks (#859): a long table's rows drawn a piece a task (the
     * extremes pass, 2026-11-13), its one effect a timeout for the next piece,
     * cleared with it; nothing is read.
     */
    name: "TfDocBlocks",
    source: "lib/tf/docs/TfDocBlocks.svelte",
    open: (target) => ({
      app: mount(TfDocBlocks, {
        target,
        props: {
          blocks: [{ type: "table", rows: Array.from({ length: 200 }, (_, r) => [{ header: false, colspan: 1, rowspan: 1, blocks: [{ type: "paragraph", text: [{ type: "text", text: `row ${r}` }] }] }]) }] as never,
          entityId: "confluence:1",
          sourceName: "Confluence",
          webUrl: null,
          whole: false,
          onopen: () => {},
          oncopy: () => {},
        },
      }),
    }),
  },
  {
    /**
     * A page body by section (#862): its one effect closes the editor when
     * the page changes; nothing is read.
     */
    name: "TfDocBody",
    source: "lib/tf/docs/TfDocBody.svelte",
    open: (target) => ({
      app: mount(TfDocBody, {
        target,
        props: {
          blocks: [],
          entityId: "confluence:1",
          sourceName: "Confluence",
          webUrl: null,
          sections: [],
          editable: true,
          onopen: () => {},
          oncopy: () => {},
          onsave: () => new Promise<boolean>(() => {}),
        },
      }),
    }),
  },
  {
    /**
     * *New page* (#862): its effect picks the parent in the chosen space; the
     * dialog registers itself on the layer stack it is handed.
     */
    name: "TfNewPage",
    source: "lib/tf/docs/TfNewPage.svelte",
    open: (target) => ({
      app: mount(TfNewPage, {
        target,
        props: {
          tree: { spaces: [{ source_id: "c", source_name: "c", key: "ENG", name: null, pages: [{ entity_id: "c:1", title: "Home", parent: null }] }], last_read: null, for_you: [] },
          space: "c/ENG",
          parent: null,
          job: "PAY-231",
          sourceName: "Confluence",
          layers: createLayers(),
          onclose: () => {},
          oncreate: () => new Promise<boolean>(() => {}),
        },
      }),
    }),
  },
  {
    /**
     * The publish target's picker (#289): its effect asks `refused_writes`
     * about the chosen parent (#2053); an answer that lands after the
     * unmount must announce nothing.
     */
    name: "PublishTargetPicker",
    source: "lib/standup/PublishTargetPicker.svelte",
    open: (target) => ({
      app: mount(PublishTargetPicker, {
        target,
        props: {
          sources: [{ id: "c", name: "Confluence" }],
          value: { source_id: "c", parent: "c:1" },
          refusedWrites: () => deferred([]),
          onchange: () => {},
        },
      }),
    }),
  },
  {
    /**
     * Docs (#859): the tree read, then the page read and its visit, all
     * `deferred`; a page that lands after the unmount must arm nothing.
     */
    name: "TfDocs",
    source: "lib/tf/docs/TfDocs.svelte",
    open: (target) => ({
      app: mount(TfDocs, {
        target,
        props: {
          ready: true,
          rest: ["confluence:1"],
          job: null,
          ports: {
            docsTree: () => deferred({ spaces: [], last_read: null, for_you: [] }),
            docsPage: () =>
              deferred({
                entity_id: "confluence:1",
                source_id: "confluence",
                source_name: "Confluence",
                title: "Page",
                space: null,
                ancestors: [],
                editor: null,
                editor_name: null,
                updated_at: null,
                web_url: null,
                readable: true,
                version: null,
                labels: [],
                blocks: [],
                comments: [],
                sent_comments: [],
                me: [],
                sections: [],
                history: [],
                backlinks: [],
                work: [],
                writes: [],
                run_embeds: true,
              }),
            docsSearch: () => deferred(null),
            docsExportMarkdown: () => deferred({ file: "page.md", folder: "/d" }),
            docsEditSection: () => new Promise(() => {}),
            docsCreatePage: () => new Promise(() => {}),
            submitWrite: () => new Promise(() => {}),
            visitEntity: () => deferred(null),
            jobReach: () => deferred([]),
            // The page's row (#2136), landing after the unmount like the page.
            getEntity: () => deferred({ source: { id: "confluence", display_name: "Confluence", adapter_kind: "confluence", enabled: true }, refreshes: true, deleted_at: null } as never),
            openExternal: async () => {},
            copy: async () => {},
          },
        },
      }),
    }),
  },
  {
    name: "TfAssetTree",
    source: "lib/tf/asset-tree/TfAssetTree.svelte",
    open: (target) => ({ app: mount(TfAssetTree, { target, props: { head: "asset", rest: ["asset:postgres"] } }) }),
  },
  {
    /**
     * The Assets view (#428). Two effects -- the pane's read, keyed on the
     * address, and the columns', keyed on the layout that read produces --
     * `deferred` here, so both land after the unmount, which is what a reader
     * opening the Tree and moving straight on does.
     */
    name: "AssetsView",
    source: "lib/assets/AssetsView.svelte",
    open: (target) => ({
      app: mount(AssetsView, {
        target,
        props: {
          nav: createTestNav(),
          ports: {
            assetTree: () => deferred([]),
            getAsset: () => Promise.reject(new Error("nothing is selected in this test")),
            assetTypes: () => deferred([]),
          },
        },
      }),
    }),
  },
  {
    /**
     * The move picker (#429). One effect -- the level it is standing on --
     * and it re-reads on every step down, so a walk unmounted mid-step is the
     * case this covers.
     */
    name: "MoveDialog",
    source: "lib/assets/MoveDialog.svelte",
    open: (target) => ({
      app: mount(MoveDialog, {
        target,
        props: {
          asset: {
            id: "asset:postgres",
            parent_id: null,
            type_id: "container",
            type_label: "Container",
            monogram: "CT",
            name: "postgres",
            status: "none",
            environment: null,
            owner: null,
            has_children: false,
            health: "none",
            inside: "none",
            problems_inside: 0,
            linked_work: 0,
          },
          heldBy: [],
          tree: () => deferred([]),
          move: () => Promise.reject(new Error("no write in this test")),
          onclose: () => {},
          onmoved: () => {},
        },
      }),
    }),
  },
  {
    /**
     * An open monitor's *Link an asset…* (2026-11-19): *Move to…*'s picker, one effect -- the level it is standing on --
     * re-read on every step, so a walk unmounted mid-step is the case this covers too.
     */
    name: "LinkAssetDialog",
    source: "lib/assets/LinkAssetDialog.svelte",
    open: (target) => ({
      app: mount(LinkAssetDialog, {
        target,
        props: {
          monitor: { name: "jira" },
          watched: new Set<string>(),
          tree: () => deferred([]),
          link: () => Promise.reject(new Error("no write in this test")),
          onclose: () => {},
          onlinked: () => {},
          oncreate: () => {},
        },
      }),
    }),
  },
  {
    /**
     * The Import dialog's *land under* picker (#509).
     *
     * One effect, `MoveDialog`'s -- the level the picker is standing on -- and
     * it is **installed but idle** until an importer answers `landing_needed`,
     * which is what this case mounts into: the read is not in flight, and the
     * component must still leave nothing behind.
     *
     * **The in-flight picker is `MoveDialog`'s case, one entry up**, on the
     * same `latestRead` and the same effect; this case holds the *idle* dialog,
     * which is the state it spends its life in. Saying so rather than claiming
     * a state this mount does not reach: the harness mounts and unmounts, it
     * does not click, so nothing here drives the read.
     */
    name: "ImportDialog",
    source: "lib/assets/ImportDialog.svelte",
    open: (target) => ({
      app: mount(ImportDialog, {
        target,
        props: {
          preview: () => Promise.reject(new Error("no preview in this test")),
          apply: () => Promise.reject(new Error("no write in this test")),
          produce: () => Promise.reject(new Error("no importer in this test")),
          tree: () => deferred([]),
          onclose: () => {},
          onimported: () => {},
        },
      }),
    }),
  },
  {
    /**
     * The route editor (#432). One effect -- the level its target picker is
     * standing on -- and it re-reads on every step down, so a walk unmounted
     * mid-step is the case this covers, `MoveDialog`'s above for the picker
     * this one is built on.
     */
    name: "RouteDialog",
    source: "lib/assets/RouteDialog.svelte",
    open: (target) => ({
      app: mount(RouteDialog, {
        target,
        props: {
          asset: {
            id: "asset:traefik",
            parent_id: null,
            type_id: "reverse_proxy",
            type_label: "Reverse proxy",
            monogram: "RP",
            name: "traefik",
            status: "none",
            environment: null,
            owner: null,
            has_children: false,
            health: "none",
            inside: "none",
            problems_inside: 0,
            linked_work: 0,
          },
          heldBy: [],
          route: null,
          tree: () => deferred([]),
          create: () => Promise.reject(new Error("no write in this test")),
          edit: () => Promise.reject(new Error("no write in this test")),
          remove: () => Promise.reject(new Error("no write in this test")),
          onclose: () => {},
          onsaved: () => {},
          ondeleted: () => {},
        },
      }),
    }),
  },
  {
    /**
     * ⌘T's picker (#278). Its effect reads the recents, and the read is
     * `deferred` here — so the "unmounted while its reads are still in
     * flight" half is the case this component actually has: a reader who
     * presses `Esc` before `launcher_home` answers.
     */
    name: "TimerPicker",
    source: "lib/shell/TimerPicker.svelte",
    open: (target) => ({
      app: mount(TimerPicker, {
        target,
        props: {
          onpick: () => {},
          onclose: () => {},
          recent: () => deferred<EntityRow[]>([]),
          // The estate's browse is the picker's second read (#437), and it is
          // deferred for the reason the recents are: both land after the
          // unmount.
          estate: () => deferred(EMPTY_SEARCH),
        },
      }),
    }),
  },
  {
    name: "Launcher",
    source: "lib/launcher/Launcher.svelte",
    open: (target) => ({
      app: mount(Launcher, {
        target,
        props: {
          open: true,
          onnavigate: () => {},
          onclose: () => {},
          ontimer: undefined,
          ports: LAUNCHER_PORTS,
        },
      }),
    }),
    // A keystroke is what arms the debounce timer, and an unfired debounce is
    // the timer this component can most plausibly leave behind. A pass that
    // never typed would prove nothing about `dispose()`.
    exercise: (target) => {
      const input = target.querySelector("input");
      if (!input) return;
      input.value = "sep";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    },
  },
  {
    /**
     * The launcher's list: an answer longer than its first frame's share waits on a frame and then a task for the
     * rest (the one-letter pass, 2026-11-15), and a list taken away before either must leave neither.
     */
    name: "Results",
    source: "lib/launcher/Results.svelte",
    open: (target) => {
      const group = {
        kind: "ticket",
        label: "Ticket",
        plural: "Tickets",
        monogram: "TK",
        total: 30,
        hits: Array.from({ length: 30 }, (_, n) => ({
          entity_id: `jira:PAY-${n}`,
          kind: "ticket",
          source_id: "jira",
          updated_at: null,
          synced_at: "2026-08-25T11:56:00Z",
          path: null,
          state: null,
          title: `Payout ${n}`,
          rank: 1,
          snippet: [],
          excerpts: [],
        })),
      };
      return {
        app: mount(Results, {
          target,
          props: {
            response: { ...EMPTY_SEARCH, groups: [group], total: 30 },
            rows: group.hits.map((hit) => ({ kind: "hit" as const, id: `hit:ticket:${hit.entity_id}`, group, hit })),
            selected: 0,
            optionId: (index: number) => `option-${index}`,
            onopen: () => {},
            onhover: () => {},
          },
        }),
      };
    },
  },
  {
    name: "QueryBox",
    source: "lib/launcher/QueryBox.svelte",
    open: (target) => ({
      app: mount(QueryBox, {
        target,
        props: {
          value: "",
          placeholder: "Search",
          pending: false,
          footnote: "mirror",
          controls: "results",
          active: undefined,
          oninput: () => {},
          onkeydown: () => {},
          onclose: () => {},
        },
      }),
    }),
  },
  {
    /**
     * The three pickers that drive the launcher's `Session` (#1668). None has
     * a `$effect`; each is enrolled because a `Session` owns a debounce
     * timer, and a keystroke left unfired at a close is the timer it can
     * leave behind. `exercise` types so there is one to leave.
     */
    name: "LinkDialog",
    source: "lib/detail/LinkDialog.svelte",
    open: (target) => ({
      app: mount(LinkDialog, {
        target,
        props: { fromId: "mock:PAY-231", fromTitle: "Retry failed SEPA payouts", onclose: () => {}, oncreated: () => {} },
      }),
    }),
    exercise: (target) => typeInto(target, 'input[placeholder="Search everything"]'),
  },
  {
    name: "TfLinkTo",
    source: "lib/tf/job/TfLinkTo.svelte",
    open: (target) => ({
      app: mount(TfLinkTo, {
        target,
        props: {
          jobKey: "PAY-231",
          entityId: "mock:PAY-231",
          ports: { ...LAUNCHER_PORTS, createLink: () => new Promise(() => {}) },
          layers: createLayers(),
          onclose: () => {},
          onlinked: () => {},
        },
      }),
    }),
    exercise: (target) => typeInto(target, 'input[aria-label="Search for a ticket, PR, build, page, asset"]'),
  },
  {
    name: "TfBlockDialog",
    source: "lib/tf/time/TfBlockDialog.svelte",
    open: (target) => ({
      app: mount(TfBlockDialog, {
        target,
        props: {
          mode: "add",
          from: "09:00",
          to: "10:00",
          target: null,
          span: null,
          refusal: null,
          layers: createLayers(),
          ports: LAUNCHER_PORTS,
          onsave: () => {},
          ondelete: () => {},
          onclose: () => {},
        },
      }),
    }),
    exercise: (target) => typeInto(target, 'input[aria-label="Search for a ticket"]'),
  },
  {
    /** Passwords (ADR-0056): its one read and the open entry's record, answering late. */
    name: "TfPasswords",
    source: "lib/tf/passwords/TfPasswords.svelte",
    open: (target) => ({ app: mount(TfPasswords, { target, props: { ready: true, rest: [], ports: passwordPorts() } }) }),
  },
  {
    /** An entry's one-time code (ADR-0056): asked at open and again at the period's turn, a timer it must not leave behind. */
    name: "TfPwCode",
    source: "lib/tf/passwords/TfPwCode.svelte",
    open: (target) => ({
      app: mount(TfPwCode, {
        target,
        props: {
          entry: { id: "pw:e1", comment: { read: false, modify: false } } as never,
          word: "the password manager",
          ports: passwordPorts() as never,
        },
      }),
    }),
  },
  {
    /** The comb (ADR-0056): registered with the page's one ticker while drawn, and let go when unmounted. */
    name: "TfPwComb",
    source: "lib/tf/passwords/TfPwComb.svelte",
    open: (target) => ({ app: mount(TfPwComb, { target, props: { until: Date.now() + 30_000 } }) }),
  },
  {
    /** An attachment in the viewer (step 9a): its live read answering late, dropped on close. */
    name: "TfPwFile",
    source: "lib/tf/passwords/TfPwFile.svelte",
    open: (target) => ({
      app: mount(TfPwFile, {
        target,
        props: {
          entityId: "pw:e1", file: { id: "a1", name: "wg-hub.conf", size: 612 }, word: "the password manager", entryTitle: "wg hub",
          ports: passwordPorts() as never, onsave: () => {}, onclose: () => {},
        },
      }),
    }),
  },
  {
    /** A write dialog (ADR-0056): its generator's first value, and a write answering late. */
    name: "TfPwWrite",
    source: "lib/tf/passwords/TfPwWrite.svelte",
    open: (target) => {
      const offers = { one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: false, access_requests: false, marks_protected_fields: false, writes: ["create_entry" as const], otp_formats: [] };
      const source = { id: "pw", name: "Team passwords", account: "mara", by_hand: true, synced_at: null, down_at: null, never_synced: false, offers, skipped_root: null, adapter_name: "Pleasant Password Server", web: { entry: true, folder: true } };
      const m = passwordModel({ sources: [source], folders: [{ id: "pw:f1", source: 0, parent: null, name: "Payments", comment_read: false, can_add: true }], entries: [], recent: [] });
      return {
        app: mount(TfPwWrite, {
          target,
          props: { kind: "new", source, m, timedTicket: null, send: () => deferred({ kind: "unreachable", message: "" } as never), copySecret: async () => {}, onclose: () => {}, ondone: () => {} },
        }),
      };
    },
  },
  {
    /** A password source's Settings section (ADR-0056): its counts, answering late. */
    name: "TfPasswordsSection",
    source: "lib/tf/settings/TfPasswordsSection.svelte",
    open: (target) => ({
      app: mount(TfPasswordsSection, {
        target,
        props: {
          sourceId: "pw",
          name: "Team passwords",
          account: "mara",
          offers: { one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: false, access_requests: false, marks_protected_fields: false, writes: [], otp_formats: [] },
          synced: true,
          facts: () => deferred({ entries: 1, folders: 1, formats: [["keepass", 1]] } as never),
        },
      }),
    }),
  },
  {
    /** Per-source Link handoff Settings section (ADR-0061): its setting and Firefox host status, answering late. */
    name: "TfLinkHandoffSection",
    source: "lib/tf/settings/TfLinkHandoffSection.svelte",
    open: (target) => ({
      app: mount(TfLinkHandoffSection, {
        target,
        props: {
          source: "jira",
          name: "Tidewater Jira",
          openInside: false,
        },
      }),
    }),
  },
  {
    // A source's keep times (#2752): its read answers late.
    name: "TfKeepsSection",
    source: "lib/tf/settings/TfKeepsSection.svelte",
    open: (target) => ({
      app: mount(TfKeepsSection, {
        target,
        props: {
          source: "yard",
          name: "Harbour yard",
          ports: {
            read: () => deferred([{ kind: "transfer", plural: "Transfers", states: [{ value: "done", tone: "ok", suggested: "1d", keep: null }] }]),
            save: () => deferred([]),
          },
        },
      }),
    }),
  },
  {
    // *Keep finished…* on a lane (#2753): its read answers late.
    name: "TfKeepDialog",
    source: "lib/tf/adapter-page/TfKeepDialog.svelte",
    open: (target) => ({
      app: mount(TfKeepDialog, {
        target,
        props: {
          source: "yard",
          parent: "yard:lane-reefer",
          label: "Reefer lane",
          onclose: () => {},
          ports: {
            read: () =>
              deferred([
                {
                  kind: "transfer",
                  plural: "Transfers",
                  group_label: "Flow",
                  scopes: [{ group: null, states: [{ value: "done", tone: "ok", keep: null, inherited: "1d", from: "adapter" }] }],
                },
              ]),
            save: () => deferred([]),
          },
        },
      }),
    }),
  },
];

afterEach(() => {
  pending.length = 0;
  document.body.replaceChildren();
});

test.each(CASES.map((entry) => [entry.name, entry] as const))(
  "%s leaves nothing behind after it has been used",
  async (_name, entry) => {
    const track = trackResidue();
    try {
      const target = document.createElement("div");
      document.body.append(target);
      const { app } = entry.open(target);
      flushSync();

      entry.exercise?.(target);
      flushSync();
      // Everything it asked for arrives while it is still mounted.
      land();
      await track.settle();
      flushSync();
      // ...and whatever that started (a coalescing window, say) is now open.
      land();
      flushSync();

      unmount(app);
      target.remove();
      await track.settle();

      expect(track.residue()).toEqual({ listeners: [], timers: [] });
    } finally {
      track.stop();
    }
  },
);

test.each(CASES.map((entry) => [entry.name, entry] as const))(
  "%s leaves nothing behind when it is unmounted mid-flight",
  async (_name, entry) => {
    const track = trackResidue();
    try {
      const target = document.createElement("div");
      document.body.append(target);
      const { app } = entry.open(target);
      flushSync();

      // Gone before a single answer has come back. `listen` is itself an
      // `invoke`, so this is not a contrived ordering — it is the one a
      // navigation during bring-up produces.
      unmount(app);
      target.remove();

      land();
      await track.settle();
      land();
      await track.settle();

      expect(track.residue()).toEqual({ listeners: [], timers: [] });
    } finally {
      track.stop();
    }
  },
);

/**
 * **Unmounted between answers**, which is the window the two passes above leave
 * open between them.
 *
 * The first lands every answer before the unmount, so a subscription is always
 * stored in time; the second unmounts before any answer lands, so bring-up
 * returns at its own `disposed` guard and installs nothing at all. Neither ever
 * has a subscription **in flight past the teardown** — which is exactly where
 * `App.svelte`'s `capture:open-note` listener leaked on 2026-09-08: an
 * `await listen(...)` in the middle of the block pushed the line that stores
 * the unlisten, and the lifecycle's own `db:state` behind it, to the far side
 * of the unmount.
 *
 * That leak was found by this file, but only as **one red in six** runs of a
 * loaded `just check`; it passed alone every time, and four unloaded gates on
 * the merge head with the bug put back were green. Nothing on the branch would
 * have failed if somebody restored the `await`. This pass fails it on every
 * run, naming the same two listeners.
 */
test.each(CASES.map((entry) => [entry.name, entry] as const))(
  "%s leaves nothing behind when it is unmounted between answers",
  async (_name, entry) => {
    const track = trackResidue();
    try {
      const target = document.createElement("div");
      document.body.append(target);
      const { app } = entry.open(target);
      flushSync();

      // One round of answers: enough for bring-up to be past its guard and to
      // have issued what it issues, not enough for any of it to be back.
      land();
      await track.settle();
      flushSync();

      unmount(app);
      target.remove();

      // And now the rest arrives, with nothing left to hold it.
      land();
      await track.settle();
      land();
      await track.settle();

      expect(track.residue()).toEqual({ listeners: [], timers: [] });
    } finally {
      track.stop();
    }
  },
);

/**
 * The tracker reports a leak — or every assertion above is vacuous.
 *
 * This is the instrument's own calibration, and it is not ceremony: replacing
 * `residue()` with `{ listeners: [], timers: [] }` left the whole suite green
 * until this existed. A net that cannot be shown to catch anything is not
 * evidence that there was nothing to catch.
 */
test("the tracker sees what is left behind, and stops seeing it when it is cleaned up", async () => {
  const before = globalThis.setTimeout;
  const track = trackResidue();
  try {
    const leak = () => {};
    window.addEventListener("pointerdown", leak, true);
    const timeout = setTimeout(() => {}, 60_000);
    const interval = setInterval(() => {}, 60_000);

    // A timer that has already *fired* is not residue -- only one still armed
    // when its owner is gone is, which is what the wrapper's self-removal is
    // for. Nothing below would notice if it stopped working.
    let fired = false;
    setTimeout(() => {
      fired = true;
    }, 0);
    await track.settle();
    expect(fired, "the wrapper swallowed the callback").toBe(true);

    expect(track.residue()).toEqual({
      listeners: ["pointerdown (capture) on window"],
      timers: ["setInterval", "setTimeout"],
    });

    // A null listener is a no-op in the DOM, and recording one would make the
    // tracker cry leak over a component that installed nothing. Over-reporting
    // is the cheaper failure but not a harmless one: a net that raises false
    // alarms is a net people start ignoring.
    // Cast because the DOM *spec* accepts a null callback (and treats it as a
    // no-op) while TypeScript's lib types do not. The tracker still has to
    // survive it, because a null is what an optional handler evaluates to.
    window.addEventListener("pointerdown", null as unknown as EventListener);
    expect(track.residue().listeners).toEqual(["pointerdown (capture) on window"]);

    // The capture flag is part of the identity: a bubble-phase remove does not
    // balance a capture-phase add, and reporting that it did would hide the
    // exact shape of this stream's first finding.
    window.removeEventListener("pointerdown", leak);
    expect(track.residue().listeners).toEqual(["pointerdown (capture) on window"]);

    window.removeEventListener("pointerdown", leak, true);
    clearTimeout(timeout);
    clearInterval(interval);
    expect(track.residue()).toEqual({ listeners: [], timers: [] });
  } finally {
    track.stop();
  }

  // ...and the globals are the ones it found. A tracker left installed would
  // count the next test file's timers as this one's.
  expect(globalThis.setTimeout).toBe(before);
});

test("a frame asked for and never drawn is left behind, one called off is not, and jsdom's own frame clock is not counted (#2569b)", async () => {
  const track = trackResidue();
  try {
    const kept = requestAnimationFrame(() => {});
    const dropped = requestAnimationFrame(() => {});
    cancelAnimationFrame(dropped);
    expect(track.residue().timers).toEqual(["requestAnimationFrame"]);
    cancelAnimationFrame(kept);
    expect(track.residue().timers).toEqual([]);
    // Drawn, it is gone too.
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    expect(track.residue().timers).toEqual([]);
  } finally {
    track.stop();
  }
});

/**
 * A removal with a **different function reference** balances nothing.
 *
 * This is the hole the first version of the tracker had, and it is the one
 * that matters most: the DOM matches a removal on identity, so an inline
 * arrow in both the add and the remove — the ordinary form of the mistake —
 * leaves the listener attached while a *counting* tracker reports clean. That
 * is finding 1's exact bug walking straight through the net built to catch it.
 *
 * The assertion is tied to the ground truth rather than to the bookkeeping:
 * after the mismatched removal the listener is **still called**, and the
 * tracker has to agree with that, not with the count of calls made.
 */
test("a removal with a different function reference does not balance the add", async () => {
  const track = trackResidue();
  try {
    let fired = 0;
    const real = () => {
      fired += 1;
    };
    window.addEventListener("pointerdown", real, true);

    // The classic mistake, spelled the way a component spells it.
    window.removeEventListener("pointerdown", () => {}, true);
    await track.settle();

    window.dispatchEvent(new Event("pointerdown"));
    expect(fired, "the listener is still attached — that is the leak").toBe(1);
    expect(track.residue().listeners).toEqual(["pointerdown (capture) on window"]);

    // ...and the tracker stops seeing it only when it is genuinely gone.
    window.removeEventListener("pointerdown", real, true);
    window.dispatchEvent(new Event("pointerdown"));
    expect(fired).toBe(1);
    expect(track.residue().listeners).toEqual([]);
  } finally {
    track.stop();
  }
});

/**
 * A `removeEventListener` for something never added cannot pay for a real leak.
 *
 * The DOM treats such a call as a no-op, and so must the tracker: paying for
 * it would mean the *next* genuine add on that type balanced out and a real
 * leak was reported as clean. Since listeners are held by identity this now
 * holds by construction — deleting from a `Set` that does not contain the
 * value changes nothing — but the property is worth a test of its own rather
 * than an argument about the data structure, because the data structure is
 * what a future edit changes.
 */
test("an unmatched remove does not pay for a later leak", async () => {
  const track = trackResidue();
  try {
    const never = () => {};
    window.removeEventListener("pointerdown", never, true);

    const leak = () => {};
    window.addEventListener("pointerdown", leak, true);
    await track.settle();

    expect(track.residue().listeners).toEqual(["pointerdown (capture) on window"]);

    window.removeEventListener("pointerdown", leak, true);
  } finally {
    track.stop();
  }
});

/**
 * The table covers every component that installs anything.
 *
 * Without this, the suite above is a statement about eight components rather
 * than about the class, and the ninth — written next week, with a `listen` in
 * it — is caught by whoever reviews it or by nobody. Growing the table is
 * allowed; growing the codebase past it without noticing is not.
 */
test("every component with an effect or a launcher Session is in the table", () => {
  const root = join(process.cwd(), "src") + "/";
  const enrolled: string[] = [];

  const walk = (dir: string) => {
    for (const item of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, item.name);
      if (item.isDirectory()) {
        walk(path);
      } else if (item.name.endsWith(".svelte") && !item.name.endsWith(".fixture.svelte")) {
        // A `Session` is enrolled with or without an effect (#1668): it owns
        // a debounce timer, and only an unmount cleanup cancels it.
        const text = readFileSync(path, "utf8");
        if (text.includes("$effect(") || text.includes("new Session(")) {
          enrolled.push(path.slice(root.length));
        }
      }
    }
  };
  // The whole of `src/`, not just `lib/`: `App.svelte` sits at the root and it
  // holds the longest-lived subscriptions in the window (the keys,
  // and `source:health`). Scanning only `lib/` meant the one component whose
  // teardown matters most was the one component this guard could not see.
  walk(root);

  expect(enrolled.length, "no components were scanned at all").toBeGreaterThan(0);
  const covered = new Set(CASES.map((entry) => entry.source));
  expect(enrolled.filter((file) => !covered.has(file)).sort()).toEqual([]);
});
