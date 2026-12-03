/**
 * The window's own wiring — the handful of things only the root does.
 *
 * `App.svelte` had no test of its own, and the review found two bugs living in
 * exactly that gap. Both are the same shape: a subscription or a read issued at
 * mount, at a moment when the thing it talks to cannot answer yet, with the
 * failure swallowed.
 *
 * 1. **The credential-health seed.** `credential_health` goes through
 *    `crate::sources::state()`, which rejects with `not_ready` for the whole of
 *    bring-up. Seeding at mount threw its one reading away, and because the
 *    scheduler emits `source:health` *on a change only*, a steady install where
 *    every source is `ok` never got a second chance.
 * 2. **The demo load's handoff.** `demo_load` emits no `source:health`, so a
 *    load that did not reseed left the shell never having heard of the
 *    source it configured. (This was the first-run wizard's handoff until
 *    ux31 removed the wizard; *Load the Tidewater dataset* now stands in
 *    Tickets' zero-source state.)
 *
 * Both are pinned here against the *lifecycle*, because "when the database is
 * ready" is the whole of what was wrong. The exception is the health test that
 * holds `credential_health` open while an event lands (#148): a race *inside*
 * the seed's own duration.
 *
 * Since #881 the window draws the ticket-first shell and nothing else; the
 * rooms UI's own wiring (rooms, the switcher, its foreground ladder) went with
 * it.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { AppStatus } from "./lib/ipc/app";
import type {
  ActivityRow,
  EntityDetail,
  InboxCategory,
  InboxEntry,
  NoteDetail,
  NotificationDraft,
} from "./lib/ipc/entity";
import type { CredentialHealth } from "./lib/ipc/sources";
import { until, waitFor } from "./lib/shell/test-wait";
import { landing, missingFrom, type DriverLanding } from "./lib/shell/test-witness";

/** Readings `credential_health` hands back, and how many times it was asked. */
let healthRows: CredentialHealth[] = [];
let healthCalls = 0;
/**
 * Answers `credential_health` by hand, when a test needs the seed *in flight*
 * rather than answered. `healthRows` cannot express that: it is read at
 * resolution time, and the mock below resolves at once.
 */
let answerHealth: (() => Promise<CredentialHealth[]>) | null = null;

/** What `app_status` says the database is doing. Flipped by a test mid-run. */
let dbReady = false;

/** Whether this is the `--demo` profile, which offers the Tidewater fixture while it has no source. */
let demoProfile = false;
/** How many times `demo_load` was asked. */
let demoLoads = 0;

function status(): AppStatus {
  return {
    db: dbReady ? { state: "ready", detail: null } : { state: "starting", detail: null },
    app_version: "0.0.0-test",
    demo: demoProfile,
  } as AppStatus;
}

vi.mock("./lib/ipc/app", () => ({
  appStatus: () => Promise.resolve(status()),
  frontendReady: () => Promise.resolve(undefined),
  retryDatabase: () => Promise.resolve(undefined),
  ping: () => Promise.resolve("pong"),
  pagesKeptOpen: () => Promise.resolve(5),
  setPagesKeptOpen: (count: number) => Promise.resolve(count),
  smoothScrolling: () => Promise.resolve(true),
  setSmoothScrolling: (on: boolean) => Promise.resolve(on),
  diffPipelines: () => Promise.resolve(true),
  setDiffPipelines: (on: boolean) => Promise.resolve(on),
  userRenderers: () => Promise.resolve([]),
  rendererDefaults: () => Promise.resolve([]),
  setRendererDefaults: (list: unknown[]) => Promise.resolve(list),
  namedPipelines: () => Promise.resolve([]),
  setNamedPipelines: (list: unknown[]) => Promise.resolve(list),
  commandSteps: () => Promise.resolve([]),
  setCommandSteps: (list: unknown[]) => Promise.resolve(list),
  folderRenderers: () => Promise.resolve([]),
  setFolderRenderers: (list: unknown[]) => Promise.resolve(list),
  folderRender: () => new Promise(() => {}),
  folderRenderStop: () => Promise.resolve(undefined),
  folderRenderLeave: () => Promise.resolve(undefined),
  folderRenderOutput: () => Promise.resolve(new Uint8Array()),
  folderRenderFrame: () => Promise.resolve(""),
  folderRenderMarks: () => Promise.resolve([]),
}));

vi.mock("./lib/ipc/sources", () => ({
  credentialHealth: () => {
    healthCalls += 1;
    if (answerHealth) return answerHealth();
    return Promise.resolve(healthRows);
  },
  listSources: () => Promise.resolve([]),
  listAdapters: () => Promise.resolve([]),
  listInstalledAdapters: () => Promise.resolve([]),
  syncStatus: () => Promise.resolve([]),
  listSyncRuns: () => Promise.resolve([]),
  dbStats: () =>
    Promise.resolve({
      db_bytes: 0,
      entity_count: 0,
      item_count: 0,
      per_source: [],
      oldest_synced_at: null,
      newest_synced_at: null,
    }),
  syncNow: () => Promise.resolve(1),
  syncAll: () => Promise.resolve([]),
  deleteSource: () => Promise.resolve(undefined),
  addSource: () => Promise.resolve(undefined),
  testSource: () => Promise.resolve({ ok: true }),
  setSourceSecret: () => Promise.resolve(undefined),
  reindexFts: () => Promise.resolve(undefined),
  demoLoad: () => {
    demoLoads += 1;
    return Promise.resolve({ source_id: "mock", upserted: 0, deleted: 0, swept: 0, cursor: "" });
  },
  // Settings › Backup reads it for the share export's *State colours* tick (#2469).
  stateColours: () => Promise.resolve([]),
  // The adapter pages (#2726): none installed, so no page is read.
  installedPages: () => Promise.resolve([]),
  setPageHidden: () => Promise.resolve(false),
  pageCounts: () => Promise.resolve([]),
  countedOnNav: () => Promise.resolve(true),
  setCountedOnNav: (_id: string, on: unknown) => Promise.resolve(on),
  pageView: () => Promise.resolve(null),
  pageHeld: () => Promise.resolve(null),
  pageRail: () => Promise.resolve(null),
  pageRailDrawn: () => Promise.resolve(null),
  pageOlder: () => Promise.resolve(null),
  pageRows: () => Promise.resolve(null),
  pageCatchUp: () => Promise.resolve({ asked: [], run_in_flight: false }),
  pagePace: () => Promise.resolve(null),
  setPagePace: (_id: string, pace: unknown) => Promise.resolve(pace),
  // A source's keep times (#2752): its adapter has no expiring kind here.
  sourceKeeps: () => Promise.resolve([]),
  setSourceKeep: () => Promise.resolve([]),
  parentKeeps: () => Promise.resolve([]),
  setParentKeep: () => Promise.resolve([]),
  pageAsksFirst: () => Promise.resolve(false),
  setPageAsksFirst: (_id: string, on: unknown) => Promise.resolve(on),
}));

