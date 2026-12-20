/**
 * `?fake-ipc`: The sources cockpit: seven sources, their health, runs and adapters, and
 * the Add-source dialog's writes.
 */
import { GITEA_SCHEMA, JIRA_SCHEMA, TEAMCITY_SCHEMA } from "../../../sources/fixtures";
import type { AdapterPermission, AdapterPreview, AdapterStatus, AuthMethod, AuthState, InstalledPage, Keep, KindPaths, SourceDescriptor, SourceSummary, SourceSyncStatus, SyncProgress, SyncRunRow, ValuesView } from "../../../ipc/sources";
import type { FakeBridge, Handlers } from "../fake-tauri";
import { keepSeed, onFakeReset } from "../fake-seed";
import { contentEnding, typeAfter } from "../../../render/defaults";
import { fills } from "../../../tf/roles.svelte";
import { CORPUS, fakeEmpty, ROLE_CLAIMERS, SYNCED_AT, TICKET_STATES } from "./corpus";
import { signInFails } from "../../health.svelte";
import { PLEASANT_OFFERS, VAULT_OFFERS, VAULT_SOURCE } from "./passwords";
import type { DirectAction, ItemMarkScope, LooseAt, LooseFile, Pace, PageAddress, PipeStep, ShownView } from "../../../ipc/entity";
import { fakeLaneDirect, widenLaneChoices, widenLaneForms } from "./views/lane-settings";
import { fakeLooseBytes, fakeLoosePiped, lengthenInvoices } from "./views/messages";
import { drawPicturesAs, fakePictureBytes } from "./views/pictures";
import { carryFourActions, FIXTURE_ITEM_PATHS, FIXTURE_PAGE_ROLE, FIXTURE_PAGE_STATE_KEYS, RECOVER_WITH_CHANGES, fakeMark, fakeNarrowed, fakeOpened, fakeStand, fakeUnmark, fakeUnread, fakeYardCounts, fakeYardDirect, fakeKeeps, fakePageBranch, fakePageDraw, fakePageOlder, fakePageRows, fakePageRail, fakePageView, fakeParentKeeps, fakeRailDraw, holdYard, joinYard, lengthenTraces, passOnFailures } from "./views/adapter-page";

/** The sources *Run embedded HTML* is off for (#2440): `fake/docs.ts` reads it for a page's `run_embeds`. */
export const EMBEDS_OFF = new Set<string>();

// -- the sources cockpit's fixture -------------------------------------------

/** What the fixture's adapters declare — §3a's display metadata. */
const KIND_INFO = [
  { id: "ticket", label: "Ticket", plural: "Tickets", monogram: "TK", full_sync_exhaustive: true },
  { id: "pr", label: "Pull request", plural: "Pull requests", monogram: "PR", full_sync_exhaustive: false },
];

/** The seven sources the sources view draws. */
export const FIXTURE_SOURCES: SourceSummary[] = [
  {
    ...fixtureSource("mock", "mock", "Tidewater (mock)", "https://mock.tidewater.example", "ok", 21, 90, null),
    // The fixture's repositories, pull requests and tickets are the mock's
    // rows, so here it claims the code host role, which Code draws by (#1196),
    // and the ticket system, which Tickets reads its board over (#1200). The
    // real mock adapter claims nothing (#1193), and this is where the fixture
    // diverges.
    roles: [
      { role: "code-host", reads: [] },
      { role: "ticket-system", reads: ["reachable_transitions"] },
    ],
    // Who the reader is in the mock source (#818): the assignee the corpus's
    // tickets name, so a To Do ticket of Mara's offers *Start work* on its
    // job, as `mini_board`'s `mine` already says of the same tickets.
    config: { username: "mara" } as Record<string, unknown>,
  },
  {
    ...fixtureSource("gitea", "gitea", "Tidewater Gitea", "https://git.tidewater.example", "ok", 48, 91, "Pat"),
    roles: [
      { role: "code-host", reads: ["pull_request_diff", "commit_diff", "repository_tree", "file_contents", "line_threads"] },
      { role: "ticket-system", reads: ["reachable_transitions"] },
    ],
    // Not the defaults (#2909): its page shows what is stored, never what the form starts from.
    config: { concurrent_repos: 4, include_pr_comments: false } as Record<string, unknown>,
  },
  {
    ...fixtureSource("jira", "jira", "Tidewater Jira", "https://jira.tidewater.example", "ok", 213, 92, "UserPassword"),
    roles: [{ role: "ticket-system", reads: ["reachable_transitions", "translate_query"] }],
    // What its page edits (#904, #1021): prototype-6's four projects, and a
    // Sprint field id the sync recorded beside an Epic Link id nobody set.
    config: { username: "mara.oyelaran", projects: ["PAY", "OPS", "CUS", "TRK"], sprint_field: "customfield_10107" } as Record<
      string,
      unknown
    >,
    health: {
      source_id: "jira",
      state: "ok",
      checked_at: SYNCED_AT,
      // Its last sync left the boards out (#2374): Jira Software's licence
      // lapsed while core REST kept serving the credential.
      detail: "boards unavailable: Jira Software is unlicensed or refuses this account (403)",
      // Eight days from today, not from the fixture's clock (#1499): the page
      // counts down from the reader's now, so a fixed date would read
      // "expired" and never the amber countdown a screenshot needs.
      secret_expires_at: new Date(Date.now() + 8 * 86_400_000).toISOString(),
    },
  },
  // The Docs tree's spaces name `confluence` (#860): the tree is the wiki
  // role's read and answers only its fillers (#1296), so the source whose
  // pages it holds is configured and claims the wiki, as in prototype-6's
  // status line.
  {
    ...fixtureSource("confluence", "confluence", "Tidewater Confluence", "https://wiki.tidewater.example", "ok", 64, 93, "UserPassword"),
    roles: [{ role: "wiki", reads: [] }],
  },
  // The refusing one is TeamCity, as in prototype-6, so Settings' source page
  // can be photographed at the prototype's own address (#830).
  {
    ...fixtureSource("teamcity", "teamcity", "Tidewater TeamCity", "https://ci.tidewater.example", "unauthorized", 96, 89, "UserPassword"),
    roles: [
      {
        role: "ci",
        reads: ["run_log", "pipeline_settings", "older_runs", "run_tests", "test_history", "run_artifacts", "artifact_preview", "artifact_bytes", "download", "run_chain"],
      },
    ],
    health: {
      source_id: "teamcity",
      state: "unauthorized",
      checked_at: SYNCED_AT,
      detail: "401 from /app/rest/server",
      secret_expires_at: null,
    },
    next_run_at: null,
  },
  // The monitor roster's rows name `kuma` (#977): without this source the
  // Monitors header read the bare id, and with no account the roster would not
  // offer Pause and Resume. Kuma's descriptor declares an API token.
  //
  // Its token is gone, as after a restart with in-memory secrets (#1405): the
  // last run worked, and now nothing is stored. This is the token source with a
  // credential to fix, so *Re-enter token* and *no token stored* are reachable
  // under `?fake-ipc`; TeamCity is the password one.
  {
    ...fixtureSource("kuma", "kuma", "Uptime Kuma", "https://status.tidewater.example", "missing_secret", 6, 95, "ApiToken"),
    roles: [{ role: "monitoring", reads: [] }],
  },
  // A second ticket system that offers a saved view (#2032), so Tickets can
  // be shot naming a source that is not Jira. Kestrel is fixture-only: no
  // adapter of that name exists, and nothing here claims what one would do.
  {
    ...fixtureSource("kestrel", "kestrel", "Tidewater Kestrel", "https://kestrel.tidewater.example", "ok", 1, 97, "Pat"),
    roles: [{ role: "ticket-system", reads: [] }],
  },
  // The Passwords page's one source (ADR-0056): a Pleasant Password Server set to sync only by hand, so Settings ›
  // Sources shows *Only when I press Sync now* and the source's *Passwords* section.
  {
    ...fixtureSource("team", "pleasant", "Team passwords", "https://passwords.tidewater.example:10001", "ok", 32, 98, "UserPassword"),
    sync_by_hand: true,
    next_run_at: null,
    config: { username: "mara.lindqvist" } as Record<string, unknown>,
    roles: [{ role: "passwords", reads: ["read_secret"] }],
  },
];

// A ticket system the fixture draws moves, edits and comments on its tickets (ADR-0054), as Jira's and Gitea's
// adapters declare (`fake/ticket-fields.ts` answers their fields); a Kestrel, whose adapter does not exist, declares nothing.
for (const source of FIXTURE_SOURCES) {
  if (source.id !== "kestrel" && source.roles.some((claim) => claim.role === "ticket-system")) source.write_ops = ["comment", "transition", "edit_ticket"];
}

