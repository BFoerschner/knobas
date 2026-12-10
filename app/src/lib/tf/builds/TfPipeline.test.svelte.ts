/**
 * The pipeline page (#851) over the IPC mirror: the header with the source's
 * word, the repository and the triggers; the history chart and its facts;
 * runs by day with the job's chip and the filter; older history on demand;
 * a run started here drawn queued at once; and the Parameters and Triggers
 * tabs over the live settings read.
 */
import { flushSync, mount, unmount, type Snippet } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { PipelineRow, PipelineSettings, RunRow } from "../../ipc/entity";
import type { QueuedWrite, SourceDescriptor, SourceSummary, WriteOpPayload } from "../../ipc/sources";
import { credentialSaved } from "../../shell/credential-saved.svelte";
import { health } from "../../shell/health.svelte";
import { toasts } from "../../shell/toasts.svelte";
import { echoEvents, echoFollower } from "../echo-events.fixture";
import { forgetEchoes, echoWrite, echoesOn } from "../queued.svelte";
import type { PipelinePorts } from "./pipeline-ports";
import { QUEUED_RUN } from "./pipeline";
import TfPipeline from "./TfPipeline.svelte";
import { detailOf } from "../refresh.fixture";
import { pageContext } from "../kept-pages.svelte";
import { runsRead } from "./runs-read.svelte";

let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  health.replace([]);
  if (page) unmount(page);
  page = null;
  target.remove();
  forgetEchoes();
  runsRead.forget();
});

async function settle() {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

const today = (h: number, m = 0) => {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate(), h, m).toISOString();
};
const daysAgo = (n: number, h: number) => {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - n, h).toISOString();
};

function run(no: number, tone: "ok" | "err", started: string, extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: `teamcity:build:${no}`,
    number: String(no),
    state: { text: tone === "err" ? "FAILURE" : "SUCCESS", tone },
    branch: "main",
    started,
    finished: started,
    duration_seconds: 240,
    updated_at: started,
    web_url: null,
    trigger: null,
    started_by: null,
    started_by_me: false,
    revision: null,
    commit_id: null,
    agent: null,
    current_step: null,
    tests: null,
    ...extra,
  };
}

const RUNS: RunRow[] = [
  run(1187, "err", today(0, 5), {
    branch: "feature/PAY-231-sepa-retry",
    duration_seconds: 252,
    trigger: "change",
    revision: "a41f2c0e9b8d7c6a",
    tests: { failed: 1, passed: 41, ignored: 0 },
  }),
  run(1186, "ok", daysAgo(1, 18), {
    duration_seconds: 241,
    trigger: "person",
    started_by: "mara",
    started_by_me: true,
    tests: { failed: 0, passed: 42, ignored: 2 },
  }),
  run(1185, "err", daysAgo(1, 17), { branch: "feature/PAY-231-sepa-retry", duration_seconds: 268 }),
  ...Array.from({ length: 31 }, (_, i) => run(1184 - i, "ok", daysAgo(3, 12), { duration_seconds: 200 + i })),
];

const PIPELINE: PipelineRow = {
  entity_id: "teamcity:buildType:Payout_IntegrationTests",
  source_id: "teamcity",
  source_name: "TeamCity",
  name: "Payout_IntegrationTests",
  group: "Payouts",
  path: ["Payments", "Payouts"],
  pinned: false,
  web_url: "http://ci.example/buildConfiguration/Payout_IntegrationTests",
  recent: RUNS.slice(0, 12),
};

const SETTINGS: PipelineSettings = {
  repositories: [
    { name: "payout-service", url: "http://gitea.example/tidewater/payout-service.git", default_branch: "refs/heads/main", entity_id: "gitea:repo:tidewater/payout-service" },
  ],
  triggers: [
    { name: "VCS", facts: [{ label: "Branch filter", value: "+:refs/heads/*", tone: null }], disabled: false },
    { name: "Schedule", facts: [{ label: "When", value: "daily at 02:00", tone: null }], disabled: false },
  ],
  parameters: [
    { name: "env", value: "staging", inherited: false, secret: false, editable: true, description: null },
    { name: "deploy.token", value: "", inherited: true, secret: true, editable: true, description: null },
  ],
  parameter_write_op: "set_parameter",
  parameter_specs: [
    {
      name: "env",
      label: null,
      hint: null,
      kind: {
        type: "select",
        options: [
          { value: "staging", label: null },
          { value: "prod-dryrun", label: null },
        ],
      },
    },
    { name: "deploy.token", label: null, hint: null, kind: { type: "text" } },
  ],
  chain: [],
  steps: [],
};