vi.mock("./lib/ipc/entity", () => ({
  // A read ahead of a press (`tf/repo/hover-reads.ts`): nothing is pressed here.
  readViewAhead: () => Promise.resolve(null),
  // What a capture would attach (#503): the main window records its foreground
  // here whenever it changes. Recorded, because this file is the only place
  // the shell's own answer can be read.
  recordCaptureContext: (context: string | null, foreground: string | null) => {
    captureRecords.push({ context, foreground });
    return Promise.resolve();
  },
  submitWrite: () => Promise.reject(new Error("no write in this test")),
  // The rest of the module the shell's pages import at module scope: a mock
  // short of an export throws at the call rather than failing as a missing
  // feature, so each answers empty or refuses.
  getNote: (noteId: string) =>
    noteShownHere && noteAnswer?.note.id === noteId
      ? Promise.resolve(noteAnswer)
      : noteShownHere && noteId === "note:0f2c1a"
      ? Promise.resolve({
          note: { id: noteId, title: "Retry backoff, thinking aloud", body_md: "Jitter it.", created_at: "", updated_at: "" },
          refs: [],
          links: [],
        })
      : Promise.reject(new Error("no note in this test")),
  saveNote: () => Promise.reject(new Error("no note is saved in this test")),
  // Settings › Checkouts and Open in… on a fresh install: no root, no applications (#1968).
  checkoutSettings: () =>
    Promise.resolve({ clones_root: null, git: { status: "no_git" }, default_application: null, applications: [] }),
  // Its pull request worktrees (#2285): none.
  pullRequestWorktrees: () => Promise.resolve([]),
  removePullRequestWorktree: () => Promise.reject(new Error("no worktree is removed in this test")),
  // The ticket page's attachment previews and download (#2405): nothing fetched here.
  attachmentBytes: () => Promise.reject(new Error("no attachment is read in this test")),
  downloadAttachment: () => Promise.reject(new Error("no attachment is downloaded in this test")),
  captureShortcut: () =>
    Promise.resolve({ accelerator: null, refusal: null, shown: noteShownHere, note_count: 0, last_note_at: null }),
  setCaptureShortcut: () => Promise.reject(new Error("no shortcut is set in this test")),
  unlink: () => Promise.reject(new Error("no unlink in this test")),
  listContexts: () => Promise.resolve([]),
  listProjects: () => Promise.resolve([]),
  promoteContext: () => Promise.reject(new Error("no promotion in this test")),
  listEntities: () => Promise.resolve({ rows: [], total: 0 }),
  entityView: () => Promise.resolve(null),
  // The job page's other reads (#886): refused, so it draws the ticket and nothing more.
  createLink: () => Promise.reject(new Error("no createLink in this test")),
  entityCheckout: () => Promise.reject(new Error("no entityCheckout in this test")),
  entityThread: () => Promise.reject(new Error("no entityThread in this test")),
  jobReach: () => Promise.reject(new Error("no jobReach in this test")),
  openCheckout: () => Promise.reject(new Error("no openCheckout in this test")),
  reachableTransitions: () => Promise.reject(new Error("no reachableTransitions in this test")),
  // A ticket's fields (ADR-0054): no source here offers edits.
  ticketFields: () => Promise.resolve(null),
  fieldOptions: () => Promise.resolve(null),
  roomSuggestions: () => Promise.reject(new Error("no roomSuggestions in this test")),
  visitEntity: () => Promise.reject(new Error("no visitEntity in this test")),
  getEntity: (entityId: string) =>
    entityAnswer?.row.entity_id === entityId
      ? Promise.resolve(entityAnswer)
      : Promise.reject({ code: "not_found", message: "no such entity" }),
  // What many ids are (the query audit): the one entity this test holds, as `getEntity` answers it.
  entityBriefs: (ids: string[]) =>
    Promise.resolve(entityAnswer !== null && ids.includes(entityAnswer.row.entity_id) ? [entityAnswer.row] : []),
  batchedBrief: () => () => Promise.resolve(null),
  cardReads: () => Promise.reject(new Error("no cardReads in this test")),
  miniBoard: () => Promise.resolve({ columns: [], sources: [] }),
  // The share export's link-set tick, read when Settings › Backup and export draws (#1469).
  linkSets: () => Promise.resolve([]),
  // The inbox (#45), which the notifier is fed from (#290). Answered rather
  // than left undefined: a stream that always fails can never witness an item
  // arriving.
  inboxItems: (shelf: string) => Promise.resolve(shelf === "stream" ? inboxRows : []),
  inboxCount: () => Promise.resolve(inboxRows.length),
  inboxShelves: () => Promise.resolve({ stream: inboxRows, snoozed: [], count: inboxRows.length }),
  snoozeInboxItem: () => Promise.reject(new Error("no snooze in this test")),
  completeInboxItem: () => Promise.reject(new Error("no answer in this test")),
  // Which kinds may raise a desktop notification (#290).
  notificationKinds: () => Promise.resolve(notifyKinds),
  setNotificationKinds: () => Promise.reject(new Error("no settings write in this test")),
  // The send itself (#339): knobas' own command, not the plugin's.
  notify: (draft: NotificationDraft) => {
    notified.push(draft);
    return Promise.resolve();
  },
}));

/** The stream `inbox_items` answers. Mutable: an item arrives mid-session. */
let inboxRows: InboxEntry[] = [];
/** Which kinds `notification_kinds` says are switched on (#290). */
let notifyKinds: InboxCategory[] = [];
/** Every draft the `notify` command was handed, in order (#290, #339). */
let notified: NotificationDraft[] = [];

// The plugin is the permission's only (#339): the send is the `notify`
// command above and the click is the `notification:clicked` event.
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: () => Promise.resolve(true),
  requestPermission: () => Promise.resolve("granted"),
}));

/** What the timer commands were asked to do, in order (#278). */
let timerStarts: unknown[] = [];
/** The stored context each of those starts carried (#281); always `null` now. */
let timerRooms: (string | null)[] = [];
let timerStops = 0;
/** Every pair the shell recorded for a capture (#503), in order. */
let captureRecords: { context: string | null; foreground: string | null }[] = [];
/** How many capture records existed when the dev bridge was installed (#1673); `null` until it was. */
let recordsAtInstall: number | null = null;
vi.mock("./lib/shell/dev/fake-tauri", () => ({
  installIfRequested: () => {
    recordsAtInstall = captureRecords.length;
  },
}));
/** What `currentTimer` answers on bring-up — set by a test that needs one running. */
let timerRunning: unknown = null;
/** What `get_entity` answers for its own id (the job page's read, #886); others are `not_found`. */
let entityAnswer: EntityDetail | null = null;
/** *Show notes and quick capture* (D10), and with it the one note `get_note` answers (#1504). */
let noteShownHere = false;
/** A note `get_note` answers for its own id while notes are shown, besides the one above. */
let noteAnswer: NoteDetail | null = null;
/** The block `stopTimer` closes. */
let timerClosed: unknown = null;
/** Every `worklog_draft` the shell asked for, in order (#280). */
let draftAsks: { entityId: string; day: string; offsetMinutes: number }[] = [];
/** What `worklog_draft` answers; `null`, the ordinary answer, unless a test drafts. */
let draftAnswer: unknown = null;
/** What `day_blocks` answers: no blocks, unless a test draws a day (#827). */
let dayAnswer: unknown[] = [];