/**
 * The `base_url` is passed in and spelled out at each call site rather than
 * built from `id`.
 *
 * `house-rules.test.ts` checks the *hostname* of every URL in `app/src/`
 * against the reserved names of RFC 2606, and it cannot check one that a
 * template builds at run time: a host assembled from an interpolated segment
 * could be any host at all as far as a scan is concerned, so the rule refuses
 * it. A literal is what the rule can actually verify, and three of them is a
 * small price for a lint that fails closed.
 *
 * (The rule scans raw text and does not strip prose, so this comment does not
 * spell the interpolated form either — the note beside `FIXTURE_HOST` makes
 * the same point about the same rule.)
 */
function fixtureSource(
  id: string,
  adapterKind: string,
  displayName: string,
  baseUrl: string,
  state: AuthState,
  itemCount: number,
  runId: number,
  /**
   * `null` is a source that needs no credential, which is the compiled-in mock
   * and nothing else here. Spelled per fixture rather than defaulted, because a
   * default would put one word in the credential column of every row and the
   * column exists to tell them apart.
   */
  authKind: AuthMethod | null,
): SourceSummary {
  return {
    id,
    adapter_kind: adapterKind,
    display_name: displayName,
    base_url: baseUrl,
    enabled: true,
    sync_interval_secs: 900,
    sync_by_hand: false,
    // The user a Settings page shows (#830): the config's `username`, which
    // only a username-and-password source carries here.
    config: (authKind === "UserPassword" ? { username: "mara.oyelaran" } : {}) as Record<string, unknown>,
    auth_kind: authKind,
    // Settings reads no account kept beside any fixture's credential (#2712), and a saved one is answered, never stored, so
    // Kuma's Account row offers *Enter…*. The Monitors tab draws Kuma's writes regardless (`monitors.ts`): it reads no list.
    account_stored: false,
    health: {
      source_id: id,
      state,
      checked_at: SYNCED_AT,
      detail: null as string | null,
      secret_expires_at: null as string | null,
    },
    last_run: {
      // Distinct per source, because `knobas.sync_run.id` is a primary key and
      // the run log keys its rows on it. Three rows sharing an id made Svelte
      // throw `each_key_duplicate` mid-render, which aborts the *whole* update
      // — the diagnostics panel and its `.dbbar` both silently stayed on their
      // initial values. A fixture that cannot happen in the database is still
      // a fixture that breaks the screen it exists to show.
      id: runId,
      source_id: id,
      trigger: "schedule",
      started_at: "2026-08-22T14:29:48Z",
      finished_at: SYNCED_AT,
      outcome: state === "unauthorized" ? "unauthorized" : "ok",
      upserted: itemCount,
      deleted: 0,
      swept: 0,
      error: state === "unauthorized" ? "401 Unauthorized" : null,
      cursor_after: null as string | null,
    },
    next_run_at: "2026-08-22T14:45:00Z",
    item_count: itemCount,
    kinds: KIND_INFO,
    // The roles the source's adapter claims (#1196); each fixture names its own.
    roles: [],
    // Its claimed roles whose paths missed (#1199): none, until a test records one.
    role_misses: [],
    // The writes its adapter declares (ADR-0054): the ticket systems' are set below, from the roles each claims.
    write_ops: [],
  };
}

/** One descriptor template per adapter the Add-source form can offer. */
type Declared = Omit<SourceDescriptor, "accepts_account" | "payload_paths" | "source_actions" | "clone_from" | "url_forms">;

/** A descriptor as the wire sends it: what a fixture does not declare takes the empty value (#1670). */
function descriptor(declared: Declared & Partial<SourceDescriptor>): SourceDescriptor {
  return { accepts_account: false, payload_paths: [], source_actions: [], clone_from: [], url_forms: [], ...declared };
}

/** A kind that declares no state (#2421): what the wire sends for one. */
const NO_STATE: KindPaths["state"] = [];

/** The states the fixture's adapters declare (#2421), as the real descriptors do. */
const STATE_PATHS = {
  ticket: { kind: "ticket", state: [{ at: ["status"], values: TICKET_STATES }] } as KindPaths,
  pr: {
    kind: "pr",
    state: [
      { at: ["merged"], values: [{ value: true, tone: "ok", text: "merged" }] },
      { at: ["state"], values: [{ value: "open", tone: "info", text: null }, { value: "closed", tone: "muted", text: null }] },
    ],
  } as KindPaths,
  build: {
    kind: "build",
    frame: "run",
    state: [
      {
        at: ["status"],
        values: [
          { value: "running", tone: "info", text: null },
          { value: "SUCCESS", tone: "ok", text: null },
          { value: "FAILURE", tone: "err", text: null },
        ],
      },
    ],
  } as KindPaths,
};

const FIXTURE_ADAPTERS: SourceDescriptor[] = [
  descriptor({
    id: "mock",
    adapter_kind: "mock",
    name: "Tidewater mock",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["ApiToken"],
    // The adapter's sync-interval floor (#1187).
    min_sync_interval_secs: 60,
    by_hand_by_default: false,
    roles: [],
    write_ops: [],
    entity_kinds: KIND_INFO,
    // The mock needs no configuration, which is the empty-form case.
    config_schema: { type: "object", properties: {} },
  }),
  descriptor({
    id: "jira",
    adapter_kind: "jira",
    name: "Jira Data Center",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["UserPassword", "Pat"],
    min_sync_interval_secs: 60,
    by_hand_by_default: false,
    // The role it claims, as the real adapter does (#1193, #1208).
    roles: [{ role: "ticket-system", reads: ["reachable_transitions", "translate_query"] }],
    write_ops: [],
    entity_kinds: [...KIND_INFO, { id: "jira_view", label: "Jira view", plural: "Jira views", monogram: "JV", full_sync_exhaustive: false }],
    // Its boards and filters are the ticket system's saved views, named *Jira*
    // and not the adapter's name, as the real descriptor declares (#1207, #2032).
    // Where the real adapter keeps a view's query, board type, sub-query and sprint (#2050).
    payload_paths: [
      STATE_PATHS.ticket,
      { kind: "jira_view", frame: "saved_view", state: NO_STATE, system_name: "Jira", source_query: [["jql"]], board_type: [["type"]], sub_query: [["sub_query"]], sprint: [["sprint"]] } as KindPaths,
    ],
    // The generated-form case: a select with a default, two lists, two texts.
    // The *same* transcription the form tests render, not a second copy of it.
    // A fixture that drifted from the corpus under test would leave browser QA
    // agreeing with nothing — and this is the import that makes `fixtures.ts`'s
    // "not test-only" true rather than aspirational.
    config_schema: JIRA_SCHEMA,
  }),
  descriptor({
    id: "gitea",
    adapter_kind: "gitea",
    name: "Gitea",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["Pat"],
    min_sync_interval_secs: 60,
    by_hand_by_default: false,
    // The roles it claims, as the real adapter does (#1193, #1206).
    roles: [
      { role: "code-host", reads: ["pull_request_diff", "commit_diff", "repository_tree", "file_contents", "line_threads"] },
      { role: "ticket-system", reads: ["reachable_transitions"] },
    ],
    write_ops: [],
    entity_kinds: KIND_INFO,
    payload_paths: [STATE_PATHS.pr],
    config_schema: GITEA_SCHEMA,
  }),
  descriptor({
    id: "teamcity",
    adapter_kind: "teamcity",
    name: "TeamCity",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["UserPassword", "Pat"],
    min_sync_interval_secs: 20,
    by_hand_by_default: false,
    // The role it claims, as the real adapter does (#1193).
    roles: [{ role: "ci", reads: ["run_log", "pipeline_settings", "older_runs", "run_tests", "test_history", "run_artifacts", "artifact_preview", "artifact_bytes", "download", "run_chain"] }],
    write_ops: [],
    // The Builds frame (#851): the pipeline page's header names a pipeline in
    // the word the descriptor gives the kind it declares the frame on.
    entity_kinds: [
      ...KIND_INFO,
      { id: "build", label: "Build", plural: "Builds", monogram: "BD", full_sync_exhaustive: false },
      { id: "build_config", label: "Build configuration", plural: "Build configurations", monogram: "BC", full_sync_exhaustive: false },
    ],
    payload_paths: [
      // The fields the frames and the launcher legend read; the rest of a `KindPaths` is for the sync.
      STATE_PATHS.build,
      { kind: "build_config", frame: "pipeline", state: NO_STATE } as KindPaths,
    ],
    config_schema: TEAMCITY_SCHEMA,
  }),
  // Pleasant Password Server (ADR-0056): what the Passwords role's first adapter declares.
  descriptor({
    id: "pleasant",
    adapter_kind: "pleasant",
    name: "Pleasant Password Server",
    capabilities: [],
    adapter_version: "3.2.8",
    auth_methods: ["UserPassword"],
    min_sync_interval_secs: 60,
    by_hand_by_default: true,
    roles: [{ role: "passwords", reads: ["read_secret"] }],
    write_ops: [],
    entity_kinds: [
      { id: "password_entry", label: "Secret entry", plural: "Secret entries", monogram: "SE", full_sync_exhaustive: true },
      { id: "password_folder", label: "Secret folder", plural: "Secret folders", monogram: "SF", full_sync_exhaustive: true },
    ],
    config_schema: {
      type: "object",
      properties: { username: { type: "string", title: "Username", description: "The account knobas signs in as, with the password below. Test connection says whom it signed in as." } },
      required: ["username"],
    },
    passwords: PLEASANT_OFFERS,
  }),
  // The fixture-only second ticket system (#2032): one saved-view kind, named Kestrel.

  descriptor({
    id: "kestrel",
    adapter_kind: "kestrel",
    name: "Kestrel",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["Pat"],
    min_sync_interval_secs: 60,
    by_hand_by_default: false,
    roles: [{ role: "ticket-system", reads: [] }],
    write_ops: [],
    entity_kinds: [...KIND_INFO, { id: "kestrel_view", label: "Saved board", plural: "Saved boards", monogram: "SB", full_sync_exhaustive: false }],
    // A saved-view kind must say where its query is (#2050): Kestrel's are at `filter.text`, its layout at `layout`.
    payload_paths: [
      { kind: "kestrel_view", frame: "saved_view", state: NO_STATE, system_name: "Kestrel", source_query: [["filter", "text"]], board_type: [["layout"]] } as KindPaths,
    ],
    config_schema: { type: "object", properties: {} },
  }),
  // The fixture's `kuma` source's adapter (#2712): the one that takes an account beside its API key, so the source's
  // page draws its Account row, *None stored* until one is.
  descriptor({
    id: "kuma",
    adapter_kind: "kuma",
    name: "Uptime Kuma",
    capabilities: [],
    adapter_version: "0.1.0",
    auth_methods: ["ApiToken"],
    accepts_account: true,
    min_sync_interval_secs: 45,
    by_hand_by_default: false,
    roles: [{ role: "monitoring", reads: [] }],
    write_ops: [],
    entity_kinds: [{ id: "monitor", label: "Monitor", plural: "Monitors", monogram: "MO", full_sync_exhaustive: true }],
    config_schema: { type: "object", properties: {} },
  }),
];