const DESCRIPTOR = {
  adapter_kind: "teamcity",
  entity_kinds: [{ id: "build_config", label: "Build configuration" }],
  payload_paths: [{ kind: "build_config", frame: "pipeline" }],
} as unknown as SourceDescriptor;

const SOURCE = {
  id: "teamcity",
  adapter_kind: "teamcity",
  health: { source_id: "teamcity", state: "ok", checked_at: null, detail: null, secret_expires_at: null },
} as unknown as SourceSummary;

interface Drawn {
  pinned: number;
  writes: WriteOpPayload[];
  olderAsked: string[];
  /** How many times the runs were read. */
  reads: number;
  /** How many times the page asked the list to read its pipeline's row again (#2137). */
  rowReads: number;
  /** Fire `sync:state` as the shell hears it; `null` once the page stopped listening. */
  sync: ((payload: unknown) => void) | null;
  /** What the next runs read answers. */
  next: RunRow[] | Error | Promise<RunRow[]>;
  /** Open another pipeline in the same page. */
  goPipeline: (pipeline: PipelineRow) => void;
  /** Move the page to another address under the pipeline, as a tab click does. */
  go: (rest: string[]) => void;
}

function draw(
  rest: string[] = [PIPELINE.entity_id],
  job: string | null = "PAY-231",
  overrides: Partial<PipelinePorts> = {},
  older: RunRow[][] = [[run(1150, "ok", daysAgo(9, 9))], []],
  sync?: Snippet,
  visible?: () => boolean,
): Drawn {
  const drawn: Drawn = { pinned: 0, writes: [], olderAsked: [], reads: 0, rowReads: 0, sync: null, next: RUNS, go: () => {}, goPipeline: () => {} };
  const ports: PipelinePorts = {
    older: (_id, before) => {
      drawn.olderAsked.push(before);
      return Promise.resolve(older.shift() ?? []);
    },
    settings: () => Promise.resolve(SETTINGS),
    adapters: () => Promise.resolve([DESCRIPTOR]),
    sources: () => Promise.resolve([SOURCE]),
    syncStatus: () => Promise.resolve([]),
    jobBranches: () => Promise.resolve(["feature/PAY-231-sepa-retry"]),
    submitWrite: (payload) => {
      drawn.writes.push(payload);
      return Promise.resolve({ id: 41 } as QueuedWrite);
    },
    openExternal: () => Promise.resolve(),
    presets: () => Promise.resolve([]),
    savePreset: (preset) => Promise.resolve(preset),
    deletePreset: () => Promise.resolve(),
    repoBranches: () => Promise.resolve(["main", "feature/PAY-231-sepa-retry", "release/1.9"]),
    runParameters: () => Promise.resolve([]),
    listen: (event, handler) => {
      if (event !== "sync:state") return Promise.resolve(() => {});
      const fire = (payload: unknown) => handler({ payload });
      drawn.sync = fire;
      return Promise.resolve(() => {
        if (drawn.sync === fire) drawn.sync = null;
      });
    },
    follower: () => ({ follow: () => () => {} }),
    refusedWrites: () => Promise.resolve([]),
    getEntity: (id) => Promise.resolve(detailOf(id, { refreshes: true })),
    ...overrides,
  };
  const runs = () => {
    drawn.reads += 1;
    const next = drawn.next;
    return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
  };
  const rereadRow = () => void (drawn.rowReads += 1);
  const props = $state({ pipeline: PIPELINE, rest, job, runs, onpin: () => (drawn.pinned += 1), rereadRow, ports, sync });
  drawn.go = (next) => {
    props.rest = next;
    flushSync();
  };
  drawn.goPipeline = (next) => {
    props.pipeline = next;
    props.rest = [next.entity_id];
    flushSync();
  };
  page = mount(TfPipeline, { target, props, ...(visible ? { context: pageContext(visible) } : {}) });
  return drawn;
}