vi.mock("./lib/ipc/time", () => ({
  currentTimer: () => Promise.resolve(timerRunning),
  startTimer: (target: unknown, inRoom: string | null) => {
    timerStarts.push(target);
    timerRooms.push(inRoom);
    return Promise.resolve({
      target,
      started_at: "2026-09-03T09:00:00Z",
      last_heartbeat: "2026-09-03T09:00:00Z",
    });
  },
  stopTimer: () => {
    timerStops += 1;
    return Promise.resolve(timerClosed);
  },
  timerHeartbeat: () => Promise.resolve(null),
  dayBlocks: () => Promise.resolve({ blocks: dayAnswer, past_horizon: false, open: [] }),
  weekTimesheet: () => Promise.resolve({ days: [], rows: [], past_horizon: [] }),
  updateBlock: () => Promise.reject(new Error("no edit in this test")),
  deleteBlock: () => Promise.reject(new Error("no edit in this test")),
  dismissBlock: () => Promise.reject(new Error("no edit in this test")),
  createBlock: () => Promise.reject(new Error("no edit in this test")),
  pagesKeptOpen: () => Promise.resolve(5),
  setPagesKeptOpen: () => Promise.reject(new Error("no settings write in this test")),
  smoothScrolling: () => Promise.resolve(true),
  setSmoothScrolling: () => Promise.reject(new Error("no settings write in this test")),
  passiveAttribution: () => Promise.resolve(false),
  setPassiveAttribution: () => Promise.reject(new Error("no settings write in this test")),
  worklogDraft: (entityId: string, when: { day: string; offsetMinutes: number }) => {
    draftAsks.push({ entityId, ...when });
    return Promise.resolve(draftAnswer);
  },
  logWork: () => Promise.reject(new Error("no worklog in this test")),
  adHocBlock: () => Promise.resolve(null),
}));

/**
 * How many subscriptions the shell has opened. The first `listen` is
 * `health.start()`, right after the dev fixture's `await import()` in
 * `onMount`, so a non-zero count is the observable "bring-up got past the
 * dynamic import".
 */
let listenCalls = 0;

/** The handlers the shell subscribed, so a test can deliver an event by hand. */
const listeners = new Map<string, ((event: { payload: unknown }) => void)[]>();

vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: (event: { payload: unknown }) => void) => {
    listenCalls += 1;
    const existing = listeners.get(event) ?? [];
    existing.push(handler);
    listeners.set(event, existing);
    return Promise.resolve(() => {
      listeners.set(
        event,
        (listeners.get(event) ?? []).filter((h) => h !== handler),
      );
    });
  },
}));

function emit(event: string, payload: unknown) {
  for (const handler of [...(listeners.get(event) ?? [])]) handler({ payload });
  flushSync();
}

/**
 * Press the button whose label reads exactly this. A button that draws a second label in the same cell (*Loading…*
 * beside *Load the Tidewater dataset*) is named by its first.
 */
function press(label: string): void {
  const buttons = [...target.querySelectorAll("button")];
  const button = buttons.find(
    (candidate) =>
      candidate.textContent?.trim() === label ||
      candidate.querySelector(".tf-ld-demo > span")?.textContent?.trim() === label,
  );
  if (!button) {
    throw new Error(
      `no button reading ${label}; the window offers ${buttons
        .map((candidate) => candidate.textContent?.trim())
        .join(" | ")}`,
    );
  }
  button.click();
  flushSync();
}

const { default: App } = await import("./App.svelte");
const { EVENTS } = await import("./lib/ipc");
const { inbox } = await import("./lib/inbox/inbox.svelte");
const { notifications } = await import("./lib/inbox/notify.svelte");
const { timer } = await import("./lib/shell/timer.svelte");
const { health } = await import("./lib/shell/health.svelte");
const { lifecycle } = await import("./lib/shell/lifecycle.svelte");
const { toasts } = await import("./lib/shell/toasts.svelte");

function row(
  source_id: string,
  state: CredentialHealth["state"],
  checked_at: string | null = null,
): CredentialHealth {
  return { source_id, state, checked_at, detail: null, secret_expires_at: null };
}

let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;

beforeEach(() => {
  healthRows = [];
  healthCalls = 0;
  answerHealth = null;
  listenCalls = 0;
  listeners.clear();
  dbReady = false;
  demoProfile = false;
  demoLoads = 0;
  timerStarts = [];
  entityAnswer = null;
  noteShownHere = false;
  noteAnswer = null;
  timerRooms = [];
  timerStops = 0;
  captureRecords = [];
  recordsAtInstall = null;
  timerRunning = null;
  timerClosed = null;
  draftAsks = [];
  draftAnswer = null;
  dayAnswer = [];
  inboxRows = [];
  notifyKinds = [];
  notified = [];
  health.replace([]);
  toasts.items = [];
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  target.remove();
  // `location.hash` outlives a test; the next one starts on no address.
  history.replaceState(null, "", location.pathname + location.search);
});

/** ⌘T, as the window receives it. */
function pressTimerKey(): void {
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "t", metaKey: true, bubbles: true, cancelable: true }),
  );
  flushSync();
}

/**
 * A few macrotask turns, for the reads an address change starts (the
 * breadcrumb job's, #1435): `list_sources`, then `get_entity`, each answered
 * at once by the mocks, so five turns is more than the chain needs. Nothing
 * on screen shows the read landed; the tests then wait on the outcome itself.
 */