/** The fixture's own sources, as against one *Add a source* stored since. */
const SEEDED = new Set(FIXTURE_SOURCES.map((source) => source.id));

/**
 * The sources as they answer: under `?fake-empty=wiki` no source holds pages, so Docs draws what it draws with no wiki
 * source set up, on a built app as on a dev server. Under `?fake-empty=sources` there is none of the fixture's, only
 * what *Add a source* stored since: a fresh profile, which opens on Tickets' zero-source state (ux31).
 */
function answeredSources(): SourceSummary[] {
  if (fakeEmpty("sources")) return FIXTURE_SOURCES.filter((source) => !SEEDED.has(source.id));
  if (!fakeEmpty("wiki")) return FIXTURE_SOURCES;
  return FIXTURE_SOURCES.map((source) => ({ ...source, roles: source.roles.filter((claim) => claim.role !== "wiki") }));
}

// The role a faked read asks for (#1294) is answered from these sources'
// claims and misses, and from the frames their adapter declares kinds on.
ROLE_CLAIMERS.push(() =>
  answeredSources().map((source) => {
    const adapter = FIXTURE_ADAPTERS.find((entry) => entry.adapter_kind === source.adapter_kind);
    return { ...source, payload_paths: adapter && "payload_paths" in adapter ? adapter.payload_paths : [] };
  }),
);

const FIXTURE_DB_STATS = {
  db_bytes: 222_298_112,
  entity_count: CORPUS.length,
  item_count: CORPUS.length,
  per_source: [{ source_id: "mock", items: CORPUS.length, synced_at: SYNCED_AT }],
  oldest_synced_at: "2026-08-21T08:00:00Z",
  newest_synced_at: SYNCED_AT,
};

/** The runs under way: each source's run, and whether it is its first (#3004). */
const UNDER_WAY = new Map<string, { run_id: number; first: boolean }>();
/** The sources whose run {@link endFakeSync} ended: they have synced from then on. */
const FINISHED = new Set<string>();
let nextRun = 700;

/**
 * Starts a source's run and tells the window, as the scheduler does (#3004: `?fake-hooks`' `startSync`). It goes until
 * {@link endFakeSync}; `first` is a source that never finished one.
 */
export function startFakeSync(id: string, first = false): void {
  const source = FIXTURE_SOURCES.find((row) => row.id === id);
  if (source === undefined) throw new Error(`fake: no source ${id} to sync`);
  UNDER_WAY.set(id, { run_id: ++nextRun, first });
  bridge?.emit("sync:state", fakeStatus(source));
}

/** Ends the run {@link startFakeSync} started. */
export function endFakeSync(id: string): void {
  const run = UNDER_WAY.get(id);
  const source = FIXTURE_SOURCES.find((row) => row.id === id);
  if (run === undefined || source === undefined) return;
  UNDER_WAY.delete(id);
  FINISHED.add(id);
  bridge?.emit("sync:state", { ...fakeStatus(source), run_id: run.run_id, last_outcome: "ok", last_changed: false });
}

/** `watch_sync` (#1384): the run under way, with one reading of its walk on the channel; `null` on an idle source. */
function watchSync(args: Record<string, unknown>): number | null {
  const id = String(args["sourceId"] ?? "");
  const run = UNDER_WAY.get(id);
  if (run === undefined) return null;
  const said: SyncProgress = { run_id: run.run_id, source_id: id, phase: "fetching", items: 1240, elapsed_ms: 83_000, message: null, walked: 120, of: 300, unit: "projects" };
  (args["progress"] as { onmessage?: (message: SyncProgress) => void } | undefined)?.onmessage?.(said);
  return run.run_id;
}

/** `sync_status` for one fixture source, derived from its last run, or the one under way. */
function fakeStatus(source: (typeof FIXTURE_SOURCES)[number]): SourceSyncStatus {
  const run = UNDER_WAY.get(source.id);
  return {
    source_id: source.id,
    running: run !== undefined,
    run_id: run?.run_id ?? source.last_run?.id ?? null,
    started_at: null,
    last_finished_at: run?.first ? null : (source.last_run?.finished_at ?? (run === undefined && !FINISHED.has(source.id) ? null : SYNCED_AT)),
    last_outcome: source.last_run?.outcome ?? null,
    next_run_at: source.next_run_at,
    backoff_until: null,
    last_changed: null,
  };
}

/** `list_sync_runs`, newest first, optionally scoped to one source. */
function fakeRuns(args: Record<string, unknown>): SyncRunRow[] {
  const sourceId = args["sourceId"];
  const runs: SyncRunRow[] = [
    ...FIXTURE_SOURCES.map((source) => source.last_run).filter((run) => run !== null),
    // An older TeamCity run the server never answered (#1478): the source
    // crate's "unreachable: …" around the HTTP client's message, whole request
    // URL and all, as a live TeamCity that was stopped produced it. The page
    // says "did not answer" and keeps this behind *Details*.
    {
      id: 88,
      source_id: "teamcity",
      trigger: "schedule",
      started_at: "2026-08-22T13:14:48Z",
      finished_at: "2026-08-22T13:15:18Z",
      outcome: "unreachable",
      upserted: 0,
      deleted: 0,
      swept: 0,
      error:
        "source: unreachable: error sending request for url (https://ci.tidewater.example/app/rest/builds?locator=defaultFilter%3Afalse%2Ccount%3A100%2CsinceBuild%3A(id%3A48211)%2Cbranch%3A(default%3Aany)&fields=build(id%2CbuildTypeId%2Cnumber%2Cstatus%2Cstate%2CbranchName%2CstartDate%2CfinishDate))",
      cursor_after: null,
    },
    // One still in flight, because "running" is a state the log has to be able
    // to draw and a fixture of finished runs can never show it.
    {
      id: 93,
      source_id: "mock",
      trigger: "manual",
      started_at: SYNCED_AT,
      finished_at: null,
      outcome: null,
      upserted: 0,
      deleted: 0,
      swept: 0,
      error: null,
      cursor_after: null,
    },
  ];
  return typeof sourceId === "string" ? runs.filter((run) => run.source_id === sourceId) : runs;
}

/**
 * The fixture external adapter (#1202) as `preview_install_adapter` and
 * `install_adapter` answer it: a path ending in `knobas-adapter.json` is
 * previewed and then installed, and `list_adapters` offers it from then on;
 * any other path is refused with a reason. The install is held to the hash
 * the preview showed (#2031).
 */