const button = (words: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.replace(/\s+/g, " ").trim() === words);

test("runs come by day, a run on the job's branch carries the job's chip, and the result chips filter", async () => {
  draw();
  await settle();
  const heads = [...target.querySelectorAll(".tf-dayh")].map((h) => h.textContent);
  expect(heads.slice(0, 2)).toEqual(["Today", "Yesterday"]);
  const first = target.querySelector(".tf-runs tbody tr")!;
  expect(first.textContent).toContain("#1187");
  expect(first.querySelector(".tf-jobchip-sm")?.textContent).toBe("PAY-231");
  expect(first.querySelector("a.tf-btn")?.getAttribute("href")).toMatch(/\/log$/);
  expect(first.textContent).toContain("Run again…");

  button("Failed")!.click();
  flushSync();
  const numbers = [...target.querySelectorAll(".tf-runs tbody tr .tf-run-no b")].map((b) => b.textContent);
  expect(numbers).toEqual(["#1187", "#1185"]);
  expect(target.querySelector(".tf-fcount")?.textContent).toContain("2");
});

test("a failed older read says so and offers to try again", async () => {
  draw(undefined, null, { older: () => Promise.reject({ code: "unreachable", message: "connection refused" }) });
  await settle();
  button("Older runs")!.click();
  await settle();
  expect(target.querySelector(".tf-older")?.textContent).toContain("Older runs could not be read: connection refused");
  expect(button("Try again")).toBeDefined();
});

// -- a sync finishing reads again (#1450) ---------------------------------------

/** A `sync:state` payload for `source`. */
const synced = (source: string, running = false) => ({
  source_id: source,
  running,
  run_id: running ? 7 : null,
  started_at: null,
  last_finished_at: new Date().toISOString(),
  last_outcome: running ? null : "ok",
  next_run_at: null,
  backoff_until: null,
});

/** The first run as the mirror held it in flight, then finished. */
const RUNNING: RunRow[] = [run(1188, "ok", today(0, 30), { finished: null, duration_seconds: null, state: { text: "running", tone: "info" } }), ...RUNS];
const FINISHED: RunRow[] = [run(1188, "ok", today(0, 30), { duration_seconds: 300 }), ...RUNS];

const firstRow = () => target.querySelector(".tf-runs tbody tr")!;

test("of two reads again, the later one's answer stands even when the earlier one answers last", async () => {
  const drawn = draw();
  await settle();
  let answerFirst: (rows: RunRow[]) => void = () => {};
  drawn.next = new Promise<RunRow[]>((resolve) => (answerFirst = resolve));
  drawn.sync!(synced("teamcity"));
  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity"));
  await settle();
  answerFirst(RUNNING);
  await settle();
  expect(firstRow().textContent).toContain("#1188");
  expect(firstRow().textContent).not.toContain("running");
});

/** The run numbers down the Runs tab, as drawn. */
const drawnNumbers = () => [...target.querySelectorAll(".tf-runs tbody tr .tf-run-no b")].map((b) => b.textContent);

test("runs draw newest first by when they started, whatever order the read answers (Björn on ux6)", async () => {
  // The mirror answers by the source's last word on each run, its finish: #1190 started first and finished last.
  const long = run(1190, "ok", today(0, 10), { finished: today(0, 50), updated_at: today(0, 50) });
  const short = run(1191, "err", today(0, 20), { finished: today(0, 25), updated_at: today(0, 25) });
  const queued = run(1192, "ok", today(0, 1), { started: null, finished: null, duration_seconds: null, updated_at: today(0, 40), state: { text: "queued", tone: "info" } });
  const drawn = draw();
  drawn.next = [long, short, queued, ...RUNS];
  drawn.go([PIPELINE.entity_id, "runs"]);
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(drawnNumbers().slice(0, 4)).toEqual(["#1192", "#1191", "#1190", "#1187"]);
  // The chart's newest bar, on the right, is the newest run too.
  expect(target.querySelectorAll(".tf-bars a")[29]!.getAttribute("href")).toContain("1192");
});