async function turns(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** The ⌘T picker, if it is up. */
function pickerTitle(): string | null {
  const dialogs = [...target.querySelectorAll<HTMLElement>('[role="dialog"]')];
  const picker = dialogs.find((dialog) => dialog.textContent?.includes("What is the time on?"));
  return picker ? "open" : null;
}

/** Any activity line: the inbox re-reads on `activity:new`, whatever it says. */
function activityRow(): ActivityRow {
  return {
    id: 1,
    at: "2026-09-03T09:00:00Z",
    actor: "sync:gitea",
    verb: "synced",
    entity_id: null,
    detail: {},
  };
}

/** One line of the inbox stream, of `category`, about `entityId`. */
function inboxEntry(
  category: InboxCategory,
  key: string,
  entityId: string | null = "gitea:acme/payouts#144",
): InboxEntry {
  return {
    item: {
      key: `${category}:${key}`,
      category,
      source_id: "gitea",
      entity_id: entityId,
      kind: entityId === null ? null : "pr",
      title: `Title of ${key}`,
      reason: `Why ${key} is here`,
      occurred_at: "2026-09-03T09:00:00Z",
      web_url: null,
      snoozed_until: null,
    },
    actions: [],
  };
}

/** The ticket the job page draws in the tests that open one (#886). */
function jobTicket(): EntityDetail {
  return {
    row: {
      entity_id: "mock:PAY-231",
      kind: "ticket",
      source_id: "mock",
      title: "Retry failed SEPA payouts",
      updated_at: "2026-10-15T09:00:00Z",
      synced_at: "2026-10-15T09:00:00Z",
      path: null,
      state: null,
    },
    source: { id: "mock", display_name: "Mock", adapter_kind: "mock", enabled: true },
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
    issue_type: "Story",
    priority: "High",
    estimate_seconds: null,
    description: null,
    markup: "text",
  } as EntityDetail;
}

/**
 * **The notifier is not fed until the inbox has actually answered** (#290).
 *
 * The store holds an empty stream until its first read comes back: a notifier
 * primed against *that* takes the reader's whole backlog for news.
 *
 * **This test is first in the file on purpose.** `inbox` is the window's one
 * store and `answered` is sticky: any earlier test that mounts the shell with
 * the database up makes it true for the rest of the run, and this assertion
 * would then pass against a shell with no gate in it at all.
 */
test("the notifier is handed nothing until the inbox has read", async () => {
  expect(
    inbox.answered,
    "this test must be the first in this file: the inbox store is the window's \
one and `answered` never goes back to false, so an earlier mount makes the \
gate below untestable",
  ).toBe(false);

  const saw = vi.spyOn(notifications, "saw");
  try {
    inboxRows = [inboxEntry("mention", "PAY-231")];
    app = mount(App, { target, props: {} });
    await until(
      () => listenCalls > 0 && lifecycle.status !== null,
      "the shell never finished bring-up",
    );
    expect(saw, "the empty stream was taken for a read of an empty inbox").not.toHaveBeenCalled();

    dbReady = true;
    emit(EVENTS.dbState, { state: "ready", detail: null });
    await until(() => saw.mock.calls.length > 0, "the inbox's read never reached the notifier");
    expect(saw.mock.calls[0]![0]!.map((entry) => entry.item.key)).toEqual(["mention:PAY-231"]);
  } finally {
    saw.mockRestore();
  }
});

test("credential health is not read while the database is still coming up", async () => {
  healthRows = [row("gitea", "unauthorized")];
  app = mount(App, { target, props: {} });
  await until(
    () => listenCalls > 0 && lifecycle.status !== null,
    "the shell never finished bring-up",
  );
  expect(healthCalls, "a read before the database can answer is a read thrown away").toBe(0);
  expect(health.all).toEqual([]);
});

test("the seed lands the moment the lifecycle says ready", async () => {
  healthRows = [row("gitea", "unauthorized"), row("jira", "ok")];
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(
    () => healthCalls > 0 && health.all.length > 0,
    "the seed never reached the credential-health store",
  );
  expect(health.all.map((entry) => entry.source_id)).toEqual(["gitea", "jira"]);
  expect(health.unauthorized).toBe(true);
});

/**
 * The boot seed is a *read*, and a `source:health` that lands while it is in
 * flight used to be written back to what the database held before the check
 * (#148): a rejected credential going back to looking fine. **The seed is held
 * open across the event**; released first, the two are fine in either order.
 */
test("a rejection landing while the boot seed is in flight is not written back to ok", async () => {
  dbReady = true;
  let releaseSeed: (() => void) | undefined;
  answerHealth = () =>
    new Promise<CredentialHealth[]>((resolve) => {
      releaseSeed = () => resolve([row("gitea", "ok", "2026-08-25T11:50:00Z"), row("jira", "ok")]);
    });

  app = mount(App, { target, props: {} });
  // The capture channel is subscribed in the same synchronous run as
  // `health.start()`, after it. Waiting on `source:health` itself would be
  // satisfied by the shell's status bar, which subscribes to it too.
  await until(
    () => healthCalls > 0 && releaseSeed !== undefined && (listeners.get("capture:open-note") ?? []).length > 0,
    "the shell never both subscribed and issued the boot seed",
  );

  emit("source:health", row("gitea", "unauthorized", "2026-08-25T11:59:00Z"));
  await until(() => health.get("gitea") !== null, "the event never reached the store");
  expect(health.get("gitea")!.state).toBe("unauthorized");

  releaseSeed!();
  await until(() => health.get("jira") !== null, "the boot seed never landed");
  expect(
    health.get("gitea")!.state,
    "the boot seed wrote a stale ok over a credential the scheduler had just seen refused",
  ).toBe("unauthorized");
});

/**
 * **The app boots straight into home** (#881, spec #2227 *Home*; 2026-11-20):
 * the ticket-first shell, with nothing of the rooms UI drawn. With no job
 * chosen, home is All tickets at `#/tickets`, its own page from the shell's
 * first frame: never the page that only pointed at Tickets.
 */
test("with no chosen job the window opens on All tickets at #/tickets, in the ticket-first shell, from its first frame", async () => {
  dbReady = true;
  expect(location.hash, "the test must start on no address").toBe("");
  const historyAtStart = history.length;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector(".tf") !== null, "the new shell never drew");
  expect(location.hash, "the shell's first frame is already at All tickets").toBe("#/tickets");
  expect(target.querySelector(".tf-kept:not([hidden]) h1")?.textContent, "the first frame draws All tickets' own page").toContain("All tickets");
  expect(history.length, "the blank address is replaced, not pushed").toBe(historyAtStart);
  expect(target.querySelector(".tf-top .tf-brand")?.textContent).toBe("knobas");
  expect(target.querySelector('.tf-nav [aria-current="page"]')?.textContent?.trim()).toBe("Tickets");
  expect(target.textContent).not.toContain("No job is chosen yet");
});

/**
 * **A fresh profile opens on the shell** (ux31, Björn: the first start screen was "an old artifact of earlier times"):
 * All tickets with no source at all draws the way to add one, at `#/settings/sources/add`, and the way to restore a
 * backup first, since knobas restores only into a database with no data. No first-run screen takes the window.
 */
test("a fresh profile opens on All tickets' zero-source state, with Add a source and the restore line, and no wizard", async () => {
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector(".tf-nosources") !== null, "Tickets never drew its zero-source state");
  expect(location.hash).toBe("#/tickets");
  expect(target.querySelector(".tf-top"), "the shell has the window").not.toBeNull();
  const empty = target.querySelector(".tf-nosources")!;
  expect(empty.textContent).toContain("No sources yet. Add one and its tickets, pull requests, builds and pages come into knobas.");
  const add = [...empty.querySelectorAll("a")].find((link) => link.textContent?.trim() === "Add a source…");
  expect(add?.getAttribute("href")).toBe("#/settings/sources/add");
  expect(add?.classList.contains("tf-primary")).toBe(true);
  expect(empty.textContent).toContain("Restore it before you add a source: knobas restores only into a database that holds no data yet.");
  const restore = [...empty.querySelectorAll("a")].find((link) => link.textContent?.trim() === "Open Settings › Backup and export");
  expect(restore?.getAttribute("href")).toBe("#/settings/backup");
  expect(empty.textContent, "the Tidewater dataset is the demo profile's alone").not.toContain("Tidewater");
  expect(target.textContent).not.toContain("No tickets synced yet");
});