const FIXTURE_EXTERNAL: SourceDescriptor = descriptor({
  id: "wasm-fixture",
  adapter_kind: "wasm-fixture",
  name: "Harbour surveys",
  capabilities: [],
  adapter_version: "0.1.0",
  auth_methods: ["Pat"],
  min_sync_interval_secs: 60,
  by_hand_by_default: false,
  // Its custom role brings the page *Survey desk* (#2725), as the real fixture's does.
  roles: [{ role: "wasm-fixture:survey-desk", reads: [] as string[], page: { name: "Survey desk", pace: "5s" as const } }],
  // Its one write is its source action, *Book repair…* (#1407).
  write_ops: ["source_action"],
  entity_kinds: [{ id: "survey", label: "Survey", plural: "Surveys", monogram: "SV", full_sync_exhaustive: true }],
  // The rate's two fields are the host's (#2655): it offers them for a
  // component that declares neither, as a built-in's form has them.
  config_schema: {
    type: "object",
    properties: {
      fault: { type: "string", enum: ["none", "unauthorized", "unreachable", "swallow_sink"] },
      rate_per_sec: { type: "integer", minimum: 1, default: 5, title: "Requests per second", description: "How fast knobas sends this source's requests to its server." },
      rate_burst: { type: "integer", minimum: 1, default: 10, title: "Request burst", description: "How fast knobas sends this source's requests to its server." },
    },
    additionalProperties: false,
  },
});

/** Its artifact's hash, and the newer release's (`v0.2.0`). */
const FIXTURE_SHA = "5".repeat(64);
const NEWER_SHA = "6".repeat(64);

/** What a confirm sends back for a release (`confirm_sha256`): its artifact, hosts, limits and permissions as one string. */
function confirmOf(artifact: string, hosts: string[], permissions: AdapterPermission[] = []): string {
  return `${artifact}|${hosts.join(",")}|${permissions.map((p) => p.id).join(",")}`;
}

const SSO: AdapterPermission = { id: "credential", required: true, without: "Signing in to a harbour behind its SSO gateway fails." };

/**
 * What a manifest under a `/credential/` directory asks for (#2659): to see
 * the source's credential, required, with the author's sentence. One under
 * `/optional/` asks for that and for the passwords role, optional, which the
 * install and update dialogs offer a switch for (#2660) and Settings switches
 * later (#2661). Any other manifest asks for no permission.
 */
function permissionsOf(manifest: string): AdapterPermission[] {
  if (manifest.includes("/optional/")) {
    return [SSO, { id: "passwords", required: false, without: "Without it you can read surveys, but knobas offers none of the vault's entries as passwords." }];
  }
  // A password manager's adapter (#2668): it fills the passwords role only under this.
  if (manifest.includes("/vault/")) {
    return [{ id: "passwords", required: true, without: "No password of the harbour vault shows or copies." }];
  }
  return manifest.includes("/credential/") ? [SSO] : [];
}

/** The ids the reader switched off, as a confirm sends them; a required one is refused as the backend refuses it. */
function declinedOf(args: Record<string, unknown>, asks: AdapterPermission[]): string[] {
  const declined = Array.isArray(args["declined"]) ? (args["declined"] as unknown[]).map(String) : [];
  const required = asks.find((ask) => ask.required && declined.includes(ask.id));
  if (required) {
    throw { code: "invalid", message: `the permission "${required.id}" is required: the way to go without it is not to install the adapter`, source_id: null };
  }
  return declined;
}

/** What the fixture's manifest declares: its address, and a deadline it asks for. */
const FIXTURE_HOSTS = ["{base_url}"];
const FIXTURE_LIMITS = {
  deadline_secs: 60,
  deadline_asked: true,
  memory_mib: 256,
  memory_asked: false,
  kept_kib: 1024,
  kept_asked: false,
};

function previewFor(manifest: string): AdapterPreview {
  if (!manifest.endsWith("knobas-adapter.json")) {
    throw { code: "invalid", message: `cannot read the manifest ${manifest}: No such file or directory (os error 2)`, source_id: null };
  }
  if (FIXTURE_ADAPTERS.some((adapter) => adapter.adapter_kind === FIXTURE_EXTERNAL.adapter_kind)) {
    throw { code: "conflict", message: 'install refused: an adapter of kind "wasm-fixture" is already installed', source_id: null };
  }
  return {
    adapter_kind: FIXTURE_EXTERNAL.adapter_kind,
    name: FIXTURE_EXTERNAL.name,
    adapter_version: FIXTURE_EXTERNAL.adapter_version,
    interface_version: "1.0.0",
    source_url: manifest,
    tag: manifest.startsWith("https://") ? "v0.1.0" : null,
    artifact_sha256: FIXTURE_SHA,
    confirm_sha256: confirmOf(FIXTURE_SHA, FIXTURE_HOSTS, permissionsOf(manifest)),
    hosts: FIXTURE_HOSTS,
    roles: FIXTURE_EXTERNAL.roles,
    limits: FIXTURE_LIMITS,
    permissions: permissionsOf(manifest),
  };
}

/** The backend's refusal of a confirm the release no longer matches. */
const RELEASE_CHANGED = "the release changed after it was checked: its artifact, hosts, limits or permissions are not the ones shown";

function installAdapter(args: Record<string, unknown>) {
  const preview = previewFor(String(args["manifest"] ?? ""));
  const shown = String(args["sha256"] ?? "");
  if (shown !== preview.confirm_sha256) {
    throw {
      code: "invalid",
      message: RELEASE_CHANGED,
      source_id: null,
    };
  }
  const declined = declinedOf(args, preview.permissions);
  // Widened: the fixture rows are literal types, and this one is not among them.
  (FIXTURE_ADAPTERS as unknown[]).push(FIXTURE_EXTERNAL);
  const { roles: _roles, limits: _limits, name: _name, confirm_sha256: _confirm, permissions: asks, ...pin } = preview;
  const permissions = asks.map((ask) => ({ ...ask, held: !declined.includes(ask.id) }));
  INSTALLED.push({ ...pin, name: preview.name, sources: [], refused: null, fails: failsOf(preview.source_url), permissions, update: null, pages: pagesOf(FIXTURE_EXTERNAL) });
  return { ...pin, template: FIXTURE_EXTERNAL };
}

/** The names of the pages a template's custom roles bring (#2725), in claim order. */
function pagesOf(template: SourceDescriptor): string[] {
  return template.roles.flatMap((claim) => (claim.page ? [claim.page.name] : []));
}

/**
 * The installed adapter pages (#2725), as `installed_pages` answers them:
 * each page an adapter on offer declares, with the enabled sources that
 * claim its role, in the order the adapters are on offer (installed, #2727);
 * each page's sources in id order, and whether the reader hid its entry.
 */
function installedPages(hidden: ReadonlySet<string>): InstalledPage[] {
  const pages = FIXTURE_ADAPTERS.flatMap((template: SourceDescriptor) =>
    template.roles.flatMap((claim) =>
      claim.page
        ? [
            {
              role: claim.role,
              name: claim.page.name,
              adapter_kind: template.adapter_kind,
              // The descriptor's default pace (#2742), else knobas' own.
              pace: claim.page.pace ?? ("15s" as const),
              sources: answeredSources()
                // A source fills the role while it claims it and its last run missed none of its paths (#1199).
                .filter((source) => source.enabled && fills(source, claim.role))
                .map((source) => ({ id: source.id, display_name: source.display_name }))
                .sort((a, b) => a.id.localeCompare(b.id)),
              // Where its kinds' items open (#2740): the fixture's transfers, on the fixture's own page.
              item_paths: claim.role === FIXTURE_PAGE_ROLE ? { ...FIXTURE_ITEM_PATHS } : {},
              // What its adapter declares direct only (#2882): a waiting transfer's recovery with changes.
              direct_only: claim.role === FIXTURE_PAGE_ROLE ? [RECOVER_WITH_CHANGES] : [],
              readable: claim.role === FIXTURE_PAGE_ROLE,
              hidden: hidden.has(claim.role),
            },
          ]
        : [],
    ),
  );
  return pages;
}

/**
 * The static rules an installed adapter breaks (#2658). The real install
 * refuses such a release, so only one an older knobas installed has any; a
 * manifest under a `pre-rules/` folder stands for that install here, and
 * its row names the rule it breaks. Every other install keeps them all.
 */
function failsOf(manifest: string): string[] {
  if (!manifest.includes("/pre-rules/")) return [];
  return [
    'the write ops rule (write_ops): descriptor.write_ops declares "update_pagz", which is not a WriteOp identifier the SPI knows -- the UI renders its action bar from these, so a typo here is an action that silently never appears',
  ];
}

/**
 * The installed external adapters (#1209, #1210), which an install above
 * fills. The update check finds a newer release (`v0.2.0`) for one
 * installed from a URL; a local one is current. Update switches to it.
 */
const INSTALLED: AdapterStatus[] = [];

function installed(kind: unknown): AdapterStatus {
  const row = INSTALLED.find((r) => r.adapter_kind === kind);
  if (!row) throw { code: "not_found", message: `no external adapter of kind ${JSON.stringify(kind)} is installed`, source_id: null };
  return row;
}

function checkUpdates(): AdapterStatus[] {
  for (const row of INSTALLED) {
    row.update =
      row.tag !== null && row.tag !== "v0.2.0"
        ? { state: "available", tag: "v0.2.0", adapter_version: "0.2.0" }
        : { state: "current" };
  }
  return INSTALLED;
}