// -- runs queued on the run page (#1449) ------------------------------------------

const runNos = () => [...target.querySelectorAll(".tf-runs tbody tr .tf-run-no")].map((td) => td.querySelector("b, .tf-chip")?.textContent);

test("the queued row goes once a read holds the run, and is never drawn beside it", async () => {
  echoWrite(PIPELINE.entity_id, QUEUED_RUN, "", { write: { id: 77 }, base: "teamcity:build:1187", many: true });
  const drawn = draw();
  await settle();
  expect(runNos().slice(0, 2)).toEqual(["Queued", "#1187"]);

  // A sync that has not brought it yet keeps it queued.
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(runNos().slice(0, 2)).toEqual(["Queued", "#1187"]);

  drawn.next = [run(1188, "ok", today(0, 30), { finished: null, duration_seconds: null, trigger: "person", started_by_me: true }), ...RUNS];
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(runNos().slice(0, 2)).toEqual(["#1188", "#1187"]);
  expect(echoesOn(PIPELINE.entity_id, QUEUED_RUN)).toEqual([]);
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toContain("Runs 35");
});

test("Run on keeps its queued row through a visit elsewhere, and the queue refusing it takes it away", async () => {
  const heard: ((row: QueuedWrite | undefined) => void)[] = [];
  const drawn = draw(undefined, "PAY-231", { follower: () => ({ follow: (_id, hear) => (heard.push(hear), () => {}) }) });
  await settle();
  button("Run on feature/PAY-231-sepa-retry")!.click();
  await settle();
  expect(runNos()[0]).toBe("Queued");
  drawn.goPipeline({ ...PIPELINE, entity_id: "teamcity:buildType:Payout_Build", name: "Payout_Build" });
  await settle();
  drawn.goPipeline(PIPELINE);
  await settle();
  expect(runNos()[0], "the read holds no new run yet").toBe("Queued");

  heard[0]!({ id: 41, state: "refused", detail: "no such branch" } as QueuedWrite);
  flushSync();
  expect(runNos()[0]).toBe("#1187");
  expect(toasts.items.at(-1)?.text).toBe("Run of Payout_IntegrationTests was refused: no such branch");
});

/** A select whose default it does not offer, a checkbox, a secret and a plain spec (#1447). */
const KINDS: PipelineSettings = {
  ...SETTINGS,
  parameters: [
    { name: "env", value: "qa", inherited: false, secret: false, editable: true, description: null },
    { name: "dry.run", value: "false", inherited: true, secret: false, editable: true, description: null },
    { name: "deploy.token", value: "", inherited: true, secret: true, editable: true, description: null },
    { name: "test.filter", value: "", inherited: true, secret: false, editable: true, description: null },
  ],
  parameter_specs: [
    SETTINGS.parameter_specs[0]!,
    { name: "dry.run", label: null, hint: null, kind: { type: "checkbox", checked: "true", unchecked: "false" } },
    { name: "test.filter", label: null, hint: null, kind: { type: "text" } },
  ],
};

const paramRows = () => [...target.querySelectorAll("table[aria-label='Parameters'] tbody tr")];

test("Parameters: each default with the kind its spec gives; a secret is never drawn", async () => {
  draw([PIPELINE.entity_id, "params"], "PAY-231", { settings: () => Promise.resolve(KINDS) });
  await settle();
  const rows = paramRows();
  expect(rows.map((r) => r.querySelector("td")?.textContent)).toEqual(["env", "dry.run", "deploy.token", "test.filter"]);
  const kindCell = (r: Element) => r.querySelectorAll("td")[2]!;
  expect(rows.map((r) => kindCell(r).firstChild?.textContent?.trim())).toEqual([
    "one of staging, prod-dryrun",
    "one of false, true",
    "password",
    "text",
  ]);
  // *inherited* is a chip of its own, never a word in the kind's list (#1564); a secret draws none.
  expect(rows.map((r) => kindCell(r).querySelector(".tf-chip")?.textContent ?? null)).toEqual([null, "Inherited", null, "Inherited"]);
  expect(rows[2]!.textContent).toContain("(hidden)");
});