/** A profile with a source and no ticket yet keeps the sentence it had: a ticket system, not a first source. */
test("with a source and no ticket, All tickets says no tickets synced yet, not the zero-source state", async () => {
  dbReady = true;
  healthRows = [row("gitea", "ok")];
  app = mount(App, { target, props: {} });
  await until(() => target.textContent?.includes("No tickets synced yet") === true, "the empty mirror's sentence never drew");
  expect(target.querySelector(".tf-nosources")).toBeNull();
});

/**
 * **The demo profile's Tidewater dataset**, which only the wizard offered: in the zero-source state, a press loads it,
 * says so, and reseeds credential health, which `demo_load` does not announce; that is also what takes Tickets out of
 * its zero-source state.
 */
test("on the demo profile, Load the Tidewater dataset loads it, says so and makes the source known", async () => {
  dbReady = true;
  demoProfile = true;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector(".tf-nosources") !== null, "Tickets never drew its zero-source state");

  healthRows = [row("mock", "ok")];
  press("Load the Tidewater dataset");
  await until(() => health.get("mock") !== null, "the loaded source never reached the health store");
  expect(demoLoads).toBe(1);
  expect(toasts.items.map((toast) => toast.text)).toContain("Loaded the Tidewater dataset.");
  await until(() => target.querySelector(".tf-nosources") === null, "the zero-source state outlived the load");
});

/**
 * **What a capture would attach is what the timer would record** (#503, the
 * ruling of 2026-09-08 on #502): the foreground sent to
 * `record_capture_context` is the one ⌘T starts on, and the context is the
 * one a start records, which with no rooms is none. Asserted against the
 * timer's own two answers, not against literals beside them.
 */
test("what a capture would attach is the foreground and the context the timer records", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";

  app = mount(App, { target, props: {} });
  await until(
    () => captureRecords.at(-1)?.foreground === "mock:PAY-231",
    "the job on screen never reached the capture record",
  );

  // Read before ⌘T: the start leaves the job, and the record that follows it is
  // the empty foreground. Which of the two `.at(-1)` saw after the wait was a
  // matter of how many microtasks the wait took.
  const recorded = captureRecords.at(-1)!;
  pressTimerKey();
  await until(() => timerStarts.length > 0, "⌘T never reached the timer");
  expect(recorded.foreground, "the capture and the timer disagree about the foreground").toBe(
    (timerStarts[0] as { entity_id: string }).entity_id,
  );
  expect(recorded.context, "the capture and the timer disagree about the context").toBe(timerRooms[0]!);
  expect(recorded.context).toBeNull();

  // Off the job, nothing is in front of the reader, and the record says so.
  location.hash = "#/time/2026-09-03";
  await until(
    () => captureRecords.at(-1)?.foreground === null,
    "a page with no job never recorded an empty foreground",
  );
});

/**
 * **Under `?fake-ipc` the first capture record waits for the bridge** (#1673):
 * a record sent before the fake is installed is a swallowed rejection, and a
 * capture taken from a job route would attach nothing.
 */
test("under the fake bridge the first capture record follows the install and carries the job", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";
  history.replaceState(null, "", "/?fake-ipc#/job/mock:PAY-231");
  try {
    app = mount(App, { target, props: {} });
    await until(() => captureRecords.length > 0, "no capture record was ever sent");
    expect(recordsAtInstall, "the bridge was never installed").not.toBeNull();
    expect(recordsAtInstall, "a record went out before the bridge was installed").toBe(0);
    await until(
      () => captureRecords.at(-1)?.foreground === "mock:PAY-231",
      "the job never reached the capture record",
    );
  } finally {
    history.replaceState(null, "", "/#/job/mock:PAY-231");
  }
});

/**
 * **An entity page is in front of the job** (#1102, `CONTEXT.md`'s *Passive
 * attribution*): on a pull request the heartbeat and a capture both name the
 * pull request, not the job the reader came from, and back on the job they
 * name its ticket again. The heartbeat sends `timer.foreground` on each beat.
 */
test("a pull request page puts the pull request in front, for the heartbeat and a capture alike", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";
  app = mount(App, { target, props: {} });
  await until(() => captureRecords.at(-1)?.foreground === "mock:PAY-231", "the job never reached the capture record");

  const pr = "gitea:acme/payouts#144";
  location.hash = `#/pr/${encodeURIComponent(pr)}`;
  await until(() => captureRecords.at(-1)?.foreground === pr, "the pull request never reached the capture record");
  expect(timer.foreground, "the heartbeat and the capture disagree").toEqual({ kind: "entity", entity_id: pr });

  // A tab of the same pull request is the same foreground: one run, no new record.
  const records = captureRecords.length;
  const changed = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
  location.hash = `#/pr/${encodeURIComponent(pr)}/files`;
  // The shell's own listener was added at mount, so it has read the new hash
  // by the time this one hears it, and `flushSync` runs the effects it set
  // off (#1927). Before, a 20 ms wait stood for this, and a change handled
  // later than the look went unseen.
  await changed;
  flushSync();
  expect(timer.foreground).toEqual({ kind: "entity", entity_id: pr });
  expect(captureRecords.length, "a tab of the same pull request recorded the capture again").toBe(records);

  location.hash = "#/job/mock:PAY-231";
  await until(() => captureRecords.at(-1)?.foreground === "mock:PAY-231", "back on the job, its ticket never returned");
  expect(timer.foreground).toEqual({ kind: "entity", entity_id: "mock:PAY-231" });
  // In order: the tab's change was handled before the job's, so a record it
  // made would come before the job's.
  expect(
    captureRecords.slice(records).filter((record) => record.foreground === pr),
    "a tab of the same pull request recorded the capture again",
  ).toEqual([]);
});

/**
 * **The main window's half of *Open in knobas*** (#503): the capture window
 * asks the backend to bring this window forward, and this window listens for
 * `capture:open-note` and opens the note's page, which sends the reader where
 * notes are drawn while they hide: Settings › Notes and capture (D10, #1085,
 * #1504), not the rooms UI's `#/entity/<note id>`.
 */
test("a note captured in the other window is asked for here when the capture says so", async () => {
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(
    () => (listeners.get("capture:open-note") ?? []).length > 0,
    "the shell never subscribed to capture:open-note",
  );

  emit("capture:open-note", "note:0f2c1a");
  await until(
    () => location.hash === "#/settings/notes",
    `the address is ${location.hash}, not where notes are drawn`,
  );
  await until(
    () => target.querySelector(".tf a[aria-current='page'][href='#/settings/notes']") !== null,
    "Settings never opened on Notes and capture",
  );
  expect(target.textContent).not.toContain("knobas has no such page.");
});