/**
 * The newer release beside the installed one (#2031): it may also reach
 * the harbour's survey archive, which the update dialog says before it
 * switches.
 */
function previewUpdate(args: Record<string, unknown>) {
  const row = installed(args["kind"]);
  const permissions = permissionsOf(row.source_url);
  const { permissions: held, pages: _pages, ...facts } = row;
  const now: AdapterPreview = {
    ...facts,
    confirm_sha256: confirmOf(row.artifact_sha256, row.hosts, permissions),
    roles: FIXTURE_EXTERNAL.roles,
    limits: FIXTURE_LIMITS,
    permissions: held.map(({ held: _held, ...ask }) => ask),
  };
  const available = row.update?.state === "available" ? row.update : null;
  const release: AdapterPreview = available
    ? {
        ...now,
        tag: available.tag,
        adapter_version: available.adapter_version,
        artifact_sha256: NEWER_SHA,
        confirm_sha256: confirmOf(NEWER_SHA, [...FIXTURE_HOSTS, "archive.harbour.example"], permissions),
        hosts: [...FIXTURE_HOSTS, "archive.harbour.example"],
      }
    : now;
  return { installed: now, release };
}

function updateOne(args: Record<string, unknown>): AdapterStatus {
  const { release } = previewUpdate(args);
  const row = installed(args["kind"]);
  if (String(args["sha256"] ?? "") !== release.confirm_sha256) {
    throw {
      code: "invalid",
      message: RELEASE_CHANGED,
      source_id: null,
    };
  }
  row.tag = release.tag;
  row.adapter_version = release.adapter_version;
  row.artifact_sha256 = release.artifact_sha256;
  row.hosts = release.hosts;
  row.update = null;
  // The release an update switches to passed install's rules (#2658).
  row.fails = [];
  // An earlier choice stays; a new ask is held unless its switch was turned off (#2660).
  const declined = declinedOf(args, release.permissions);
  row.permissions = release.permissions.map((ask) => {
    const was = row.permissions.find((old) => old.id === ask.id);
    return { ...ask, held: ask.required || (was === undefined ? !declined.includes(ask.id) : was.held) };
  });
  return row;
}

/** Settings' switch (#2661): an optional permission on or off; a required one, or one not asked for, refused as the backend refuses it. */
function switchPermission(args: Record<string, unknown>): AdapterStatus {
  const row = installed(args["kind"]);
  const id = String(args["permission"] ?? "");
  const ask = row.permissions.find((permission) => permission.id === id);
  if (!ask) throw { code: "invalid", message: `the adapter does not ask for the permission "${id}"`, source_id: null };
  if (ask.required) {
    throw { code: "invalid", message: `the permission "${id}" is required: the way to go without it is not to install the adapter`, source_id: null };
  }
  ask.held = args["held"] === true;
  return row;
}

function uninstallOne(args: Record<string, unknown>) {
  const row = installed(args["kind"]);
  INSTALLED.splice(INSTALLED.indexOf(row), 1);
  const at = (FIXTURE_ADAPTERS as unknown[]).indexOf(FIXTURE_EXTERNAL);
  if (at >= 0) (FIXTURE_ADAPTERS as unknown[]).splice(at, 1);
  return null;
}

let bridge: FakeBridge | null = null;

/** Hold the bridge, so a role view's *Sync now* can end its runs (#2106). */
export function attach(installed: FakeBridge): void {
  bridge = installed;
}
onFakeReset(() => {
  bridge = null;
  UNDER_WAY.clear();
  FINISHED.clear();
});

let changedRun = 900;

/**
 * Every enabled source's run ends having changed something, as a scheduled run that brought new rows does
 * (`?fake-hooks`' `endRuns`, for the still-rows trips, 2026-11-11): a role view shown reads again, a hidden one on its
 * return.
 */
export function endRunsChanged(): void {
  for (const source of FIXTURE_SOURCES.filter((row) => row.enabled)) {
    changedRun += 1;
    bridge?.emit("sync:state", { ...fakeStatus(source), run_id: changedRun, last_changed: true });
  }
}

/**
 * `sync_role` (#2106): one run per enabled fixture source that fills `role`
 * (claims it and missed none of its paths), id order, as the mirror answers.
 * Each run ends on `sync:state` a moment later, so *Syncing…* gives way to
 * *Sync now* again. `?fake-sync-held` keeps them going, for a screenshot.
 */
function syncRole(args: Record<string, unknown>): { source_id: string; run_id: number }[] {
  const role = String(args["role"] ?? "");
  const runs = FIXTURE_SOURCES.filter((source) => source.enabled && fills(source, role))
    .map((source) => source.id)
    .sort()
    .map((source_id, index) => ({ source_id, run_id: 191 + index }));
  if (!new URLSearchParams(location.search).has("fake-sync-held")) {
    setTimeout(() => {
      for (const run of runs) {
        const source = FIXTURE_SOURCES.find((row) => row.id === run.source_id)!;
        bridge?.emit("sync:state", { ...fakeStatus(source), run_id: run.run_id });
      }
    }, 1500);
  }
  return runs;
}

/**
 * `sync_all`, by `trigger_all`'s rule: each enabled source runs, for long enough to look at, but one only a person can make
 * answer gets no run. `?fake-sync-held` keeps them going, as for `sync_role`.
 */
function syncAll(): number[] {
  const on = FIXTURE_SOURCES.filter((source) => source.enabled && !signInFails(source.health.state));
  // Past every fixture's last run, which `sync_status` answers: a press must wait for each run's own ending.
  const runs = on.map((source, index) => ({ source, run_id: 291 + index }));
  for (const { source, run_id } of runs) {
    UNDER_WAY.set(source.id, { run_id, first: false });
    bridge?.emit("sync:state", fakeStatus(source));
  }
  if (!new URLSearchParams(location.search).has("fake-sync-held")) {
    setTimeout(() => {
      for (const { source, run_id } of runs) {
        UNDER_WAY.delete(source.id);
        bridge?.emit("sync:state", { ...fakeStatus(source), run_id });
      }
    }, 4000);
  }
  return runs.map((run) => run.run_id);
}

/** `?pw-second`'s source and its adapter (#2670): an external vault that fills the passwords role beside Pleasant. */
const VAULT_ADAPTER: SourceDescriptor = descriptor({
  id: "harbour-vault",
  adapter_kind: "harbour-vault",
  name: "Harbour vault (external)",
  capabilities: [],
  adapter_version: "0.1.0",
  auth_methods: ["Pat"],
  min_sync_interval_secs: 60,
  by_hand_by_default: false,
  roles: [{ role: "passwords", reads: ["read_secret"] }],
  write_ops: [],
  entity_kinds: [
    { id: "password_entry", label: "Secret entry", plural: "Secret entries", monogram: "SE", full_sync_exhaustive: true },
    { id: "password_folder", label: "Secret folder", plural: "Secret folders", monogram: "SF", full_sync_exhaustive: true },
  ],
  config_schema: { type: "object", properties: {} },
  passwords: VAULT_OFFERS,
});

/**
 * Reads `?fake-sources-healthy` before the bridge is installed: no source needs
 * the reader. The README's screenshots (`docs/screenshots/shots.txt`) ask for it,
 * because the refusing TeamCity and the missing Kuma token draw in err tone at
 * the foot of every page, which a shot of the credential flow wants and a picture
 * of Builds does not. `?pw-second` adds the Harbour vault beside them (#2670). `?fake-page` installs the fixture
 * adapter with one source of it, whose page then has its nav entry (#2726).
 */