test("settings that cannot be read say so on their tab, and the runs still draw", async () => {
  draw([PIPELINE.entity_id, "triggers"], null, { settings: () => Promise.reject({ code: "unreachable", message: "connection refused" }) });
  await settle();
  expect(target.textContent).toContain("Triggers could not be read from TeamCity: connection refused");
  expect(target.querySelectorAll(".tf-bars a")).toHaveLength(30);
});

const CANNOT_RUN = "This TeamCity user cannot run builds in Payouts: it lacks the Run build permission";
const CANNOT_CHANGE = "This TeamCity user cannot change the settings of Payouts: it lacks the Edit project permission";

test("writes the source's credential cannot make are drawn disabled saying why, and queue nothing (#2040)", async () => {
  const asked: string[] = [];
  const drawn = draw([PIPELINE.entity_id], "PAY-231", {
    refusedWrites: (asks) => {
      asked.push(JSON.stringify(asks));
      return Promise.resolve(
        asks.map((ask) => ({ ...ask, reason: ask.op === "run_build" ? CANNOT_RUN : CANNOT_CHANGE })),
      );
    },
  });
  await settle();
  expect(asked).toEqual([
    JSON.stringify([
      { entity: PIPELINE.entity_id, op: "run_build" },
      { entity: PIPELINE.entity_id, op: "set_parameter" },
      { entity: PIPELINE.entity_id, op: "run_build", field: "parameters" },
      { entity: PIPELINE.entity_id, op: "run_build", field: "first_in_queue" },
    ]),
  ]);
  const runNow = button("Run…")!;
  const runOn = button("Run on feature/PAY-231-sepa-retry")!;
  const again = [...firstRow()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Run again…")!;
  for (const refused of [runNow, runOn, again]) {
    expect(refused.getAttribute("aria-disabled")).toBe("true");
    expect(refused.title).toBe(CANNOT_RUN);
    refused.click();
  }
  await settle();
  expect(target.querySelector('[role="dialog"]')).toBeNull();
  expect(drawn.writes).toEqual([]);
});

test("a saved credential keeps a refused Run… refused until the new answer lands (#2712)", async () => {
  let answer: (() => void) | null = null;
  let calls = 0;
  draw([PIPELINE.entity_id], "PAY-231", {
    refusedWrites: (asks) => {
      calls += 1;
      const refused = asks.map((ask) => ({ ...ask, reason: CANNOT_RUN }));
      if (calls === 1) return Promise.resolve(refused);
      return new Promise((done) => (answer = () => done([])));
    },
  });
  await settle();
  expect(button("Run…")!.getAttribute("aria-disabled")).toBe("true");
  credentialSaved();
  await settle();
  expect(calls, "asked again").toBe(2);
  expect(button("Run…")!.getAttribute("aria-disabled"), "still refused while the new answer is on its way").toBe("true");
  answer!();
  await settle();
  expect(button("Run…")!.getAttribute("aria-disabled")).toBeNull();
});

// -- the echo's one lifecycle: queued, sent, gone on the refresh's read (#2104) --

test("a run queued here says queued, then sent, and goes on the refresh event's read that holds it (#2104)", async () => {
  const events = echoEvents(settle);
  const { follower, sent } = echoFollower();
  const drawn = draw(undefined, "PAY-231", { listen: events.listen, follower: () => follower });
  await settle();
  button("Run on feature/PAY-231-sepa-retry")!.click();
  await settle();
  expect(runNos()[0]).toBe("Queued");
  sent(41);
  expect(runNos()[0]).toBe("Sent");
  drawn.next = [run(1188, "ok", today(0, 30), { finished: null, duration_seconds: null, trigger: "person", started_by_me: true, branch: "feature/PAY-231-sepa-retry" }), ...RUNS];
  await events.refreshed(PIPELINE.entity_id, 41);
  expect(runNos().slice(0, 2)).toEqual(["#1188", "#1187"]);
});