/** #1504: while notes are shown, *Open in knobas* lands on the note's own page. */
test("a captured note opens on its own page while notes are shown", async () => {
  dbReady = true;
  noteShownHere = true;
  app = mount(App, { target, props: {} });
  await until(
    () => (listeners.get("capture:open-note") ?? []).length > 0,
    "the shell never subscribed to capture:open-note",
  );

  emit("capture:open-note", "note:0f2c1a");
  await until(() => target.querySelector(".tf h1")?.textContent === "Retry backoff, thinking aloud", "the note page never drew");
  expect(location.hash).toBe("#/note/note%3A0f2c1a");
  expect(target.querySelector(".tf-note-body")?.textContent).toBe("Jitter it.");
});

/**
 * **An address the rooms UI handed out lands on a ticket-first page** (#1085):
 * a notification delivered before the fix, a bookmark. `#/ticket/<id>` is
 * read in place; `#/entity/<id>` names no kind, so the entity is read first.
 */
test("a rooms-UI address arriving here is replaced by the ticket-first one", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/ctx/all";
  app = mount(App, { target, props: {} });
  await until(() => location.hash === "#/tickets", `#/ctx/all stayed ${location.hash}`);

  location.hash = "#/start-work/mock:PAY-231";
  // *Start work* chooses the job, whose address lands on the ticket's page (spec #2396).
  await until(() => location.hash === "#/ticket/mock%3APAY-231", `#/start-work/… stayed ${location.hash}`);

  // A ticket opens its ticket page (spec #2227), not its job.
  location.hash = "#/entity/mock:PAY-231";
  await until(() => location.hash === "#/ticket/mock%3APAY-231", `#/entity/… stayed ${location.hash}`);
  expect(target.textContent).not.toContain("knobas has no such page.");

  // An id the mirror does not know keeps its address and says so.
  location.hash = "#/entity/mock:NOPE-1";
  await until(
    () => target.textContent?.includes("knobas has no such page.") ?? false,
    `an unknown #/entity/… read ${target.textContent}`,
  );
  expect(location.hash).toBe("#/entity/mock:NOPE-1");
});

/**
 * **An item arriving on an unfocused window is a notification** — the whole
 * wire, end to end, in the one place it exists (#290), and the way back
 * (#339): a `notification:clicked` event carrying that address moves the
 * window there.
 */
test("an inbox item arriving while the window is unfocused reaches the notify command, and its click comes back", async () => {
  dbReady = true;
  notifyKinds = ["failed_build"];
  const unfocused = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  try {
    app = mount(App, { target, props: {} });
    await until(
      () => notifications.kinds.length > 0,
      "the shell never seeded which kinds may notify",
    );

    inboxRows = [inboxEntry("failed_build", "tidewater-payouts-42")];
    emit(EVENTS.activityNew, activityRow());
    await until(() => notified.length > 0, "the arrival never reached the plugin");

    expect(notified).toHaveLength(1);
    expect(notified[0]!.title).toBe("Title of tidewater-payouts-42");
    expect(notified[0]!.body).toBe("Why tidewater-payouts-42 is here");
    expect(notified[0]!.address, "the notification's click has nowhere to go").toBe(
      "#/pr/gitea%3Aacme%2Fpayouts%23144",
    );

    emit(EVENTS.notificationClicked, { address: notified[0]!.address });
    await until(
      () => window.location.hash === "#/pr/gitea%3Aacme%2Fpayouts%23144",
      "the click never moved the window",
    );
    expect(target.textContent, "the click landed on a dead end").not.toContain("knobas has no such page.");
  } finally {
    unfocused.mockRestore();
  }
});

/**
 * The same arrival on a **focused** window reaches the plugin not at all. The
 * test above is the positive control: same shell, same event, focus the other
 * way round.
 */
test("the same arrival on a focused window sends nothing", async () => {
  dbReady = true;
  notifyKinds = ["failed_build"];
  const focused = vi.spyOn(document, "hasFocus").mockReturnValue(true);
  try {
    app = mount(App, { target, props: {} });
    await until(
      () => notifications.kinds.length > 0,
      "the shell never seeded which kinds may notify",
    );

    inboxRows = [inboxEntry("failed_build", "tidewater-payouts-43")];
    // Waiting on the key rather than on the length: the test above leaves an
    // item in the window's one store. The signal is sent again on every
    // attempt: the inbox subscribes after the mount's awaits, and an arrival
    // before it listens used to be caught by a second ready-reseed, which the
    // shell no longer does (#1666).
    await until(
      () => {
        emit(EVENTS.activityNew, activityRow());
        return inbox.stream.some((entry) => entry.item.key.endsWith("tidewater-payouts-43"));
      },
      "the inbox never re-read after the activity signal",
    );
    expect(notified, "the reader was told about something already on screen").toEqual([]);
  } finally {
    focused.mockRestore();
  }
});

/**
 * **A stop opens the ticket-first draft** (#826): inside `.tf`, with the
 * stop's buttons. The draft opens over the running clock (#896), so the chip
 * still reads it running behind the dialog, and *Keep running* closes it with
 * nothing stopped or started.
 */
test("a stop opens the draft over the running clock, and Keep running leaves it alone", async () => {
  dbReady = true;
  const ticket = { kind: "entity", entity_id: "mock:PAY-231" };
  timerRunning = { target: ticket, started_at: "2026-09-03T09:00:00Z", last_heartbeat: "2026-09-03T10:30:00Z" };
  timerClosed = {
    id: 10,
    started_at: "2026-09-03T09:00:00Z",
    ended_at: "2026-09-03T10:30:00Z",
    target: ticket,
    kind: "manual",
    ended_by_relaunch: false,
    worklog_id: null,
  };
  draftAnswer = {
    entity_id: "mock:PAY-231",
    day: "2026-09-03",
    started_at: "2026-09-03T09:00:00Z",
    ended_at: "2026-09-03T10:30:00Z",
    seconds: 90 * 60,
    block_ids: [],
    running_since: "2026-09-03T09:00:00Z",
    candidates: [],
    comment: "",
  };
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector(".tf-timer:not(.tf-off)") !== null, "the timer never read as running");
  pressTimerKey();
  await until(() => target.querySelector(".tf .tf-dialog") !== null, "the stop never opened the new draft");
  expect(target.querySelector(".tf .tf-dialog h2")?.textContent).toBe("Log time to PAY-231");
  expect(timerStops, "the clock stopped before the reader answered").toBe(0);
  expect(target.querySelector(".tf-timer:not(.tf-off)"), "the chip read No timer behind the draft").not.toBeNull();
  const keep = [...target.querySelectorAll<HTMLButtonElement>(".tf-dialog button")].find(
    (button) => button.textContent?.trim() === "Cancel, keep running",
  );
  keep!.click();
  await until(() => target.querySelector(".tf-dialog") === null, "Keep running never closed the draft");
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect([timerStops, timerStarts.length], "Keep running touched the clock").toEqual([0, 0]);
  expect(target.querySelector(".tf-timer:not(.tf-off)")).not.toBeNull();
});

/**
 * The Day tab (#827): *Log…* on an unlogged block asks for that ticket's draft
 * on the day on screen, and the draft opens in the dialog a stop opens.
 */