export function seed(params: URLSearchParams): void {
  // `?fake-held-run`: Confluence's last run was held back for removing most
  // of its pages (#2702), the guest's answer to a credential that stopped
  // working, so Settings' source page shows the hold and *Accept removal*.
  // `?fake-held-run=added-again`: it was its first sync since the source was
  // added again over the pages it left (#3232), and `=second-run` a later one
  // that did not read everything either (#3249).
  if (params.has("fake-held-run")) {
    const wiki = FIXTURE_SOURCES.find((source) => source.id === "confluence")!;
    const again = params.get("fake-held-run") === "added-again";
    const second = params.get("fake-held-run") === "second-run";
    const hold = { kind: "page", plural: "pages", tombstones: again ? 3 : 58, live: 64, accepted: false, ...(again && { no_position: true }), ...(second && { never_handed: true, left_out: "comments not read: the search timed out" }) };
    wiki.health = {
      ...wiki.health,
      state: "unauthorized",
      detail: again
        ? `this run had no earlier sync to go on from, and the mirror already held items of the source. It would have removed ${hold.tombstones} of ${hold.live} pages that it did not find, so nothing was changed`
        : `this run would have removed ${hold.tombstones} of ${hold.live} pages from the mirror, so nothing was changed`,
      hold,
    };
    if (wiki.last_run) wiki.last_run = { ...wiki.last_run, outcome: "unauthorized", error: wiki.health.detail };
  }
  // `?fake-failed-run` (#2929): Jira's last run ended in `error`, while its health still holds the boards line an earlier
  // good run left out. Only Jira and Confluence stay, so the status bar names each source rather than a rollup.
  if (params.has("fake-failed-run")) {
    FIXTURE_SOURCES.splice(0, FIXTURE_SOURCES.length, ...FIXTURE_SOURCES.filter((source) => source.id === "jira" || source.id === "confluence"));
    const jira = FIXTURE_SOURCES.find((source) => source.id === "jira")!;
    if (jira.last_run) jira.last_run = { ...jira.last_run, outcome: "error", error: "the search answered 502 Bad Gateway" };
  }
  // `?fake-long-detail` (#2985): Jira's last sync left out ten long entries and *and 280 more*, 5,000 characters in all, as
  // an external adapter's line did on rc9; Confluence's last run failed with a reason as long. Settings › Sources draws
  // each in two lines; Jira's page draws its line whole.
  if (params.has("fake-long-detail")) {
    const long = `could not read ${Array.from({ length: 10 }, (_, i) => `space/ENG-${i}/archive/${"attachments-and-history-".repeat(19)}`).join(", ")} and 280 more`.slice(0, 5000);
    const jira = FIXTURE_SOURCES.find((source) => source.id === "jira")!;
    jira.health = { ...jira.health, state: "ok", detail: long };
    const wiki = FIXTURE_SOURCES.find((source) => source.id === "confluence")!;
    if (wiki.last_run) wiki.last_run = { ...wiki.last_run, outcome: "error", error: long };
  }
  if (params.has("pw-second") && !FIXTURE_SOURCES.some((source) => source.id === VAULT_SOURCE)) {
    FIXTURE_SOURCES.push({
      ...fixtureSource(VAULT_SOURCE, "harbour-vault", "Harbour vault", "https://vault.harbour.example", "ok", 2, 99, "Pat"),
      roles: [{ role: "passwords", reads: ["read_secret"] }],
    });
    FIXTURE_ADAPTERS.push(VAULT_ADAPTER);
  }
  // `?fake-page`: the fixture adapter installed, with one source of it whose yard is on (#2726), so its page has a nav
  // entry and `#/wasm-fixture.survey-desk` draws the yard: what a shot of the adapter page starts from. `?fake-page=<n>`
  // holds n transfers in the yard, a table of thousands for the frame budget (#2755).
  const yardRows = Number(params.get("fake-page"));
  if (Number.isFinite(yardRows) && yardRows > 0) holdYard(yardRows);
  // `?fake-page-joins=<n>` (#2773): each read of the yard brings n new transfers above the rest, for the anchor probe.
  const joins = Number(params.get("fake-page-joins"));
  if (Number.isFinite(joins) && joins > 0) joinYard(joins);
  // `?fake-page-trace=<n>` (#2806): each transfer's trace holds n entries (at most 500), a *Trace* tab to scroll.
  const traces = Number(params.get("fake-page-trace"));
  if (Number.isFinite(traces) && traces > 0) lengthenTraces(traces);
  // `?fake-page-passed-on` (#2978): a failed transfer fails at its second step and its steps after it pass the error on.
  if (params.has("fake-page-passed-on")) passOnFailures(true);
  // `?fake-page-actions` (#3015): a waiting transfer's row carries four actions, for the table's *…*.
  if (params.has("fake-page-actions")) carryFourActions(true);
  // `?fake-page-message=<n>` (#2853): each transfer's invoice holds n lines of goods, a message to scroll.
  const invoiceLines = Number(params.get("fake-page-message"));
  if (Number.isFinite(invoiceLines) && invoiceLines > 0) lengthenInvoices(invoiceLines);
  // `?fake-form=<n>` (#2878): each lane's *Settings* form widened to n fields, its bays moving on every two seconds and
  // the tab read at that pace: the form of 40 fields the frame budget types into while reads land.
  const formFields = Number(params.get("fake-form"));
  if (Number.isFinite(formFields) && formFields > 0) widenLaneForms(formFields);
  // `?fake-choices=<n>` (#3018): widens the lane form's choice field to n options for screenshots and QA.
  const formChoices = Number(params.get("fake-choices"));
  if (Number.isFinite(formChoices) && formChoices > 0) widenLaneChoices(formChoices);
  // `?fake-page-picture=large|gone|refused|shapes|big|small` (#2866, #2902, #2981): how the read of every transfer's
  // picture ends, for a shot of its line, or a picture with a mark of each shape, or a model large or small, in its place.
  drawPicturesAs(params.get("fake-page-picture"));
  // `?fake-page-zone=UTC` (#3002): the yard's views say their times in that zone.
  const zone = params.get("fake-page-zone");
  if (params.has("fake-page") && !FIXTURE_ADAPTERS.some((adapter) => adapter.adapter_kind === "wasm-fixture")) {
    const manifest = "/releases/harbour/knobas-adapter.json";
    installAdapter({ manifest, sha256: previewFor(manifest).confirm_sha256 });
    handlers()["add_source"]!({
      input: { id: "yard", display_name: "Harbour yard", adapter_kind: "wasm-fixture", base_url: "https://yard.example", auth_kind: "Pat", config: { lanes: true, ...(zone === null ? {} : { zone }) }, sync_interval_secs: 900, enabled: true },
    });
  }
  if (!params.has("fake-sources-healthy")) return;
  for (const source of FIXTURE_SOURCES) {
    source.health = { ...source.health, state: "ok", detail: null, secret_expires_at: null };
    if (source.last_run) source.last_run = { ...source.last_run, outcome: "ok", error: null };
  }
}

/** The key a page's answer is held under: the source, the page, the path and the kept view state, in one order. */
function heldPageKey(sourceId: string, address: PageAddress): string {
  const state = Object.entries(address.state)
    .filter(([key]) => FIXTURE_PAGE_STATE_KEYS.includes(key))
    .map(([key, values]) => [key, [...new Set(values.filter((value) => value !== ""))].sort()] as const)
    .filter(([, values]) => values.length > 0)
    .sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
  return JSON.stringify([sourceId, address.page, address.path, state]);
}

