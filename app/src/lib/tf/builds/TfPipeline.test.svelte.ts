/**
 * The pipeline page (#851) over the IPC mirror: the header with the source's
 * word, the repository and the triggers; the history chart and its facts;
 * runs by day with the job's chip and the filter; older history on demand;
 * a run started here drawn queued at once; and the Parameters and Triggers
 * tabs over the live settings read.
 */
import { createRawSnippet, flushSync, mount, unmount, type Snippet } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

// The Runs filter ranks through the app's ranking (#2535): here a letters-in-order stand-in.
vi.mock("../../ipc/search", async (actual) => ({ ...(await actual<object>()), ...(await import("../filter/test-fuzzy")).fuzzyIpc() }));

import type { PipelineRow, PipelineSettings, RunRow } from "../../ipc/entity";
import type { QueuedWrite, SourceDescriptor, SourceSummary, WriteOpPayload } from "../../ipc/sources";
import { health } from "../../shell/health.svelte";
import { toasts } from "../../shell/toasts.svelte";
import { reset as resetWriteQueue, writeQueuePanel } from "../../shell/write-queue.svelte";
import { echoEvents, echoFollower } from "../echo-events.fixture";
import { forgetEchoes, echoWrite, echoesOn } from "../queued.svelte";
import type { PipelinePorts } from "./pipeline-ports";
import { QUEUED_RUN } from "./pipeline";
import TfPipeline from "./TfPipeline.svelte";
import { detailOf, pressRefreshKey, refreshProbe } from "../refresh.fixture";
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
  unread: [],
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

test("a chained pipeline's header names its step and the chain (R-9.13)", async () => {
  const chain = [
    { pipeline: "teamcity:buildType:Payout_Build", name: "Payout_Build" },
    { pipeline: PIPELINE.entity_id, name: "Payout_IntegrationTests" },
    { pipeline: "teamcity:buildType:Payout_Deploy_Staging", name: "Payout_Deploy_Staging" },
  ];
  draw([PIPELINE.entity_id], "PAY-231", { settings: () => Promise.resolve({ ...SETTINGS, chain }) });
  await settle();
  // The chain is a sign of a few words (the build-header pass, 2026-11-20); the whole chain is its description.
  const sign = target.querySelector<HTMLButtonElement>(".tf-bhead .tf-sub .tf-chainsign .tf-signbtn")!;
  expect(sign.textContent?.replace(/\s+/g, " ").trim()).toBe("Step 2 of 3");
  expect(document.getElementById(sign.getAttribute("aria-describedby")!)?.textContent).toBe(
    "Step 2 of the chain Payout_Build › Payout_IntegrationTests › Payout_Deploy_Staging.",
  );
  // Its bubble lists the steps, first step first, each opening its pipeline, this one marked.
  expect(target.querySelector(".tf-chainlist")).toBeNull();
  sign.click();
  flushSync();
  const steps = [...target.querySelectorAll<HTMLAnchorElement>(".tf-chainlist a")];
  expect(steps.map((a) => a.textContent)).toEqual(chain.map((step) => step.name));
  expect(steps.map((a) => a.getAttribute("href"))).toEqual(chain.map((step) => `#/builds/${encodeURIComponent(step.pipeline)}`));
  expect(steps.map((a) => a.getAttribute("aria-current"))).toEqual([null, "page", null]);
});

test("the header's line names a VCS root named by its address by its own name, the rest as how many more, whole in their title", async () => {
  const address = "https://git.tidewater.example/payments-platform/payout-service-repository-name-that-is-long.git";
  const scripts = "ssh://git@git.tidewater.example:7999/payments-platform/shared-build-scripts.git";
  const repositories = [
    { name: `${address}#refs/heads/main`, url: address, default_branch: "refs/heads/main", entity_id: "gitea:repo:tidewater/payout-service" },
    { name: `${scripts}#refs/heads/main`, url: scripts, default_branch: null, entity_id: null },
  ];
  draw(undefined, undefined, { settings: () => Promise.resolve({ ...SETTINGS, repositories }) });
  await settle();
  const sub = target.querySelector(".tf-bhead .tf-sub")!;
  expect(sub.textContent?.replace(/\s+/g, " ").trim()).toBe(
    "TeamCity build configuration, builds payout-service-repository-name-that-is-long and 1 more. Triggered by VCS and Schedule.",
  );
  const whole = `${address}#refs/heads/main\n${address}\n\n${scripts}#refs/heads/main\n${scripts}`;
  const repo = sub.querySelector<HTMLAnchorElement>("a.tf-bsub-repo")!;
  expect([repo.getAttribute("href"), repo.title]).toEqual(["#/repo/gitea%3Arepo%3Atidewater%2Fpayout-service", whole]);
  expect(sub.querySelector<HTMLElement>(".tf-bsub-more")?.title).toBe(whole);
  expect(sub.querySelectorAll("a")).toHaveLength(1);
  // The triggers give way first, whole in their title.
  expect(sub.querySelector<HTMLElement>(".tf-bsub-trig")?.title).toBe("Triggered by VCS and Schedule.");
  // A repository the mirror does not hold is named, not linked.
  if (page) unmount(page);
  page = null;
  draw(undefined, undefined, { settings: () => Promise.resolve({ ...SETTINGS, repositories: repositories.slice(1) }) });
  await settle();
  const alone = target.querySelector(".tf-bhead .tf-sub")!;
  expect(alone.querySelector("a")).toBeNull();
  expect(alone.querySelector(".tf-bsub-repo")?.textContent).toBe("shared-build-scripts");
  expect(alone.querySelector(".tf-bsub-more")).toBeNull();
});

test("an installed adapter's pipeline opens its own page, named by its source's display name, with no TeamCity word", async () => {
  // A CI adapter installed from a release (ADR-0028): a kind knobas has no descriptor for until it reads the adapter's own.
  const opened: string[] = [];
  const acme = { ...PIPELINE, entity_id: "acme:pipeline:42", source_id: "acme", source_name: "Acme Pipelines (staging)", web_url: "https://ci.acme.test/p/42" };
  const drawn = draw([acme.entity_id], null, {
    adapters: () => Promise.resolve([]),
    sources: () => Promise.resolve([{ ...SOURCE, id: "acme", adapter_kind: "acme-ci", display_name: "Acme Pipelines (staging)" }]),
    openExternal: (url) => {
      opened.push(url);
      return Promise.resolve();
    },
  });
  drawn.goPipeline(acme);
  await settle();
  expect(target.querySelector(".tf-bhead .tf-bsub-kind")?.textContent).toBe("Acme Pipelines (staging), builds");
  const open = target.querySelector<HTMLButtonElement>('.tf-bhead .tf-acts button[aria-label^="Open in"]')!;
  expect(open.getAttribute("aria-label")).toBe("Open in Acme Pipelines (staging)");
  // A long name is cut in the button, whole in its title.
  expect(open.title).toBe("Open in Acme Pipelines (staging)");
  expect(open.querySelector(".tf-cut")?.textContent).toBe("Open in Acme Pipelines (staging)");
  open.click();
  await settle();
  expect(opened).toEqual(["https://ci.acme.test/p/42"]);
});

test("Pin writes through the list's pins", async () => {
  const drawn = draw();
  await settle();
  button("Pin")!.click();
  expect(drawn.pinned).toBe(1);
});

test("with no job branch it built, Run on names the default branch; a failing sign-in draws the warn line and its fix", async () => {
  draw(undefined, null, {
    sources: () =>
      Promise.resolve([{ ...SOURCE, health: { ...SOURCE.health, state: "unauthorized", checked_at: new Date(Date.now() - 38 * 60_000).toISOString() } }]),
  });
  await settle();
  expect(button("Run on main")).toBeDefined();
  const stale = target.querySelector(".tf-stale")!;
  expect(stale.textContent).toContain("TeamCity data is 38 min old: sign-in failing. Runs you start wait in the queue until it works again.");
  expect(stale.querySelector("a")?.getAttribute("href")).toBe("#/settings/source/teamcity/reenter");
});