test("Log… on a day's block opens that ticket's draft for that day", async () => {
  dbReady = true;
  const ticket = { kind: "entity", entity_id: "mock:PAY-231" };
  dayAnswer = [
    {
      block: {
        id: 10,
        started_at: new Date(2026, 8, 3, 9, 0).toISOString(),
        ended_at: new Date(2026, 8, 3, 10, 30).toISOString(),
        target: ticket,
        kind: "manual",
        ended_by_relaunch: false,
        worklog_id: null,
      },
      title: "Retry failed SEPA payouts",
    },
  ];
  draftAnswer = {
    entity_id: "mock:PAY-231",
    day: "2026-09-03",
    started_at: "2026-09-03T07:00:00Z",
    ended_at: "2026-09-03T08:30:00Z",
    seconds: 90 * 60,
    block_ids: [10],
    running_since: null,
    candidates: [],
    comment: "",
  };
  location.hash = "#/time/2026-09-03";
  app = mount(App, { target, props: {} });
  const log = () =>
    [...target.querySelectorAll<HTMLButtonElement>(".tf-tm-row button")].find(
      (button) => button.textContent?.trim() === "Log…",
    );
  await until(() => log() !== undefined, "the Day tab never drew the block");
  log()!.click();
  await until(() => target.querySelector(".tf .tf-dialog") !== null, "Log… never opened the new draft");
  expect(draftAsks.map((ask) => [ask.entityId, ask.day])).toEqual([["mock:PAY-231", "2026-09-03"]]);
  expect(target.querySelector(".tf .tf-dialog h2")?.textContent).toBe("Log time to PAY-231");
});

/**
 * The Day tab's *Log…* reads the draft with the offset `log_work` is sent
 * (#1978): the one at the day's own local midnight. In Berlin 2026-10-25
 * starts on +120 and is on +60 by noon; 2026-03-29 starts on +60 and is on
 * +120 by noon.
 */
test.each([
  { day: "2026-10-25", midnight: 120 },
  { day: "2026-03-29", midnight: 60 },
])("Log… on $day asks for the draft with that day's midnight offset", async ({ day, midnight }) => {
  dbReady = true;
  dayAnswer = [
    {
      block: {
        id: 11,
        started_at: new Date(`${day}T23:15:00`).toISOString(),
        ended_at: new Date(`${day}T23:45:00`).toISOString(),
        target: { kind: "entity", entity_id: "mock:PAY-231" },
        kind: "manual",
        ended_by_relaunch: false,
        worklog_id: null,
      },
      title: "Retry failed SEPA payouts",
    },
  ];
  location.hash = `#/time/${day}`;
  app = mount(App, { target, props: {} });
  const log = () =>
    [...target.querySelectorAll<HTMLButtonElement>(".tf-tm-row button")].find(
      (button) => button.textContent?.trim() === "Log…",
    );
  await until(() => log() !== undefined, "the Day tab never drew the block");
  log()!.click();
  await until(() => draftAsks.length > 0, "Log… never asked for a draft");
  expect(draftAsks).toEqual([{ entityId: "mock:PAY-231", day, offsetMinutes: midnight }]);
});

/**
 * **The chip and ⌘T start on the job on screen** (#886, R-1.4): on
 * `#/job/<key>` with nothing running, ⌘T starts a timer on that ticket instead
 * of asking; on a page with no job it still asks.
 */
test("⌘T on a job page starts the timer on that job", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";
  app = mount(App, { target, props: {} });
  await until(() => target.textContent?.includes("Retry failed SEPA payouts") ?? false, "the job never drew");
  pressTimerKey();
  await until(() => timerStarts.length > 0, "⌘T never started a timer on the job");
  expect(timerStarts).toEqual([{ kind: "entity", entity_id: "mock:PAY-231" }]);
  expect(pickerTitle(), "the picker opened over a job on screen").toBeNull();
});

test("⌘T on a page with no job opens the picker", async () => {
  dbReady = true;
  location.hash = "#/time/2026-09-03";
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector(".tf") !== null, "the new shell never drew");
  pressTimerKey();
  await until(() => pickerTitle() !== null, "⌘T with no job on screen never asked");
  expect(timerStarts).toEqual([]);
});

/**
 * **⌘T off the Job page starts on the chosen job** (#1435, R-1.4, spec
 * #2227): Time has nothing in front of the reader, and the chosen job, which
 * opening `#/job/mock:PAY-231` made it, is what the timer starts on.
 */
test("⌘T on a view with nothing in front starts the timer on the chosen job", async () => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";
  app = mount(App, { target, props: {} });
  await until(() => target.textContent?.includes("Retry failed SEPA payouts") ?? false, "the job never drew");
  location.hash = "#/time/2026-09-03";
  await until(() => target.querySelector(".tf-crumbs") !== null, "Time never drew its breadcrumb");
  await turns();
  pressTimerKey();
  await until(() => timerStarts.length > 0, "⌘T never started a timer on the chosen job");
  expect(timerStarts).toEqual([{ kind: "entity", entity_id: "mock:PAY-231" }]);
  expect(pickerTitle(), "the picker opened over 'PAY-231 › Time'").toBeNull();
  await until(() => target.querySelector(".tf-timer:not(.tf-off)")?.textContent?.includes("PAY-231") ?? false, "the chip never read PAY-231");
});

/**
 * Spec #2227 retires #1416's "Inbox and Settings are no job's": with nothing
 * in front, ⌘T falls back to the chosen job on every page off the Job page.
 */
test.each(["#/inbox", "#/settings"])("⌘T on %s starts the timer on the chosen job", async (hash) => {
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/job/mock:PAY-231";
  app = mount(App, { target, props: {} });
  await until(() => target.textContent?.includes("Retry failed SEPA payouts") ?? false, "the job never drew");
  location.hash = hash;
  await until(() => target.querySelector(".tf-crumbs") !== null, `${hash} never drew its breadcrumb`);
  await turns();
  pressTimerKey();
  await until(() => timerStarts.length > 0, `⌘T on ${hash} never started a timer on the chosen job`);
  expect(timerStarts).toEqual([{ kind: "entity", entity_id: "mock:PAY-231" }]);
  expect(pickerTitle(), `the picker opened on ${hash}`).toBeNull();
});

// --- where the desktop-witness drivers land (#1968) ------------------------

/**
 * **Each page a desktop-witness driver lands on, in the gate.** A driver
 * takes the screen, so no gate runs one, and an app change that moves where a
 * step lands leaves the driver waiting for the old page: `capture.sh` waited
 * for Settings › Notes and capture after *Open in knobas* for months after
 * #1504 sent the note to its own page. A driver waits on a landing with
 * `lands`/`lands_named` (`desktop-witness-lib.sh`); each test here replays one
 * such step in the state the driver has made by then, and asserts the page
 * draws what the driver's call names, read out of the driver
 * (`test-witness.ts`). `desktop-witness-test.sh` refuses a call with no
 * `landing("<driver>", "<landing>")` here.
 *
 * What it cannot say: whether WebKit's accessibility tree reads the DOM the
 * way `test-witness.ts` does. That is the on-screen run's.
 */