/** This feature's commands. */
export function handlers(): Handlers {
  // The page answers held (#2730), per window: by source, path and the view state as the adapter is handed it.
  const heldPages = new Map<string, ShownView>();
  // When the fake's page sources last synced (#2738): a minute before the window opened.
  const pageSyncedAt = new Date(Date.now() - 60_000).toISOString();
  // The reader's pace per source (#2743), per window as the held answers are.
  const pagePaces = new Map<string, Pace>();
  const keeps = new Map<string, Map<string, Keep>>();
  // *Ask before every write* per source (#2750), per window: the sources it is on for.
  const asksFirst = new Set<string>();
  // The view of a *values by step* block picked on a page (#2863), by role, per window; an uninstall drops its adapter's.
  const valuesViews = new Map<string, ValuesView>();
  // The pages whose nav entry the reader hid (#2727), by role, per window; an uninstall drops its adapter's.
  const hiddenPages = new Set<string>();
  // The sources whose *Count on the navigation* is off (#2741), per window.
  const uncounted = new Set<string>();
  // `?fake-page-silent` (#2737): each source's rail answers its first read and none after, so a press or a tick shows a
  // silent source keeping its rows under the line that says why.
  const silentRails = new URLSearchParams(globalThis.location?.search).has("fake-page-silent");
  const railsRead = new Set<string>();
  return {
    // The sources cockpit. Seven sources, one of them refusing its credential
    // and one with a PAT running out, because those are the two rows a person
    // has to *do* something about and they are the ones a screenshot has to be
    // able to show.
    list_sources: () => answeredSources(),
    list_adapters: () => FIXTURE_ADAPTERS,
    preview_install_adapter: (args) => previewFor(String(args["manifest"] ?? "")),
    install_adapter: (args) => installAdapter(args),
    list_installed_adapters: () => INSTALLED,
    installed_pages: () => installedPages(hiddenPages),
    // Each page's counts (#2741), as the mirror would count them: a yard's waiting and failed transfers, summed over
    // its enabled sources whose switch is on.
    page_counts: () =>
      installedPages(hiddenPages).map((page) => {
        const yards = page.sources.filter((one) => {
          if (uncounted.has(one.id)) return false;
          const config = (answeredSources().find((source) => source.id === one.id)?.config ?? {}) as Record<string, unknown>;
          return config["lanes"] === true;
        });
        const per = fakeYardCounts();
        return {
          role: page.role,
          counts: [
            { tone: "warn" as const, count: per.warn * yards.length },
            // The failed ones can be read (#3020): the nav counts the unread.
            { tone: "err" as const, count: yards.reduce((sum, yard) => sum + fakeUnread(yard.id).reduce((all, one) => all + one.count, 0), 0) },
          ],
        };
      }),
    // The reader's marks (#3020), kept by the fake as the backend keeps them: local, for the transfers of its mirror.
    mark_items_read: (args) => fakeMark(args["scope"] as ItemMarkScope, answeredSources().filter((one) => one.adapter_kind === "wasm-fixture").map((one) => one.id)),
    mark_items_unread: (args) => fakeUnmark(args["items"] as string[], args["at"] as string | undefined),
    mark_item_opened: (args) => fakeOpened(String(args["sourceId"] ?? ""), args["address"] as PageAddress),
    items_stand: (args) => fakeStand(String(args["sourceId"] ?? ""), args["items"] as string[]),
    page_unread: (args) => fakeUnread(String(args["sourceId"] ?? "")),
    counted_on_nav: (args) => !uncounted.has(String(args["id"] ?? "")),
    set_counted_on_nav: (args) => {
      const id = String(args["id"] ?? "");
      if (args["on"] === false) uncounted.add(id);
      else uncounted.delete(id);
      return !uncounted.has(id);
    },
    set_page_hidden: (args) => {
      const role = String(args["role"] ?? "");
      if (!installedPages(hiddenPages).some((page) => page.role === role)) throw { code: "not_found", message: `no installed adapter brings a page for ${role}`, source_id: null };
      if (args["hidden"] === true) hiddenPages.add(role);
      else hiddenPages.delete(role);
      return hiddenPages.has(role);
    },
    // The view of an address on the fixture's page (#2726), as the fixture answers it, held as the backend holds it (#2730).
    page_view: (args) => {
      const id = String(args["sourceId"] ?? "");
      const view = fakePageView(answeredSources().find((source) => source.id === id), id, args["address"] as PageAddress);
      // A list narrowed to its unread items (#3020) is the mirror's and held nowhere.
      if (args["unread"] !== undefined) return view === null ? null : fakeNarrowed(view, id);
      if (view !== null) heldPages.set(heldPageKey(id, args["address"] as PageAddress), { ...view, held_at: new Date().toISOString() });
      return view;
    },
    // A form's *Test* (#2874): sent directly, answered at once, kept nowhere, as the fixture answers it.
    // A transfer's *Recover with changes…* (#2882), else a lane's *Test* or direct *Save*.
    direct_action: (args) => fakeYardDirect(args["action"] as DirectAction) ?? fakeLaneDirect(args["action"] as DirectAction),
    // A transfer's message (#2842): its bytes, and the steps the fake knows run on them, as the fixture's.
    loose_bytes: (args) => {
      const at = args["at"] as LooseAt;
      if (!("page" in at)) throw { code: "invalid", message: `${String(args["sourceId"] ?? "")}'s adapter reads no loose files`, source_id: null };
      const file = args["file"] as LooseFile;
      return fakePictureBytes(file.key) ?? fakeLooseBytes(at.page.path, file);
    },
    loose_piped: (args) => {
      const at = args["at"] as LooseAt;
      if (!("page" in at)) throw { code: "invalid", message: `${String(args["sourceId"] ?? "")}'s adapter reads no loose files`, source_id: null };
      return fakeLoosePiped(at.page.path, args["file"] as LooseFile, (args["steps"] ?? []) as PipeStep[]);
    },
    // Its *Download* (#2849): the run's name, as the backend saves it; a failed run is refused with its step.
    loose_piped_save: (args) => {
      const at = args["at"] as LooseAt;
      if (!("page" in at)) throw { code: "invalid", message: `${String(args["sourceId"] ?? "")}'s adapter reads no loose files`, source_id: null };
      const run = fakeLoosePiped(at.page.path, args["file"] as LooseFile, (args["steps"] ?? []) as PipeStep[]);
      if (run.outcome === "failed") throw { code: "invalid", message: `step ${run.failure.index + 1}, ${run.failure.name}, failed: ${run.failure.error}`, source_id: null };
      const bare = run.name.slice(run.name.lastIndexOf("/") + 1);
      // A name with no ending takes its content type's (#2891), as the backend's `named_by_type`.
      const typed = typeAfter((args["steps"] ?? []) as PipeStep[], (args["file"] as LooseFile).content_type ?? null);
      const own = bare.lastIndexOf(".") > 0 ? bare : `${bare}${contentEnding(typed) ?? ""}`;
      // A later file at its path saves under its count (#2869), as the backend's `counted`: before the first dot past the start.
      const version = typeof args["version"] === "number" ? args["version"] : 1;
      const dot = own.indexOf(".", 1);
      const counted = version > 1 ? (dot < 0 ? `${own}-${version}` : `${own.slice(0, dot)}-${version}${own.slice(dot)}`) : own;
      const name = typeof args["name"] === "string" ? args["name"] : counted;
      return `~/Downloads/${name.slice(name.lastIndexOf("/") + 1)}`;
    },
    // The rail of a source's page (#2735), as the fixture answers it.
    page_rail: (args) => {
      const id = String(args["sourceId"] ?? "");
      if (silentRails && railsRead.has(id)) throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: id };
      railsRead.add(id);
      return fakePageRail(answeredSources().find((source) => source.id === id), id, String(args["page"] ?? ""));
    },
    // A source's keep times (#2752): the fixture's transfers rest when done or failed.
    source_keeps: (args) => fakeKeeps(answeredSources(), keeps, String(args["sourceId"] ?? "")),
    set_source_keep: (args) => {
      const id = String(args["sourceId"] ?? "");
      const at = `${String(args["kind"] ?? "")}\0${String(args["state"] ?? "")}`;
      const kept = keeps.get(id) ?? new Map<string, Keep>();
      const keep = (args["keep"] ?? null) as Keep | null;
      if (keep === null) kept.delete(at);
      else kept.set(at, keep);
      keeps.set(id, kept);
      return fakeKeeps(answeredSources(), keeps, id);
    },
    // A lane's keep times (#2753): the lane's and each flow's, inheriting the source's.
    parent_keeps: (args) => fakeParentKeeps(answeredSources(), keeps, String(args["sourceId"] ?? ""), String(args["parent"] ?? "")),
    set_parent_keep: (args) => {
      const id = String(args["sourceId"] ?? "");
      const parent = String(args["parent"] ?? "");
      const group = args["group"] === null || args["group"] === undefined ? "" : String(args["group"]);
      const at = `${String(args["kind"] ?? "")}\0${String(args["state"] ?? "")}\0${parent}\0${group}`;
      const kept = keeps.get(id) ?? new Map<string, Keep>();
      const keep = (args["keep"] ?? null) as Keep | null;
      if (keep === null) kept.delete(at);
      else kept.set(at, keep);
      keeps.set(id, kept);
      return fakeParentKeeps(answeredSources(), keeps, id, parent);
    },
    // The rows of a page's table past the mirror (#2747), read from the fixture's log.
    page_older: (args) => {
      const id = String(args["sourceId"] ?? "");
      return fakePageOlder(answeredSources().find((source) => source.id === id), id, args["address"] as PageAddress, String(args["table"] ?? ""), String(args["before"] ?? ""), Number(args["count"] ?? 50));
    },
    // The rows a watch's read left out, by their keys (#2766), as the fixture answers them.
    page_rows: (args) => {
      const id = String(args["sourceId"] ?? "");
      return fakePageRows(answeredSources().find((source) => source.id === id), id, args["address"] as PageAddress, String(args["table"] ?? ""), (args["keys"] ?? []) as string[]);
    },
    // The children of a call tree's row (#2982), as the fixture answers them.
    page_branch: (args) => {
      const id = String(args["sourceId"] ?? "");
      return fakePageBranch(answeredSources().find((source) => source.id === id), id, args["address"] as PageAddress, String(args["key"] ?? ""));
    },
    // A watch's catch-up (#2746): the fake's mirror is its draw, which the fixture's sync keeps current, so nothing
    // is asked.
    page_catch_up: () => ({ asked: [], run_in_flight: false }),
    // The rail drawn from the fake mirror (#2739), asking the source nothing.
    page_rail_drawn: (args) => fakeRailDraw(answeredSources().find((source) => source.id === String(args["sourceId"] ?? "")), String(args["page"] ?? "")),
    // The last answer `page_view` read for the address (#2730); else the address drawn from the mirror, as of the last
    // sync (#2738); else `null`. Every answer held here was read after the fake's one sync, so a held one comes first.
    page_held: (args) => {
      const id = String(args["sourceId"] ?? "");
      const address = args["address"] as PageAddress;
      if (args["unread"] !== undefined) {
        const whole = fakePageDraw(answeredSources().find((source) => source.id === id), address);
        return whole === null ? null : { ...fakeNarrowed(whole, id), held_at: pageSyncedAt, drawn: true };
      }
      const held = heldPages.get(heldPageKey(id, address));
      if (held !== undefined) return held;
      const drawn = fakePageDraw(answeredSources().find((source) => source.id === id), address);
      return drawn === null ? null : { ...drawn, held_at: pageSyncedAt, drawn: true };
    },
    // The reader's pace for a source's page (#2743): a setting row per source, none until chosen.
    page_pace: (args) => pagePaces.get(String(args["id"] ?? "")) ?? null,
    set_page_pace: (args) => {
      const id = String(args["id"] ?? "");
      const pace = (args["pace"] ?? null) as Pace | null;
      if (pace === null) pagePaces.delete(id);
      else pagePaces.set(id, pace);
      return pace;
    },
    // *Ask before every write* (#2750): a setting row per source, off until turned on.
    page_asks_first: (args) => asksFirst.has(String(args["id"] ?? "")),
    set_page_asks_first: (args) => {
      const id = String(args["id"] ?? "");
      if (args["on"] === true) asksFirst.add(id);
      else asksFirst.delete(id);
      return asksFirst.has(id);
    },
    // The view of a *values by step* block picked on a page (#2863): a setting row per page, none until picked.
    page_values_view: (args) => valuesViews.get(String(args["page"] ?? "")) ?? null,
    set_page_values_view: (args) => {
      const view = args["view"] as ValuesView;
      valuesViews.set(String(args["page"] ?? ""), view);
      return view;
    },
    check_adapter_updates: () => checkUpdates(),
    preview_update_adapter: (args) => previewUpdate(args),
    update_adapter: (args) => updateOne(args),
    switch_adapter_permission: (args) => switchPermission(args),
    uninstall_adapter: (args) => {
      for (const role of [...hiddenPages]) if (role.startsWith(`${String(args["kind"] ?? "")}:`)) hiddenPages.delete(role);
      for (const role of [...valuesViews.keys()]) if (role.startsWith(`${String(args["kind"] ?? "")}:`)) valuesViews.delete(role);
      return uninstallOne(args);
    },
    credential_health: () => answeredSources().map((source) => source.health),
    sync_status: () => answeredSources().map((source) => fakeStatus(source)),
    list_sync_runs: (args) => fakeRuns(args),
    db_stats: () => FIXTURE_DB_STATS,
    sync_now: () => 91,
    watch_sync: (args) => watchSync(args),
    // As the scheduler does: a running `sync:state` before it answers, and its end a moment later (F-645).
    sync_all: () => syncAll(),
    sync_role: (args) => syncRole(args),
    reindex_fts: () => null,
    // A source added in this window goes (#2727: its page's entry with it); a seeded one stays, as before.
    delete_source: (args) => {
      const id = String(args["id"] ?? "");
      const at = FIXTURE_SOURCES.findIndex((row) => row.id === id);
      if (at >= 0 && !SEEDED.has(id)) (FIXTURE_SOURCES as unknown[]).splice(at, 1);
      return null;
    },
    // Stored for the session (#2440), so a page opened after turning it off draws its embeds as placeholders.
    run_embedded_html: (args) => !EMBEDS_OFF.has(String(args["id"] ?? "")),
    set_run_embedded_html: (args) => {
      const id = String(args["id"] ?? "");
      if (args["on"] === false) EMBEDS_OFF.add(id);
      else EMBEDS_OFF.delete(id);
      return !EMBEDS_OFF.has(id);
    },
    // Answered, never stored for a seeded source: the row the page draws next is the fixture's
    // with the patch laid over it, which is what `update_source` answers. A source added in this
    // window keeps it (#2727: switched off, it stops filling its page).
    update_source: (args) => {
      const id = String(args["id"] ?? "");
      const at = FIXTURE_SOURCES.findIndex((row) => row.id === id);
      const source = FIXTURE_SOURCES[at];
      if (!source) throw { code: "not_found", message: `no source ${id}`, source_id: id };
      const patch = (args["patch"] ?? {}) as Record<string, unknown>;
      const set = Object.fromEntries(Object.entries(patch).filter(([, value]) => value !== null && value !== undefined));
      const next = { ...source, ...set };
      if (!SEEDED.has(id)) (FIXTURE_SOURCES as unknown[])[at] = next;
      return next;
    },
    // Refused while a held removal waits, as the command is (#3137).
    backfill_source: (args) => {
      const id = String(args["sourceId"] ?? "");
      if (FIXTURE_SOURCES.find((row) => row.id === id)?.health.hold) {
        throw {
          code: "unauthorized",
          message: "a removal on this source waits for your answer. Accept it, or re-enter the credential and press Sync now. When that sync has ended, press Backfill again.",
          source_id: id,
        };
      }
      return 94;
    },
    // The accept is answered and kept on the fixture, and starts the run it
    // lets through, as the command does: a running `sync:state`, whose end a
    // moment later drops the hold (`?fake-sync-held` keeps it going, for a
    // screenshot). No run removes anything here.
    accept_tombstones: (args) => {
      const id = String(args["sourceId"] ?? "");
      const source = FIXTURE_SOURCES.find((row) => row.id === id);
      const hold = source?.health.hold;
      if (!source || !hold) throw { code: "not_found", message: `source ${id} has no held run to accept`, source_id: id };
      const { others = [], ...first } = args["shown"] as typeof hold;
      const covered = (held: { kind: string; tombstones: number }) =>
        [first, ...others].some((seen) => seen.kind === held.kind && held.tombstones <= seen.tombstones);
      if (![hold, ...(hold.others ?? [])].every(covered)) {
        throw {
          code: "not_found",
          message: "what would be removed has changed since this page showed it. Look at the new numbers and press Accept removal again.",
          source_id: id,
        };
      }
      source.health = { ...source.health, hold: { ...hold, accepted: true } };
      bridge?.emit("source:health", source.health);
      bridge?.emit("sync:state", { ...fakeStatus(source), running: true, run_id: 95 });
      if (!new URLSearchParams(location.search).has("fake-sync-held")) {
        setTimeout(() => {
          const { hold: _spent, ...rest } = source.health;
          source.health = { ...rest, state: "ok", detail: null };
          bridge?.emit("source:health", source.health);
          bridge?.emit("sync:state", { ...fakeStatus(source), run_id: 95 });
        }, 4000);
      }
      return 95;
    },
    // Writes are answered, never performed: the fixture has no keychain and no
    // database, and a QA pass that appeared to save a credential would be the
    // most misleading thing in this file.
    set_source_secret: (args) => ({
      source_id: String(args["id"] ?? "mock"),
      state: "ok",
      checked_at: SYNCED_AT,
      detail: null,
      secret_expires_at: null,
    }),
    test_source: () => ({
      ok: true,
      account: "mara.oyelaran",
      server_version: "9.12.4",
      secret_expires_at: null,
      error: null,
      code: null,
      elapsed_ms: 214,
      // The connection note (#326): the Epic Link clause, which is the one
      // thing a real Jira says that nothing else on the report does. The
      // demo's "saved" source has no id configured, so it is the gap arm.
      detail: "Epic Link customfield_10101 found but not configured: epic membership is not mirrored",
      // What a real Jira reports about itself (#297): the Epic Link custom
      // field id, which the Add-source dialog puts in the empty field.
      discovered: { epic_link_field: "customfield_10101" },
    }),
    // Stored, unlike the other writes (#1406): the row joins `list_sources`, so
    // a source of an adapter just installed opens its page under `?fake-ipc`.
    add_source: (args) => {
      const input = (args["input"] ?? {}) as Record<string, unknown>;
      const id = String(input["id"] ?? "new");
      if (FIXTURE_SOURCES.some((row) => row.id === id)) {
        throw { code: "conflict", message: `a source called ${id} already exists`, source_id: id };
      }
      const adapter = FIXTURE_ADAPTERS.find((row) => row.adapter_kind === input["adapter_kind"]);
      const row: SourceSummary = {
        ...FIXTURE_SOURCES[0]!,
        id,
        adapter_kind: String(input["adapter_kind"] ?? "mock"),
        display_name: String(input["display_name"] ?? "New source"),
        base_url: String(input["base_url"] ?? ""),
        // Echoed, not inherited from the spread fixture: the form submits an
        // `auth_kind` and the row it draws afterwards has to be the source the
        // person just described, or the QA harness disagrees with itself one
        // render apart.
        auth_kind: (input["auth_kind"] ?? null) as AuthMethod | null,
        config: (input["config"] ?? {}) as Record<string, unknown>,
        sync_interval_secs: Number(input["sync_interval_secs"] ?? 900),
        sync_by_hand: input["sync_by_hand"] === true,
        enabled: input["enabled"] !== false,

        health: { source_id: id, state: "ok", checked_at: SYNCED_AT, detail: null, secret_expires_at: null },
        // The adapter's claims and kinds, as `list_sources` takes them from its template.
        roles: adapter === undefined ? [] : adapter.roles,
        role_misses: [],
        kinds: adapter?.entity_kinds ?? KIND_INFO,
        item_count: 0,
        last_run: null,
        next_run_at: null,
      };
      // Widened: the fixture rows are literal types, and this one is not among them.
      (FIXTURE_SOURCES as unknown[]).push(row);
      return row;
    },
  };
}

keepSeed(FIXTURE_SOURCES, FIXTURE_ADAPTERS, INSTALLED, EMBEDS_OFF);