test("with a job, the page draws once the job's branches are read: Run on and the rows never draw twice (ux28 gate, builds-rows-still)", async () => {
  // The job's branches came 400 ms after the runs: *Run on main* turned into *Run on feature/PAY-231-sepa-retry*, the
  // header's actions wrapped under the name, and every run moved 34 px down under the pointer.
  let answer: (names: string[]) => void = () => {};
  draw(undefined, "PAY-231", { jobBranches: () => new Promise((resolve) => (answer = resolve)) });
  await settle();
  expect(button("Run on main")).toBeUndefined();
  expect(target.querySelector(".tf-bhead")).toBeNull();
  expect(target.querySelector(".tf-runs tbody tr")).toBeNull();
  answer(["feature/PAY-231-sepa-retry"]);
  await settle();
  expect(button("Run on feature/PAY-231-sepa-retry")).toBeDefined();
  expect(target.querySelector(".tf-runs tbody tr .tf-jobchip-sm")?.textContent).toBe("PAY-231");
});

test("a job whose branches cannot be read still draws the page, Run on naming the default branch", async () => {
  draw(undefined, "PAY-231", { jobBranches: () => Promise.reject(new Error("no ticket")) });
  await settle();
  expect(button("Run on main")).toBeDefined();
  expect(target.querySelector(".tf-runs tbody tr")).not.toBeNull();
});

test("the chart draws the last thirty runs as links to each run, with Passed, Usual duration and Last passing", async () => {
  draw();
  await settle();
  const bars = target.querySelectorAll(".tf-bars a");
  expect(bars).toHaveLength(30);
  // The newest is the right-most, and says what it was.
  const newest = bars[29]!;
  expect(newest.getAttribute("href")).toBe("#/build/teamcity%3AbuildType%3APayout_IntegrationTests/teamcity%3Abuild%3A1187");
  expect(newest.getAttribute("aria-label")).toBe("Run 1187, Failed");
  expect(newest.querySelector("title")?.textContent).toContain("#1187 Failed, feature/PAY-231-sepa-retry · 4m 12s");
  const facts = target.querySelector(".tf-facts2")!.textContent!.replace(/\s+/g, " ");
  expect(facts).toContain("Passed32 of the last 34");
  expect(facts).toContain("Last passing#1186");
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toContain("Runs 34");
});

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

test("each run says how it was started; Started by me keeps the reader's; the words reach the commit", async () => {
  draw();
  await settle();
  const rows = () => [...target.querySelectorAll(".tf-runs tbody tr")];
  expect(rows()[0]!.querySelector(".tf-run-trig")?.textContent).toBe("VCS change a41f2c");
  expect(rows()[1]!.querySelector(".tf-run-trig")?.textContent).toBe("you");
  const input = target.querySelector<HTMLInputElement>(".tf-runbar input")!;
  expect(input.placeholder).toBe("Filter runs");
  const scopes = [...target.querySelectorAll(".tf-runbar button")].map((b) => b.textContent?.trim());
  expect(scopes.indexOf("Mine")).toBeLessThan(scopes.indexOf("All"));

  button("Mine")!.click();
  flushSync();
  expect(rows().map((r) => r.querySelector(".tf-run-no b")?.textContent)).toEqual(["#1186"]);

  button("All")!.click();
  input.value = "a41f2c";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(rows().map((r) => r.querySelector(".tf-run-no b")?.textContent)).toEqual(["#1187"]);
});

test("the Runs filter has the app rank the runs, keeps them newest first in their days, and marks the matched letters (#2535)", async () => {
  draw();
  await settle();
  const input = target.querySelector<HTMLInputElement>(".tf-runbar input")!;
  // No substring holds "sprtry"; its letters stand in order in "feature/PAY-231-sepa-retry".
  input.value = "sprtry";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  const rows = [...target.querySelectorAll(".tf-runs tbody tr")];
  expect(rows.map((r) => r.querySelector(".tf-run-no b")?.textContent)).toEqual(["#1187", "#1185"]);
  for (const row of rows) expect([...row.querySelectorAll(".tf-run-brname mark")].map((m) => m.textContent).join("").toLowerCase()).toBe("sprtry");
});

test("a run's test summary sits between how it started and its duration, the failed count in err tone; a run without tests draws none", async () => {
  draw();
  await settle();
  const rows = [...target.querySelectorAll(".tf-runs tbody tr")];
  const cell = (row: Element) => row.querySelector(".tf-run-tests");
  expect(cell(rows[0]!)?.previousElementSibling?.classList.contains("tf-run-trig")).toBe(true);
  expect(cell(rows[0]!)?.nextElementSibling?.classList.contains("tf-run-dur")).toBe(true);
  expect(cell(rows[0]!)?.textContent).toBe("1 failed, 41 passed");
  expect(cell(rows[0]!)?.querySelector(".tf-tests-failed")?.textContent).toBe("1 failed");
  expect(cell(rows[1]!)?.textContent).toBe("42 passed, 2 ignored");
  expect(cell(rows[1]!)?.querySelector(".tf-tests-failed")).toBeNull();
  expect(cell(rows[2]!)?.textContent).toBe("");
});

test("a long history draws the days near the screen, not every one (2026-11-10: 35,000 nodes at 1,400 runs)", async () => {
  const drawn = draw();
  drawn.next = Array.from({ length: 400 }, (_, i) => run(5000 - i, i % 7 ? "ok" : "err", daysAgo(Math.floor(i / 4), 10 - (i % 4))));
  drawn.go([PIPELINE.entity_id, "runs"]);
  await settle();
  expect(target.querySelector(".tf-tabs .tf-count")?.textContent).toBe("400");
  const days = target.querySelectorAll(".tf-day").length;
  expect(days).toBeGreaterThan(0);
  expect(days).toBeLessThan(100);
  // The first day keeps its own spacing class wherever the window stands.
  expect(target.querySelector(".tf-day")?.classList.contains("tf-day-first")).toBe(true);
});

test("older runs are asked of the source from the oldest run held, appended, until it answers none", async () => {
  const drawn = draw();
  await settle();
  button("Older runs")!.click();
  await settle();
  expect(drawn.olderAsked).toEqual(["teamcity:build:1154"]);
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toContain("Runs 35");
  button("Older runs")!.click();
  await settle();
  expect(drawn.olderAsked).toEqual(["teamcity:build:1154", "teamcity:build:1150"]);
  expect(target.querySelector(".tf-older")?.textContent).toContain("The start of this pipeline’s history.");
});

test("a failed older read says so and offers to try again", async () => {
  draw(undefined, null, { older: () => Promise.reject({ code: "unreachable", message: "connection refused" }) });
  await settle();
  button("Older runs")!.click();
  await settle();
  expect(target.querySelector(".tf-older")?.textContent).toContain("Older runs could not be read: connection refused");
  expect(button("Try again")).toBeDefined();
});

test("Run on queues one run on that branch and draws it queued at once, never as started", async () => {
  const drawn = draw();
  await settle();
  button("Run on feature/PAY-231-sepa-retry")!.click();
  await settle();
  expect(drawn.writes).toEqual([
    { RunBuild: { entity: PIPELINE.entity_id, branch: "feature/PAY-231-sepa-retry", parameters: [] } },
  ]);
  const first = target.querySelector(".tf-runs tbody tr")!;
  expect(first.querySelector(".tf-run-no")?.textContent).toContain("Queued");
  expect(first.textContent).toContain("in the write queue");
  expect(first.textContent).toContain("feature/PAY-231-sepa-retry");
});