async function landsOn(expected: DriverLanding): Promise<void> {
  const wanted = [...expected.reads, ...expected.names].map((value) => `'${value}'`).join(", ");
  await until(() => missingFrom(target, expected).length === 0, `the page never drew all the driver waits on: ${wanted}`);
}

test("capture: Open in knobas lands on the captured note's page, as capture.sh waits for it", async () => {
  // capture.sh's state by then: notes shown (step 1), PAY-231's job open
  // (step 2), and a capture stored with its captured-from link to it.
  dbReady = true;
  noteShownHere = true;
  entityAnswer = jobTicket();
  noteAnswer = {
    note: {
      id: "note:witness",
      title: "Retry storm from the capture witness",
      body_md: "Retry storm from the capture witness\nthe queue backs up at 09:00",
      created_at: "",
      updated_at: "",
    },
    refs: [],
    links: [
      {
        link: {
          id: "link:captured",
          from_id: "note:witness",
          to_id: "mock:PAY-231",
          relation: "captured-from",
          origin: "manual",
          note: null,
          created_by: "user",
          created_at: "",
          confirmed_at: "",
          rule: null,
          rule_class: null,
          reason: null,
        },
        other: { entity_id: "mock:PAY-231", kind: "ticket", title: "Retry failed SEPA payouts", deleted_at: null },
      },
    ],
  };
  location.hash = "#/job/mock:PAY-231";
  app = mount(App, { target, props: {} });
  await until(() => (listeners.get("capture:open-note") ?? []).length > 0, "the shell never subscribed to capture:open-note");

  emit("capture:open-note", "note:witness");
  await landsOn(landing("capture", "open-in-knobas"));
});

/** The link under the window whose own text, or `aria-label`, is `name`; pressed as a driver presses it. */
function follow(name: string): void {
  const link = [...target.querySelectorAll("a")].find(
    (candidate) => candidate.getAttribute("aria-label") === name || candidate.textContent?.trim() === name,
  );
  if (!link) throw new Error(`no link called ${name}`);
  link.click();
  flushSync();
}

/** The top bar's Settings, then the section called `section`, as the drivers press them. */
async function openSettingsSection(section: string): Promise<void> {
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector("a[aria-label='Settings']") !== null, "the top bar never drew Settings");
  follow("Settings");
  await until(() => location.hash.startsWith("#/settings"), "Settings never opened");
  await waitFor(() => follow(section));
}

test("capture: Settings › Notes and capture lands on the section capture.sh counts notes on", async () => {
  await openSettingsSection("Notes and capture");
  await landsOn(landing("capture", "settings-notes"));
});

test("capture: a Tickets card's click lands on the ticket page capture.sh knows by its compose box", async () => {
  // A card opens its ticket's address (`ticketAddress`, ux18: no preview); this
  // opens that address rather than the Tickets search that draws the card.
  dbReady = true;
  entityAnswer = jobTicket();
  location.hash = "#/ticket/mock%3APAY-231";
  app = mount(App, { target, props: {} });
  await landsOn(landing("capture", "job-link"));
});

/** ⌘K on the window, once the shell is up, for a driver's `cmd-k` landing. */
async function pressLauncherKey(): Promise<void> {
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector("a[aria-label='Settings']") !== null, "the top bar never drew");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true, cancelable: true }));
  flushSync();
}

test("/ on Tickets opens the launcher with the section's filter, and ⌘K after it opens it empty (#2425)", async () => {
  dbReady = true;
  app = mount(App, { target, props: {} });
  await until(() => target.querySelector("a[aria-label='Settings']") !== null, "the top bar never drew");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "/", bubbles: true, cancelable: true }));
  flushSync();
  const box = () => target.querySelector<HTMLInputElement>(".tf-launch input");
  const seed = () => target.querySelector(".tf-ln-seed")?.textContent?.trim();
  // The query holds `#t `; the box draws it as a chip named for the section.
  await until(() => box()?.value === "" && seed() === "Tickets", "the launcher never opened on the Tickets chip");
  target.querySelector<HTMLButtonElement>('.tf-ln-q button[aria-label="Close"]')!.click();
  flushSync();
  await until(() => box() === null, "the launcher never closed");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true, cancelable: true }));
  flushSync();
  await until(() => box() !== null, "⌘K never opened the launcher");
  expect(box()!.value).toBe("");
  expect(seed(), "⌘K opens with no section's chip").toBeUndefined();
});

test("launcher-hotkey: ⌘K lands on the launcher's query box", async () => {
  await pressLauncherKey();
  await landsOn(landing("launcher-hotkey", "cmd-k"));
});

test("open-in-editor: ⌘K lands on the launcher's query box", async () => {
  await pressLauncherKey();
  await landsOn(landing("open-in-editor", "cmd-k"));
});

test("open-in-editor: Settings › Checkouts and Open in… lands on the section open-in-editor.sh sets the root in", async () => {
  await openSettingsSection("Checkouts and Open in");
  await landsOn(landing("open-in-editor", "settings-checkouts"));
});

test("pull-request-open-in: Settings › Sources lands on the section the driver adds its source in", async () => {
  await openSettingsSection("Sources");
  await landsOn(landing("pull-request-open-in", "settings-sources"));
});

test("pull-request-open-in: Settings › Checkouts and Open in… lands on the section the driver sets the root in", async () => {
  await openSettingsSection("Checkouts and Open in");
  await landsOn(landing("pull-request-open-in", "settings-checkouts"));
});

test("pull-request-open-in: ⌘K lands on the launcher's query box", async () => {
  await pressLauncherKey();
  await landsOn(landing("pull-request-open-in", "cmd-k"));
});

/**
 * v3.2.9-ux7 hung on *Starting the local database* in every packaged build. The answer cache assigned to
 * `window.__TAURI_INTERNALS__.invoke`, which Tauri 2.11 (`scripts/core.js`) defines with `Object.defineProperty` and
 * `value` only, so the assignment threw inside `onMount`'s start-up block, before `lifecycle.start()`, and nothing
 * ever asked `app_status`. The tests skip the cache (`MODE === "test"`), and the fake bridge's `invoke` was writable,
 * so nothing caught it. Here the cache runs, over a bridge shaped as Tauri's, and the window must reach `ready`.
 */
test("the window starts over Tauri's read-only invoke, with the answer cache on", async () => {
  const { disableAnswerCache, readCacheEnabled } = await import("./lib/ipc/answer-cache");
  const internals = {};
  Object.defineProperty(internals, "invoke", { value: () => Promise.resolve(null) });
  Object.defineProperty(window, "__TAURI_INTERNALS__", { value: internals, configurable: true });
  vi.stubEnv("MODE", "production");
  try {
    dbReady = true;
    app = mount(App, { target, props: {} });
    await until(() => lifecycle.ready, "the window never left the database's start: the start-up block was thrown away");
    expect(readCacheEnabled(), "the cache should start over a read-only invoke").toBe(true);
  } finally {
    vi.unstubAllEnvs();
    disableAnswerCache();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  }
});