test("leaving Runs once its runs are drawn neither throws nor stops the page (#1446)", async () => {
  const drawn = draw();
  await settle();
  expect(target.querySelector(".tf-older")).not.toBeNull();
  drawn.go([PIPELINE.entity_id, "params"]);
  await settle();
  expect(target.querySelector("table[aria-label='Parameters']")).not.toBeNull();
  drawn.go([PIPELINE.entity_id]);
  await settle();
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toContain("Runs");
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

test("a sync of the pipeline's source finishing reads the runs again: a running run draws its result", async () => {
  const drawn = draw();
  drawn.next = RUNNING;
  await settle();
  // Running, its duration's cell counts up (#2574).
  expect(firstRow().querySelector(".tf-run-clock")).not.toBeNull();
  expect(drawn.reads).toBe(1);

  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity", true));
  await settle();
  expect(drawn.reads, "a sync still running reads nothing").toBe(1);

  drawn.sync!(synced("teamcity"));
  await settle();
  expect(drawn.reads).toBe(2);
  expect(firstRow().textContent).toContain("#1188");
  expect(firstRow().textContent).toContain("5m");
  expect(firstRow().querySelector(".tf-run-clock")).toBeNull();
});

test("a sync of another source reads nothing", async () => {
  const drawn = draw();
  await settle();
  drawn.sync!(synced("gitea"));
  await settle();
  expect(drawn.reads).toBe(1);
});

test("a read again keeps the entered filter and the tab; a failed one keeps the runs and says so", async () => {
  const drawn = draw();
  drawn.next = RUNNING;
  await settle();
  const input = target.querySelector<HTMLInputElement>(".tf-runbar input")!;
  input.value = "1188";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(target.querySelector<HTMLInputElement>(".tf-runbar input")!.value).toBe("1188");
  // The suite's stand-in keeps every run holding 1, 1, 8, 8 in order; the one named so is the run read again.
  const ran = () => [...target.querySelectorAll(".tf-runs tbody tr")].find((row) => row.querySelector(".tf-run-no b")?.textContent === "#1188");
  expect(ran()).toBeDefined();
  expect(ran()!.textContent).not.toContain("running");

  drawn.go([PIPELINE.entity_id, "params"]);
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(drawn.reads).toBe(3);
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toBe("Parameters");

  drawn.go([PIPELINE.entity_id]);
  drawn.next = Object.assign(new Error("connection refused"), { code: "unreachable" });
  drawn.sync!(synced("teamcity"));
  await settle();
  expect(target.textContent).toContain("Runs could not be read");
  expect(ran(), "the runs stay").toBeDefined();
  expect(target.querySelectorAll(".tf-bars a"), "the chart stays").toHaveLength(30);
});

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

test("a run a sync brings while the pointer rests on the runs waits over the list's top, and takes it once the pointer leaves", async () => {
  const drawn = draw();
  await settle();
  expect(drawnNumbers()[0]).toBe("#1187");
  const list = target.querySelector<HTMLElement>(".tf-runs")!;
  list.dispatchEvent(new PointerEvent("pointerenter"));
  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity"));
  await settle();
  // Nothing moved under the pointer, and the run is not hidden away: the pill over the list says so.
  expect(drawnNumbers()[0]).toBe("#1187");
  const pill = target.querySelector<HTMLButtonElement>(".tf-newruns button");
  expect(pill?.textContent).toBe("Show 1 new run");
  list.dispatchEvent(new PointerEvent("pointerleave"));
  await settle();
  expect(drawnNumbers()[0]).toBe("#1188");
  expect(target.querySelector(".tf-newruns")).toBeNull();
  // It is lit once as it draws, so a glance finds it; the runs that were there are not.
  expect(firstRow().classList.contains("tf-run-new")).toBe(true);
  expect(target.querySelectorAll(".tf-run-new")).toHaveLength(1);
});

test("Show 1 new run puts it on top while the pointer stays on the list", async () => {
  const drawn = draw();
  await settle();
  target.querySelector(".tf-runs")!.dispatchEvent(new PointerEvent("pointerenter"));
  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity"));
  await settle();
  target.querySelector<HTMLButtonElement>(".tf-newruns button")!.click();
  await settle();
  expect(drawnNumbers()[0]).toBe("#1188");
});

test("runs that came while the page was away are on top when it is shown again, whatever the pointer did", async () => {
  let visible = $state(true);
  const drawn = draw(undefined, undefined, {}, undefined, undefined, () => visible);
  await settle();
  target.querySelector(".tf-runs")!.dispatchEvent(new PointerEvent("pointerenter"));
  // The page goes away under a resting pointer, which then hears no leave.
  visible = false;
  flushSync();
  drawn.next = FINISHED;
  drawn.sync!(synced("teamcity"));
  await settle();
  visible = true;
  flushSync();
  await settle();
  expect(drawnNumbers()[0]).toBe("#1188");
});

test("the page stops listening when it goes", async () => {
  const drawn = draw();
  await settle();
  expect(drawn.sync).not.toBeNull();
  unmount(page!);
  page = null;
  expect(drawn.sync).toBeNull();
});

// -- runs queued on the run page (#1449) ------------------------------------------

const runNos = () => [...target.querySelectorAll(".tf-runs tbody tr .tf-run-no")].map((td) => td.querySelector("b, .tf-chip")?.textContent);

test("a run queued on the run page is one queued row at the top; another pipeline draws none for it", async () => {
  echoWrite(PIPELINE.entity_id, QUEUED_RUN, "feature/PAY-231-sepa-retry", { write: { id: 77 }, base: "teamcity:build:1187", many: true });
  const drawn = draw();
  await settle();
  expect(runNos().slice(0, 2)).toEqual(["Queued", "#1187"]);
  expect(firstRow().textContent).toContain("feature/PAY-231-sepa-retry");
  expect(firstRow().textContent).toContain("in the write queue");
  expect(target.querySelector(".tf-tabs a[aria-current='page']")?.textContent).toContain("Runs 35");

  drawn.goPipeline({ ...PIPELINE, entity_id: "teamcity:buildType:Payout_Build", name: "Payout_Build" });
  await settle();
  expect(runNos()).not.toContain("Queued");
});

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

// -- the run rows against prototype-6 (#1452) ------------------------------------

test("a click anywhere on a run row opens the run; its Log link and Run again… do their own", async () => {
  location.hash = "#/builds";
  draw();
  await settle();
  const row = firstRow() as HTMLTableRowElement;
  row.querySelector<HTMLElement>(".tf-run-br")!.click();
  expect(location.hash).toBe("#/build/teamcity%3AbuildType%3APayout_IntegrationTests/teamcity%3Abuild%3A1187");

  location.hash = "#/builds";
  [...row.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Run again…")!.click();
  await settle();
  expect(location.hash).toBe("#/builds");
  expect(target.querySelector('[role="dialog"]')).not.toBeNull();
});

test("a click on a queued row opens the write queue, where it is: there is no run yet (F-352)", async () => {
  location.hash = "#/builds";
  resetWriteQueue();
  echoWrite(PIPELINE.entity_id, QUEUED_RUN, "", { write: { id: 77 }, base: "teamcity:build:1187", many: true });
  draw();
  await settle();
  expect(writeQueuePanel.open).toBe(false);
  (firstRow() as HTMLElement).querySelector<HTMLElement>(".tf-run-br")!.click();
  expect(location.hash).toBe("#/builds");
  expect(writeQueuePanel.open).toBe(true);
  expect(firstRow().querySelector(".tf-chip")?.textContent).toBe("Queued");
  expect(firstRow().textContent).toContain("in the write queue");
  resetWriteQueue();
});

test("the run number stays the keyboard's link to the run", async () => {
  draw();
  await settle();
  const link = firstRow().querySelector<HTMLAnchorElement>(".tf-run-no a")!;
  expect(link.getAttribute("href")).toBe("#/build/teamcity%3AbuildType%3APayout_IntegrationTests/teamcity%3Abuild%3A1187");
  expect(link.tabIndex).toBe(0);
});

test("every day's table lays its columns out the same, so they line up down the page", async () => {
  draw();
  await settle();
  const tables = [...target.querySelectorAll<HTMLTableElement>(".tf-runs table")];
  expect(tables.length).toBeGreaterThanOrEqual(3);
  const layout = (table: HTMLTableElement) => [table.className, ...[...table.querySelectorAll("colgroup col")].map((col) => col.className)];
  expect(layout(tables[0]!)).toEqual([
    "tf-tbl tf-runtbl",
    "tf-run-no",
    "tf-run-br",
    "tf-run-trig",
    "tf-run-tests",
    "tf-run-dur",
    "tf-run-at",
    "tf-run-acts",
  ]);
  for (const table of tables) expect(layout(table)).toEqual(layout(tables[0]!));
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

test("Change… on a fixed list draws a select of it, the unlisted default first; the pick queues against the old default", async () => {
  const drawn = draw([PIPELINE.entity_id, "params"], "PAY-231", { settings: () => Promise.resolve(KINDS) });
  await settle();
  const rows = paramRows();
  rows[0]!.querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  expect(target.querySelector("input[aria-label='New default for env']")).toBeNull();
  const select = target.querySelector<HTMLSelectElement>("select[aria-label='New default for env']")!;
  expect([...select.options].map((o) => o.value)).toEqual(["qa", "staging", "prod-dryrun"]);
  expect(select.value).toBe("qa");
  select.value = "prod-dryrun";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  button("Save")!.click();
  await settle();
  expect(drawn.writes).toEqual([{ SetParameter: { entity: PIPELINE.entity_id, name: "env", value: "prod-dryrun", base: "qa" } }]);
  expect(rows[0]!.textContent).toContain("prod-dryrun");
  expect(rows[0]!.textContent).toContain("Queued");
  expect(toasts.items.at(-1)?.text).toBe(`Queued: set env on ${PIPELINE.name}.`);
  expect(toasts.items.at(-1)?.action?.label).toBe("Show queue");
});

test("Change… on a text parameter keeps the text input; a secret's is a password", async () => {
  const drawn = draw([PIPELINE.entity_id, "params"], "PAY-231", { settings: () => Promise.resolve(KINDS) });
  await settle();
  paramRows()[3]!.querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  const input = target.querySelector<HTMLInputElement>("input[aria-label='New default for test.filter']")!;
  expect(input.type).toBe("text");
  input.value = "sepa::retry";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  button("Save")!.click();
  await settle();
  expect(drawn.writes).toEqual([{ SetParameter: { entity: PIPELINE.entity_id, name: "test.filter", value: "sepa::retry", base: "" } }]);
  paramRows()[2]!.querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  expect(target.querySelector<HTMLInputElement>("input[aria-label='New default for deploy.token']")!.type).toBe("password");
});

test("Change… while the source's sign-in fails says the new default waits there", async () => {
  health.patch({ source_id: "teamcity", state: "unauthorized", checked_at: null, detail: null, secret_expires_at: null });
  draw([PIPELINE.entity_id, "params"]);
  await settle();
  target.querySelector<HTMLButtonElement>("table[aria-label='Parameters'] tbody tr button")!.click();
  flushSync();
  const select = target.querySelector<HTMLSelectElement>("select[aria-label='New default for env']")!;
  select.value = "prod-dryrun";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  button("Save")!.click();
  await settle();
  expect(toasts.items.at(-1)?.text).toBe(
    `Queued: set env on ${PIPELINE.name}. TeamCity sign-in is failing, so it waits there.`,
  );
});

test("Triggers: each by name with what it fires on, read only", async () => {
  draw([PIPELINE.entity_id, "triggers"]);
  await settle();
  const rows = [...target.querySelectorAll("table[aria-label='Triggers'] tr")].map((r) => [
    r.querySelector("b")?.textContent,
    r.querySelector(".tf-sub")?.textContent,
  ]);
  expect(rows).toEqual([
    ["VCS trigger", "branch filter +:refs/heads/*"],
    ["Schedule trigger", "when daily at 02:00"],
  ]);
  expect(target.textContent).toContain("Read only. Edit triggers in TeamCity.");
});

test("settings that cannot be read say so on their tab, and the runs still draw", async () => {
  draw([PIPELINE.entity_id, "triggers"], null, { settings: () => Promise.reject({ code: "unreachable", message: "connection refused" }) });
  await settle();
  expect(target.textContent).toContain("Triggers could not be read from TeamCity: connection refused");
  expect(target.querySelectorAll(".tf-bars a")).toHaveLength(30);
});

// -- the Run… dialog (#852) -------------------------------------------------------

const dialog = () => target.querySelector<HTMLElement>('[role="dialog"]');
const field = <T extends HTMLElement>(label: string) => {
  const at = [...dialog()!.querySelectorAll("label")].find((l) => l.textContent?.trim() === label);
  return dialog()!.querySelector<T>(`#${CSS.escape(at!.htmlFor)}`)!;
};
function type(input: HTMLInputElement, value: string) {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}
function choose(select: HTMLSelectElement, value: string) {
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}
const summary = () => dialog()!.querySelector(".tf-runsum")!.textContent;

test("Run… opens the dialog on the job's branch with each parameter typed by its spec; Run queues only what changed, drawn queued at once", async () => {
  const drawn = draw();
  await settle();
  button("Run…")!.click();
  await settle();
  expect(dialog()!.querySelector("h2")?.textContent).toBe("Run Payout_IntegrationTests");
  expect(field<HTMLSelectElement>("Start from").value).toBe("");
  expect(field<HTMLInputElement>("Branch").value).toBe("feature/PAY-231-sepa-retry");
  const env = field<HTMLSelectElement>("env");
  expect([...env.options].map((o) => o.value)).toEqual(["staging", "prod-dryrun"]);
  expect(field<HTMLInputElement>("deploy.token").type).toBe("password");
  expect(summary()).toBe("On feature/PAY-231-sepa-retry, defaults");
  expect(dialog()!.querySelector(".tf-chg")?.textContent).toBe("");

  choose(env, "prod-dryrun");
  expect(dialog()!.querySelector(".tf-chg")?.textContent).toBe("changed");
  expect(summary()).toBe("On feature/PAY-231-sepa-retry, with env=prod-dryrun");
  const clean = [...dialog()!.querySelectorAll<HTMLLabelElement>("label.tf-ck")].find((l) => l.textContent?.includes("Clean checkout"))!;
  clean.querySelector("input")!.click();
  flushSync();

  button("Run")!.click();
  await settle();
  expect(dialog()).toBeNull();
  expect(drawn.writes).toEqual([
    {
      RunBuild: {
        entity: PIPELINE.entity_id,
        branch: "feature/PAY-231-sepa-retry",
        parameters: [{ name: "env", value: "prod-dryrun" }],
        clean_checkout: true,
        first_in_queue: false,
      },
    },
  ]);
  const first = target.querySelector(".tf-runs tbody tr")!;
  expect(first.querySelector(".tf-run-no")?.textContent).toContain("Queued");
});

/** F-041: the combo box's rung is its list. With none drawn, one `Esc` goes on to the dialog. */
test("Esc in the branch combobox closes its list first, and with no list drawn it goes on to the dialog", async () => {
  draw();
  await settle();
  button("Run…")!.click();
  await settle();
  const branch = field<HTMLInputElement>("Branch");
  const esc = () => {
    const press = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    branch.dispatchEvent(press);
    flushSync();
  };
  branch.dispatchEvent(new FocusEvent("focus"));
  flushSync();
  expect(dialog()!.querySelector('[role="listbox"]')).not.toBeNull();
  esc();
  expect(dialog()!.querySelector('[role="listbox"]')).toBeNull();

  type(branch, "nothing-like-this");
  expect(dialog()!.querySelector('[role="listbox"]'), "open, with nothing to draw").toBeNull();
  esc();
  expect(dialog()).toBeNull();
});

test("the branch combobox: type-ahead with the default and the job's branch marked, arrows and Enter pick; the default runs as no branch", async () => {
  const drawn = draw();
  await settle();
  button("Run…")!.click();
  await settle();
  const branch = field<HTMLInputElement>("Branch");
  branch.dispatchEvent(new FocusEvent("focus"));
  type(branch, "");
  const options = () => [...dialog()!.querySelectorAll('[role="option"]')].map((o) => o.textContent?.replace(/\s+/g, " ").trim());
  expect(options()).toEqual(["maindefault", "feature/PAY-231-sepa-retryyour job’s branch", "release/1.9"]);
  type(branch, "rel");
  expect(options()).toEqual(["release/1.9"]);
  type(branch, "");
  branch.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
  branch.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
  branch.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  flushSync();
  expect(branch.value).toBe("main");
  expect(summary()).toBe("On main, defaults");
  button("Run")!.click();
  await settle();
  expect(drawn.writes).toEqual([
    { RunBuild: { entity: PIPELINE.entity_id, branch: null, parameters: [], clean_checkout: false, first_in_queue: false } },
  ]);
});

test("Run again… starts from that run's settings; a preset fills the form; Save as preset stores the overrides under the name", async () => {
  const saved: unknown[] = [];
  draw(undefined, "PAY-231", {
    runParameters: (runId) =>
      Promise.resolve(
        runId === "teamcity:build:1186"
          ? [
              { name: "env", value: "prod-dryrun" },
              { name: "deploy.token", value: "", secret: true },
            ]
          : [],
      ),
    presets: () =>
      Promise.resolve([
        {
          pipeline_id: PIPELINE.entity_id,
          name: "Only staging",
          branch: "release/1.9",
          parameters: [{ name: "env", value: "staging" }],
          clean_checkout: false,
          first_in_queue: true,
        },
        {
          pipeline_id: PIPELINE.entity_id,
          name: "Traced",
          branch: null,
          parameters: [{ name: "env.TRACE", value: "1" }],
          clean_checkout: false,
          first_in_queue: false,
        },
      ]),
    savePreset: (preset) => {
      saved.push(preset);
      return Promise.resolve(preset);
    },
  });
  await settle();
  const again = [...target.querySelectorAll(".tf-runs tbody tr")].find((row) => row.textContent?.includes("#1186"))!;
  [...again.querySelectorAll("button")].find((b) => b.textContent === "Run again…")!.click();
  await settle();
  expect(dialog()!.querySelector("h2")?.textContent).toBe("Run Payout_IntegrationTests again, from #1186");
  const start = field<HTMLSelectElement>("Start from");
  expect([...start.options].map((o) => o.textContent)).toEqual([
    "Defaults",
    "#1186 settings",
    "Preset: Only staging",
    "Preset: Traced",
  ]);
  expect(start.value).toBe("from");
  expect(field<HTMLInputElement>("Branch").value).toBe("main");
  expect(field<HTMLSelectElement>("env").value).toBe("prod-dryrun");
  expect(field<HTMLInputElement>("deploy.token").value).toBe("");

  choose(start, "preset:Only staging");
  expect(field<HTMLInputElement>("Branch").value).toBe("release/1.9");
  expect(field<HTMLSelectElement>("env").value).toBe("staging");

  // A preset saved on the default branch moves the branch back to it, and an
  // override of no declared parameter comes back as an added row (#852 review).
  choose(start, "preset:Traced");
  expect(field<HTMLInputElement>("Branch").value).toBe("main");
  expect(dialog()!.querySelector<HTMLInputElement>('[aria-label="Name of added parameter 1"]')?.value).toBe("env.TRACE");
  expect(summary()).toBe("On main, with env.TRACE=1");

  choose(start, "preset:Only staging");
  choose(start, "");
  expect(summary()).toBe("On release/1.9, defaults");

  choose(field<HTMLSelectElement>("env"), "prod-dryrun");
  const save = [...dialog()!.querySelectorAll<HTMLLabelElement>("label.tf-ck")].find((l) => l.textContent?.includes("Save these settings"))!;
  save.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click();
  type(save.querySelector<HTMLInputElement>('input[type="text"]')!, "Prod dry run");
  button("Run")!.click();
  await settle();
  expect(saved).toEqual([
    {
      pipeline_id: PIPELINE.entity_id,
      name: "Prod dry run",
      branch: "release/1.9",
      parameters: [{ name: "env", value: "prod-dryrun" }],
      clean_checkout: false,
      first_in_queue: true,
    },
  ]);
});

test("Remove preset shows for a picked preset only, removes it by pipeline and name, and Start from forgets it while the form keeps it", async () => {
  const removed: unknown[] = [];
  const preset = (name: string) => ({
    pipeline_id: PIPELINE.entity_id,
    name,
    branch: null,
    parameters: [],
    clean_checkout: false,
    first_in_queue: false,
  });
  draw(undefined, null, {
    presets: () => Promise.resolve([preset("Only staging"), { ...preset("Traced"), parameters: [{ name: "env", value: "prod-dryrun" }] }]),
    deletePreset: (pipelineId, name) => {
      removed.push([pipelineId, name]);
      return Promise.resolve();
    },
  });
  await settle();
  button("Run…")!.click();
  await settle();
  expect(button("Remove preset")).toBeUndefined();
  const start = field<HTMLSelectElement>("Start from");
  choose(start, "preset:Traced");
  expect(button("Remove preset")).toBeDefined();
  button("Remove preset")!.click();
  await settle();
  expect(removed).toEqual([[PIPELINE.entity_id, "Traced"]]);
  expect([...start.options].map((o) => o.textContent)).toEqual(["Defaults", "Preset: Only staging"]);
  expect(start.value).toBe("");
  expect(button("Remove preset")).toBeUndefined();
  // The form keeps the removed preset's settings, so saving them brings it back.
  expect(summary()).toBe("On main, with env=prod-dryrun");
});

test("Remove preset refused: an already-gone preset leaves quietly, any other refusal says it failed and keeps the preset", async () => {
  toasts.items.length = 0;
  const preset = (name: string) => ({
    pipeline_id: PIPELINE.entity_id,
    name,
    branch: null,
    parameters: [],
    clean_checkout: false,
    first_in_queue: false,
  });
  let held = [preset("Gone"), preset("Kept")];
  draw(undefined, null, {
    presets: () => Promise.resolve(held),
    deletePreset: (_pipelineId, name) => {
      if (name === "Gone") {
        held = [preset("Kept")];
        return Promise.reject({ code: "not_found", message: "the pipeline has no preset named \"Gone\"", source_id: null });
      }
      return Promise.reject({ code: "not_ready", message: "the database is starting", source_id: null });
    },
  });
  await settle();
  button("Run…")!.click();
  await settle();
  const start = field<HTMLSelectElement>("Start from");
  choose(start, "preset:Gone");
  button("Remove preset")!.click();
  await settle();
  expect([...start.options].map((o) => o.textContent)).toEqual(["Defaults", "Preset: Kept"]);
  expect(start.value).toBe("");
  expect(toasts.items).toEqual([]);

  choose(start, "preset:Kept");
  button("Remove preset")!.click();
  await settle();
  expect(toasts.items.map((toast) => toast.text)).toEqual(["Could not remove the preset: the database is starting"]);
  expect([...start.options].map((o) => o.textContent)).toEqual(["Defaults", "Preset: Kept"]);
  expect(start.value).toBe("preset:Kept");
});

test("Add a parameter sends a free name and value; a failing sign-in warns that the run waits in the queue", async () => {
  const drawn = draw(undefined, null, {
    sources: () => Promise.resolve([{ ...SOURCE, health: { ...SOURCE.health, state: "unauthorized", checked_at: null } }]),
  });
  await settle();
  button("Run…")!.click();
  await settle();
  expect(dialog()!.querySelector(".tf-banner.tf-warn")?.textContent?.trim()).toBe(
    "TeamCity sign-in is failing. The run waits in knobas’s write queue and starts once you re-enter the password.",
  );
  button("Add a parameter")!.click();
  flushSync();
  type(dialog()!.querySelector<HTMLInputElement>('input[aria-label="Name of added parameter 1"]')!, "env.EXTRA");
  type(dialog()!.querySelector<HTMLInputElement>('input[aria-label="Value of added parameter 1"]')!, "1");
  expect(summary()).toBe("On main, with env.EXTRA=1");
  button("Cancel")!.click();
  await settle();
  expect(dialog()).toBeNull();
  expect(drawn.writes).toEqual([]);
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

test("a parameter the credential cannot change offers Change… disabled saying why (#2040)", async () => {
  draw([PIPELINE.entity_id, "params"], "PAY-231", {
    settings: () => Promise.resolve(KINDS),
    refusedWrites: (asks) =>
      Promise.resolve(asks.filter((ask) => ask.op === "set_parameter").map((ask) => ({ ...ask, reason: CANNOT_CHANGE }))),
  });
  await settle();
  const changes = paramRows().flatMap((row) =>
    [...row.querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent === "Change…"),
  );
  expect(changes.length).toBeGreaterThan(0);
  for (const change of changes) {
    expect(change.getAttribute("aria-disabled")).toBe("true");
    expect(change.title).toBe(CANNOT_CHANGE);
    change.click();
  }
  await settle();
  expect(target.querySelector('input[aria-label^="New default"], select[aria-label^="New default"]')).toBeNull();
  expect(button("Run…")!.getAttribute("aria-disabled")).toBeNull();
});

test("a pipeline whose settings name no parameter op is asked about its runs alone (#2040)", async () => {
  const asked: string[] = [];
  draw([PIPELINE.entity_id], "PAY-231", {
    settings: () => Promise.resolve({ ...SETTINGS, parameter_write_op: null }),
    refusedWrites: (asks) => {
      asked.push(JSON.stringify(asks));
      return Promise.resolve([]);
    },
  });
  await settle();
  expect(asked).toEqual([
    JSON.stringify([
      { entity: PIPELINE.entity_id, op: "run_build" },
      { entity: PIPELINE.entity_id, op: "run_build", field: "parameters" },
      { entity: PIPELINE.entity_id, op: "run_build", field: "first_in_queue" },
    ]),
  ]);
});

const CANNOT_OVERRIDE =
  "This TeamCity user cannot override parameters for one build in Payouts: it lacks the Customize build parameters permission";
const CANNOT_PUT_FIRST = "This TeamCity user cannot put a build first in the queue: it lacks the Reorder builds in queue permission";

test("Run… draws the overrides and the queue's top disabled saying why where the credential cannot send them, and sends neither (#2055)", async () => {
  const asked: string[] = [];
  const drawn = draw([PIPELINE.entity_id], "PAY-231", {
    presets: () =>
      Promise.resolve([
        {
          pipeline_id: PIPELINE.entity_id,
          name: "Loud",
          branch: null,
          parameters: [
            { name: "env", value: "prod-dryrun" },
            { name: "env.TRACE", value: "1" },
          ],
          clean_checkout: false,
          first_in_queue: true,
        },
      ]),
    refusedWrites: (asks) => {
      asked.push(JSON.stringify(asks));
      const reasons: Record<string, string> = { parameters: CANNOT_OVERRIDE, first_in_queue: CANNOT_PUT_FIRST };
      return Promise.resolve(
        asks.flatMap((ask) => (ask.field !== undefined && reasons[ask.field] ? [{ ...ask, reason: reasons[ask.field]! }] : [])),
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
  expect(button("Run…")!.getAttribute("aria-disabled")).toBeNull();
  button("Run…")!.click();
  await settle();

  expect(dialog()!.querySelector(".tf-run-refused")?.textContent).toBe(CANNOT_OVERRIDE);
  const env = field<HTMLSelectElement>("env");
  expect(env.disabled).toBe(true);
  expect(env.value).toBe("staging");
  const add = button("Add a parameter")!;
  expect(add.getAttribute("aria-disabled")).toBe("true");
  expect(add.title).toBe(CANNOT_OVERRIDE);
  add.click();
  flushSync();
  expect(dialog()!.querySelector('input[aria-label="Name of added parameter 1"]')).toBeNull();
  const top = [...dialog()!.querySelectorAll<HTMLLabelElement>("label.tf-ck")].find((l) => l.textContent?.includes("Put first in the queue"))!;
  expect(top.title).toBe(CANNOT_PUT_FIRST);
  expect(top.querySelector("input")!.disabled).toBe(true);
  expect(summary()).toBe("On feature/PAY-231-sepa-retry, defaults");

  // A preset that overrides and goes first fills neither in.
  choose(field<HTMLSelectElement>("Start from"), "preset:Loud");
  expect(env.value).toBe("staging");
  expect(dialog()!.querySelector('input[aria-label="Name of added parameter 1"]')).toBeNull();
  expect(top.querySelector("input")!.checked).toBe(false);
  button("Run")!.click();
  await settle();
  expect(drawn.writes).toEqual([
    {
      RunBuild: {
        entity: PIPELINE.entity_id,
        branch: null,
        parameters: [],
        clean_checkout: false,
        first_in_queue: false,
      },
    },
  ]);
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

test("a parameter change says queued, then sent, and goes once the read shows the new value, the page still mounted (#2104)", async () => {
  const events = echoEvents(settle);
  const { follower, sent } = echoFollower();
  let read = KINDS;
  draw([PIPELINE.entity_id, "params"], "PAY-231", { settings: () => Promise.resolve(read), listen: events.listen, follower: () => follower });
  await settle();
  paramRows()[0]!.querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  choose(target.querySelector<HTMLSelectElement>("select[aria-label='New default for env']")!, "prod-dryrun");
  button("Save")!.click();
  await settle();
  const chip = () => paramRows()[0]!.querySelector("td:nth-child(2) .tf-chip")?.textContent ?? null;
  expect(chip()).toBe("Queued");
  sent(41);
  expect(chip()).toBe("Sent");
  // A run's end whose read still holds the old value keeps it.
  await events.ended("teamcity");
  expect(chip()).toBe("Sent");
  // Somebody else's change to another value is not this one landing.
  read = { ...KINDS, parameters: KINDS.parameters.map((p) => (p.name === "env" ? { ...p, value: "staging" } : p)) };
  await events.ended("teamcity");
  expect(chip()).toBe("Sent");
  read = { ...KINDS, parameters: KINDS.parameters.map((p) => (p.name === "env" ? { ...p, value: "prod-dryrun" } : p)) };
  await events.refreshed(PIPELINE.entity_id, 41);
  expect(chip()).toBeNull();
  expect(paramRows()[0]!.textContent).toContain("prod-dryrun");
});

// -- Refresh (#2137) -----------------------------------------------------------

const refreshButton = () => target.querySelector<HTMLButtonElement>(".tf-bhead .tf-acts .tf-refresh");

test("Refresh on a pipeline reads it from its source, then its row, its runs, its settings and its item again", async () => {
  const probe = refreshProbe();
  let settingsReads = 0;
  let details = 0;
  const drawn = draw([PIPELINE.entity_id], "PAY-231", {
    refresh: probe.ports,
    settings: () => (settingsReads++, Promise.resolve(SETTINGS)),
    getEntity: (id) => (details++, Promise.resolve(detailOf(id))),
  });
  await settle();
  const before = { reads: drawn.reads, settingsReads, details };
  expect(refreshButton()?.textContent).toBe("Refresh");

  refreshButton()!.click();
  flushSync();
  expect(refreshButton()?.textContent).toBe("Refreshing…");
  await settle();
  expect(probe.refreshed).toEqual([PIPELINE.entity_id]);
  expect(drawn.rowReads).toBe(1);
  expect(drawn.reads).toBe(before.reads + 1);
  expect(settingsReads).toBe(before.settingsReads + 1);
  expect(details).toBe(before.details + 1);
  expect(target.querySelector("h1")?.textContent).toBe("Payout_IntegrationTests");
  expect(target.querySelectorAll(".tf-runtbl tbody tr").length).toBeGreaterThan(0);
  expect(refreshButton()?.textContent).toBe("Refresh");
});

test("a build configuration's source answering not offered runs its source, and the page says Sync now from then", async () => {
  const probe = refreshProbe();
  probe.answer = async () => ({ outcome: "not_offered" });
  const drawn = draw([PIPELINE.entity_id], "PAY-231", { refresh: probe.ports });
  await settle();
  refreshButton()!.click();
  await settle();
  expect(probe.synced).toEqual(["teamcity"]);
  expect(refreshButton()?.textContent).toBe("Syncing…");
  const reads = drawn.reads;
  probe.end("teamcity");
  await settle();
  expect(refreshButton()?.textContent).toBe("Sync now");
  // The run's end reads the page again.
  expect(drawn.reads).toBeGreaterThan(reads);
});

test("a pipeline whose refresh failed keeps its runs and says why under the header", async () => {
  const probe = refreshProbe();
  probe.answer = async () => ({ outcome: "failed", reason: "401 from TeamCity" });
  draw([PIPELINE.entity_id], "PAY-231", { refresh: probe.ports });
  await settle();
  refreshButton()!.click();
  await settle();
  expect(target.querySelector(".tf-bhead ~ .tf-refresh-failed")?.textContent).toBe("Couldn't refresh: 401 from TeamCity. Try again");
  expect(target.querySelector("h1")?.textContent).toBe("Payout_IntegrationTests");
});

test("a pipeline whose adapter reads no one item offers Sync now; a turned-off source neither, with its banner", async () => {
  draw([PIPELINE.entity_id], "PAY-231", { refresh: refreshProbe().ports, getEntity: (id) => Promise.resolve(detailOf(id, { refreshes: false })) });
  await settle();
  expect(refreshButton()?.textContent).toBe("Sync now");
  unmount(page!);
  page = null;
  draw([PIPELINE.entity_id], "PAY-231", {
    refresh: refreshProbe().ports,
    getEntity: (id) =>
      Promise.resolve(detailOf(id, { source: { id: "teamcity", display_name: "Tidewater CI", adapter_kind: "teamcity", enabled: false } })),
  });
  await settle();
  expect(refreshButton()).toBeNull();
  expect(target.querySelector(".tf-turnedoff")?.textContent).toContain("Tidewater CI is disabled");
});

/** The Builds view's *Sync now* (#2106), as the role frame hands it. */
const viewSync = createRawSnippet(() => ({ render: () => '<button type="button" class="tf-btn tf-syncnow">Sync now</button>' }));
const headerActs = () => [...target.querySelectorAll<HTMLButtonElement>(".tf-bhead .tf-acts button")].map((b) => b.textContent);

test("the view's Sync now ends the header after Refresh, and gives way to a detail's own Sync now: one per header (#2287)", async () => {
  draw([PIPELINE.entity_id], "PAY-231", { refresh: refreshProbe().ports }, undefined, viewSync);
  await settle();
  expect(headerActs().slice(-2)).toEqual(["Refresh pipeline", "Sync now"]);
  unmount(page!);
  page = null;
  draw([PIPELINE.entity_id], "PAY-231", { refresh: refreshProbe().ports, getEntity: (id) => Promise.resolve(detailOf(id, { refreshes: false })) }, undefined, viewSync);
  await settle();
  expect(headerActs().filter((name) => name === "Sync now")).toHaveLength(1);
  expect(target.querySelector(".tf-syncnow")).toBeNull();
  expect(headerActs().at(-1)).toBe("Sync now");
});

test("a parameter change's echo goes on a refresh's read of the settings that shows the new value (#2128)", async () => {
  const events = echoEvents(settle);
  const { follower, sent } = echoFollower();
  let read = KINDS;
  draw([PIPELINE.entity_id, "params"], "PAY-231", {
    settings: () => Promise.resolve(read),
    listen: events.listen,
    follower: () => follower,
    refresh: refreshProbe().ports,
  });
  await settle();
  paramRows()[0]!.querySelector<HTMLButtonElement>("button")!.click();
  flushSync();
  choose(target.querySelector<HTMLSelectElement>("select[aria-label='New default for env']")!, "prod-dryrun");
  button("Save")!.click();
  await settle();
  const chip = () => paramRows()[0]!.querySelector("td:nth-child(2) .tf-chip")?.textContent ?? null;
  sent(41);
  expect(chip()).toBe("Sent");
  // A refresh whose read still holds the old value keeps the echo.
  refreshButton()!.click();
  await settle();
  expect(chip()).toBe("Sent");
  read = { ...KINDS, parameters: KINDS.parameters.map((p) => (p.name === "env" ? { ...p, value: "prod-dryrun" } : p)) };
  refreshButton()!.click();
  await settle();
  expect(chip()).toBeNull();
  expect(paramRows()[0]!.textContent).toContain("prod-dryrun");
});

test("⌘R on a pipeline runs its Refresh, as a click does (#2156)", async () => {
  const probe = refreshProbe();
  draw([PIPELINE.entity_id], "PAY-231", { refresh: probe.ports, getEntity: (id) => Promise.resolve(detailOf(id)) });
  await settle();
  expect(refreshButton()?.textContent).toBe("Refresh");
  expect(pressRefreshKey().defaultPrevented).toBe(true);
  await settle();
  expect(probe.refreshed).toEqual([PIPELINE.entity_id]);
});

test("This job with no run on its branches says so, and offers the way back to all runs", async () => {
  draw([PIPELINE.entity_id], "PAY-231", { jobBranches: () => Promise.resolve([]) });
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>(".tf-runbar button")].find((b) => b.textContent?.trim().startsWith("This job"))!.click();
  await settle();
  expect(target.querySelector(".tf-runs .tf-empty")?.textContent).toContain("No runs match.");
  expect(button("Clear the filter")).toBeUndefined();
  button("Show all runs")!.click();
  await settle();
  expect(target.querySelector(".tf-runs .tf-empty")).toBeNull();
  expect(button("Show all runs")).toBeUndefined();
});

// -- Mark builds as read (ux18) -----------------------------------------------

/** The window's marks over a fake backend: `marked` what it holds, `calls` what it was asked. */
function fakeMarks(held: string[] = []) {
  const marked = new Set(held);
  const calls: { mark: [string[], string[]][]; unmark: string[][] } = { mark: [], unmark: [] };
  runsRead.ports = {
    // The counts and the instants as the bridge answers them (#2568): not what this case reads.
    ...runsRead.ports,
    read: async () => ({ read: [...marked], while_running: [] }),
    mark: async ({ runs, pipelines }) => {
      calls.mark.push([runs, pipelines]);
      const wrote = [...runs, ...(pipelines.length > 0 ? ["teamcity:build:900"] : [])].filter((id) => !marked.has(id));
      for (const id of wrote) marked.add(id);
      return { read: wrote, while_running: [] };
    },
    unmark: async (runs) => {
      calls.unmark.push(runs);
      for (const id of runs) marked.delete(id);
      return runs;
    },
    open: async () => false,
  };
  return calls;
}

const rowOf = (no: number) => target.querySelector<HTMLTableRowElement>(`tr[data-run="teamcity:build:${no}"]`)!;
const dotOf = (no: number) => rowOf(no).querySelector(".tf-unread");

test("an unread failed run carries a dot hung in its number cell; a passed one and a read one carry none", async () => {
  fakeMarks(["teamcity:build:1185"]);
  await runsRead.load();
  draw();
  await settle();
  expect(dotOf(1187)?.textContent).toBe("Failed, unread. M marks it read.");
  expect(dotOf(1186)).toBeNull();
  expect(dotOf(1185), "read").toBeNull();
  expect(rowOf(1187).hasAttribute("data-failed")).toBe(true);
  expect(rowOf(1186).hasAttribute("data-failed")).toBe(false);
});

test("the row's Mark as read turns it at once and back with Mark as unread; a passed run offers neither", async () => {
  const calls = fakeMarks();
  await runsRead.load();
  draw();
  await settle();
  const inRow = (no: number, words: string) =>
    [...rowOf(no).querySelectorAll<HTMLButtonElement>(".tf-rowacts button")].find((b) => b.getAttribute("aria-label") === words);
  expect(inRow(1186, "Mark as read")).toBeUndefined();
  expect(inRow(1186, "Mark as unread")).toBeUndefined();
  inRow(1187, "Mark as read")!.click();
  flushSync();
  expect(dotOf(1187), "drawn before the write answers").toBeNull();
  await settle();
  expect(calls.mark).toEqual([[["teamcity:build:1187"], []]]);
  inRow(1187, "Mark as unread")!.click();
  flushSync();
  expect(dotOf(1187)?.textContent).toBe("Failed, unread. M marks it read.");
  await settle();
  expect(calls.unmark).toEqual([["teamcity:build:1187"]]);
});

test("m on a failed run's row marks it read and again unread; on a passed run or outside the rows it does nothing", async () => {
  const calls = fakeMarks();
  await runsRead.load();
  draw();
  await settle();
  const press = (at: Element) => at.dispatchEvent(new KeyboardEvent("keydown", { key: "m", bubbles: true, cancelable: true }));
  const link = rowOf(1187).querySelector<HTMLAnchorElement>(".tf-run-no a")!;
  link.focus();
  press(link);
  flushSync();
  expect(dotOf(1187)).toBeNull();
  press(link);
  flushSync();
  expect(dotOf(1187)?.textContent).toBe("Failed, unread. M marks it read.");
  press(rowOf(1186).querySelector(".tf-run-no a")!);
  const field = target.querySelector<HTMLInputElement>(".tf-runbar input")!;
  press(field);
  await settle();
  expect(calls.mark).toHaveLength(1);
  expect(calls.unmark).toHaveLength(1);
});

/** The Runs tab's bar's *Mark all as read* (#2575), the only one on the page. */
const readAll = () => target.querySelector<HTMLButtonElement>(".tf-runbar button[aria-label='Mark all as read']");

test("the Runs tab's bar ends in the one Mark all as read: the drawn failures at once, the pipeline's history by the backend (#2575)", async () => {
  const calls = fakeMarks();
  await runsRead.load();
  draw();
  await settle();
  expect(target.querySelectorAll("button[aria-label='Mark all as read']"), "one on the page").toHaveLength(1);
  expect(button("Mark all as read"), "none in the header").toBeUndefined();
  expect(readAll()?.title).toBe("Mark all as read: every unread run of this pipeline");
  expect(readAll()?.parentElement?.lastElementChild, "the bar's last control").toBe(readAll());
  readAll()!.click();
  flushSync();
  expect(dotOf(1187)).toBeNull();
  expect(dotOf(1185)).toBeNull();
  await settle();
  expect(calls.mark).toEqual([[["teamcity:build:1187", "teamcity:build:1185"], [PIPELINE.entity_id]]]);
  expect(toasts.items.some((t) => t.text === "Marked 3 runs as read" && t.action?.label === "Undo")).toBe(true);
});

test("the Runs tab's Mark all as read with a filter on marks the runs listed, and its tip counts them (#2575)", async () => {
  const calls = fakeMarks(["teamcity:build:1185"]);
  await runsRead.load();
  draw();
  await settle();
  button("Failed")!.click();
  await settle();
  expect(readAll()?.title).toBe("Mark all as read: the 1 unread run listed");
  readAll()!.click();
  await settle();
  expect(calls.mark).toEqual([[["teamcity:build:1187"], []]]);
  expect(readAll()?.title).toBe("Mark all as read: the 0 unread runs listed");
});

test("a new failure a read brings is unread, beside a read one", async () => {
  fakeMarks(["teamcity:build:1187"]);
  await runsRead.load();
  const drawn = draw();
  await settle();
  expect(dotOf(1187)).toBeNull();
  drawn.next = [run(1188, "err", today(0, 30)), ...RUNS];
  drawn.sync?.({ source_id: "teamcity", running: false, last_run: null, next_run_at: null });
  await settle();
  expect(dotOf(1188)?.textContent).toBe("Failed, unread. M marks it read.");
  expect(dotOf(1187)).toBeNull();
});

// -- a run in flight moves on where it is drawn (the TeamCity run fix, 2026-11-25) --

/** Each run row's first cell: its number and the chip its state says. */
/** The number cell's words: its number and chip, not its dot's (#2572: a run in flight carries the blue one). */
const runLabels = () =>
  [...target.querySelectorAll(".tf-runs tbody tr .tf-run-no")].map((td) => {
    const cell = td.cloneNode(true) as Element;
    cell.querySelector(".tf-unread")?.remove();
    return cell.textContent?.replace(/\s+/g, " ").trim();
  });

test("a run in flight moves on as its refreshes land, with no run of the source", async () => {
  const events = echoEvents(settle);
  const queued = run(1188, "ok", today(0, 30), { state: { text: "queued", tone: "info" }, started: null, finished: null, duration_seconds: null, trigger: "person" });
  const drawn = draw(undefined, "PAY-231", { listen: events.listen });
  await settle();
  // The run after the write ended with the run queued.
  drawn.next = [queued, ...RUNS];
  await events.ended("teamcity");
  expect(runLabels()[0]).toBe("#1188 Queued");
  const reads = drawn.reads;
  // The write queue reads the run on (`follow_run.rs`): TeamCity's agent took it.
  drawn.next = [{ ...queued, state: { text: "running", tone: "info" }, started: today(0, 31) }, ...RUNS];
  await events.refreshed("teamcity:build:1188", null);
  expect(drawn.reads).toBe(reads + 1);
  expect(runLabels()[0]).toBe("#1188 Running");
  expect(dotOf(1188)?.className, "running and not opened: the blue bubble's dot (#2572)").toContain("tf-u-blue");
  expect(dotOf(1188)?.textContent).toBe("Running, not opened yet. M marks it read.");
  // A refresh of a run this page does not draw, or one that failed, reads nothing.
  await events.refreshed("teamcity:build:9999", null);
  expect(drawn.reads).toBe(reads + 1);
});

test("the runs in flight are refreshed at the source once the page has drawn, the newest five, not again within 5 s", async () => {
  const asked: string[] = [];
  const flying = (no: number) => run(no, "ok", today(0, no % 60), { started: null, finished: null, duration_seconds: null });
  const drawn = draw(undefined, "PAY-231", { follow: (id) => (asked.push(id), Promise.resolve({ outcome: "refreshed" })) });
  drawn.next = [flying(1195), flying(1194), flying(1193), flying(1192), flying(1191), flying(1190), ...RUNS];
  drawn.goPipeline({ ...PIPELINE, entity_id: "teamcity:buildType:Payout_Deploy" });
  // Nothing before the runs' read has answered: the page asks only once they drew. Checked before any await, since the
  // ask comes 100 ms after the draw and a slow runner's settle can take longer than that (light CI, 2026-11-25).
  expect(asked).toEqual([]);
  for (let waited = 0; asked.length < 5 && waited < 3_000; waited += 25) await new Promise((resolve) => setTimeout(resolve, 25));
  expect(asked).toEqual(["teamcity:build:1195", "teamcity:build:1194", "teamcity:build:1193", "teamcity:build:1192", "teamcity:build:1191"]);
  // The window back a moment later reads nothing again.
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(asked).toHaveLength(5);
});

/** A read that answers when the test says so. */
function later<T>(): { promise: Promise<T>; answer: (value: T) => void } {
  let answer: (value: T) => void = () => {};
  const promise = new Promise<T>((resolve) => (answer = resolve));
  return { promise, answer };
}

test("the header draws Refresh pipeline in its first frame, before the pipeline's item is read, and its item landing adds and moves nothing (#2618)", async () => {
  const item = later<ReturnType<typeof detailOf>>();
  draw([PIPELINE.entity_id], null, { refresh: refreshProbe().ports, getEntity: () => item.promise }, undefined, viewSync);
  flushSync();
  expect(headerActs().slice(-2)).toEqual(["Refresh pipeline", "Sync now"]);
  await settle();
  const first = headerActs();
  item.answer(detailOf(PIPELINE.entity_id, { refreshes: true }));
  await settle();
  expect(headerActs()).toEqual(first);
});

test("a pipeline of a source whose item answered Sync now draws Sync now in the first frame of the next pipeline of it (#2618)", async () => {
  draw([PIPELINE.entity_id], null, { refresh: refreshProbe().ports, getEntity: (id) => Promise.resolve(detailOf(id, { refreshes: false })) }, undefined, viewSync);
  await settle();
  expect(headerActs().filter((name) => name === "Sync now")).toHaveLength(1);
  unmount(page!);
  page = null;
  draw([PIPELINE.entity_id], null, { refresh: refreshProbe().ports, getEntity: () => new Promise(() => {}) }, undefined, viewSync);
  flushSync();
  expect(headerActs().filter((name) => name.startsWith("Refresh"))).toEqual([]);
  expect(headerActs().at(-1)).toBe("Sync now");
});

test("the header's line keeps the source's word from the last pipeline page, so the repository after it never moves (#2618)", async () => {
  draw([PIPELINE.entity_id], null);
  await settle();
  const line = () => target.querySelector(".tf-bhead .tf-sub")?.textContent?.replace(/\s+/g, " ").trim();
  const whole = line();
  expect(whole).toContain("TeamCity build configuration, builds payout-service");
  unmount(page!);
  page = null;
  // Back to a pipeline page: the sources and adapters read late, the settings at once.
  draw([PIPELINE.entity_id], null, { adapters: () => new Promise(() => {}), sources: () => new Promise(() => {}) });
  await settle();
  expect(line()).toBe(whole);
});

test("on the first pipeline page the line's repository waits for the source's word, so it never moves right when the word lands (#2618)", async () => {
  const adapters = later<SourceDescriptor[]>();
  const sources = later<SourceSummary[]>();
  draw([PIPELINE.entity_id], null, { adapters: () => adapters.promise, sources: () => sources.promise });
  await settle();
  // The settings are read; the word is not: nothing stands after the line's start yet.
  expect(target.querySelector(".tf-bhead .tf-bsub-repo")).toBeNull();
  adapters.answer([DESCRIPTOR as unknown as SourceDescriptor]);
  sources.answer([SOURCE as unknown as SourceSummary]);
  await settle();
  expect(target.querySelector(".tf-bhead .tf-sub")?.textContent?.replace(/\s+/g, " ").trim()).toContain("TeamCity build configuration, builds payout-service");
});

test("Refresh pipeline pressed before the pipeline's item is read refreshes it, and a source that doesn't refresh one runs its sync instead (#2618)", async () => {
  const probe = refreshProbe();
  draw([PIPELINE.entity_id], null, { refresh: probe.ports, getEntity: () => new Promise(() => {}) }, undefined, viewSync);
  await settle();
  refreshButton()!.click();
  await settle();
  expect(probe.refreshed).toEqual([PIPELINE.entity_id]);
  unmount(page!);
  page = null;
  const unoffered = refreshProbe({ answer: () => Promise.resolve({ outcome: "not_offered" }) });
  draw([PIPELINE.entity_id], null, { refresh: unoffered.ports, getEntity: () => new Promise(() => {}) }, undefined, viewSync);
  await settle();
  refreshButton()!.click();
  await settle();
  expect(unoffered.refreshed).toEqual([PIPELINE.entity_id]);
  expect(unoffered.synced).toEqual([PIPELINE.source_id]);
  expect(headerActs().filter((name) => name.startsWith("Refresh"))).toEqual([]);
});
