/**
 * Builds' *Recent* (2026-11-25): the newest runs of every pipeline with no folds, each row naming its pipeline and
 * folders; the filter's scope, results and source asked of the backend and its words narrowing what is held; new runs
 * held behind *Show N new runs* under the pointer; older pages; the way back from a run; the minute's ask of each source.
 */
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

// The typed words rank through the app's ranking (#2535): here a letters-in-order stand-in.
vi.mock("../../ipc/search", async (actual) => ({ ...(await actual<object>()), ...(await import("../filter/test-fuzzy")).fuzzyIpc() }));

import type { RecentCursor, RecentFilter, RecentPipeline, RecentRun, RecentRuns, RunRow } from "../../ipc/entity";
import type { SourceSummary, SourceSyncStatus } from "../../ipc/sources";
import { forgetFilters } from "../filter/filter-state.svelte";
import { runsRead } from "./runs-read.svelte";
import TfRecent, { forgetRecent, type RecentPorts } from "./TfRecent.svelte";

let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;

/** Frames asked for, run by `settle` (or by a test, to say when the page paints): jsdom's own come on a 16 ms timer. */
let frames: FrameRequestCallback[] = [];

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (run: FrameRequestCallback) => frames.push(run));
});

afterEach(() => {
  if (page) unmount(page);
  page = null;
  target.remove();
  forgetRecent();
  forgetFilters();
  runsRead.forget();
  vi.unstubAllGlobals();
});

/** The page's tasks run and its DOM flushed, the frames it asked for left unpainted. */
async function turns() {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** The page's tasks run, its frames painted, and what they started run too. */
async function settle() {
  await turns();
  frames.splice(0).forEach((run) => run(performance.now()));
  await turns();
}

const today = (h: number, m = 0) => {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate(), h, m).toISOString();
};

function run(no: number, tone: "ok" | "err", started: string | null, extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: `tc:build:${no}`,
    number: String(no),
    state: { text: tone === "err" ? "FAILURE" : "SUCCESS", tone },
    branch: "main",
    started,
    finished: started,
    duration_seconds: 60,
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

const LINT: RecentPipeline = { entity_id: "tc:buildType:Lint", source_id: "tc", source_name: "TeamCity", name: "Payout_Lint", group: "Payout", path: ["Payments", "Payout"] };
const DEPLOY: RecentPipeline = { entity_id: "tc:buildType:Deploy", source_id: "tc", source_name: "TeamCity", name: "Deploy", group: null, path: ["Ops"] };

const at = (pipeline: RecentPipeline, row: RunRow): RecentRun => ({ pipeline_id: pipeline.entity_id, run: row });

const PAGE: RecentRuns = {
  runs: [
    at(DEPLOY, run(12, "ok", today(0, 40), { branch: "release/2026.11" })),
    at(LINT, run(11, "err", today(0, 30), { branch: "feature/PAY-231" })),
    at(LINT, run(10, "ok", today(0, 20))),
  ],
  pipelines: [LINT, DEPLOY],
  next: null,
};

interface Drawn {
  asked: { filter: RecentFilter; before: RecentCursor | null; limit: number }[];
  next: RecentRuns | Error;
  started: string[];
  revision: (n: number) => void;
  /** The scope Builds hands it (#2570): its name and its pipelines, `[]` for every one, `null` while still read. */
  scope: (title: string, pipelines: readonly string[] | null) => void;
}

function draw(
  overrides: Partial<RecentPorts> = {},
  props: {
    job?: string | null;
    first?: RecentRuns;
    title?: string;
    pipelines?: readonly string[] | null;
    place?: readonly string[] | null;
    paths?: "long" | "short" | "none";
    ondrawn?: () => void;
  } = {},
): Drawn {
  const drawn: Drawn = { asked: [], next: props.first ?? PAGE, started: [], revision: () => {}, scope: () => {} };
  let revision = $state(0);
  let title = $state(props.title ?? "All pipelines");
  let pipelines = $state.raw<readonly string[] | null>(props.pipelines === undefined ? [] : props.pipelines);
  drawn.revision = (n) => (revision = n);
  drawn.scope = (name, ids) => {
    title = name;
    pipelines = ids;
  };
  const ports: RecentPorts = {
    recent: (filter, before, limit) => {
      drawn.asked.push({ filter, before, limit });
      return drawn.next instanceof Error ? Promise.reject(drawn.next) : Promise.resolve(drawn.next);
    },
    follow: () => Promise.resolve(null),
    listen: () => Promise.resolve(() => {}),
    jobBranches: () => Promise.resolve(["feature/PAY-231"]),
    sources: () => Promise.resolve([]),
    status: () => Promise.resolve([]),
    syncNow: (id) => {
      drawn.started.push(id);
      return Promise.resolve(1);
    },
    focused: () => true,
    ...overrides,
  };
  page = mount(TfRecent, {
    target,
    props: {
      ready: true,
      job: props.job ?? null,
      ports,
      crumbs: createRawSnippet(() => ({ render: () => "<nav>Builds › Recent</nav>" })),
      get syncRevision() {
        return revision;
      },
      get title() {
        return title;
      },
      get pipelines() {
        return pipelines;
      },
      ...(props.ondrawn ? { ondrawn: props.ondrawn } : {}),
      ...(props.place !== undefined ? { place: props.place } : {}),
      ...(props.paths !== undefined ? { paths: props.paths } : {}),
    },
  });
  return drawn;
}

const rows = () => [...target.querySelectorAll<HTMLElement>("tr[data-run]")];
const numbers = () => rows().map((row) => row.querySelector(".tf-run-pno")?.textContent);

test("the newest runs of every pipeline, newest first, each naming its pipeline, number and folders", async () => {
  const drawn = draw();
  await settle();
  expect(drawn.asked).toEqual([{ filter: { sources: [], results: [], mine: false, branches: null, pipelines: [] }, before: null, limit: 60 }]);
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  const first = rows()[0]!;
  expect(first.querySelector(".tf-run-nm")?.textContent).toBe("Deploy");
  expect(first.querySelector(".tf-run-path")?.textContent).toBe("Ops ›");
  expect(rows()[1]!.querySelector(".tf-run-path")?.textContent).toBe("Payments › Payout ›");
  expect(first.querySelector(".tf-run-pno")?.getAttribute("href")).toBe("#/build/tc%3AbuildType%3ADeploy/tc%3Abuild%3A12");
  // No folds: no fold's summary, no tree.
  expect(target.querySelector("details, .tf-tfold")).toBeNull();
  // The header names the scope and holds no count (#2570); no switch heads the bar.
  expect(target.querySelector("h1")?.textContent).toBe("All pipelines");
  expect(target.querySelector("[aria-label='Builds view']")).toBeNull();
  // The unread failure keeps its dot.
  expect(rows()[1]!.querySelector(".tf-unread")).not.toBeNull();
  expect(rows()[0]!.querySelector(".tf-unread")).toBeNull();
});

test("typed words have the app rank the runs by their pipeline's name and place, newest first, its letters marked (#2535)", async () => {
  draw();
  await settle();
  const input = target.querySelector<HTMLInputElement>("input[type=search], input")!;
  // No substring holds "pylnt"; its letters stand in order in "Payout_Lint".
  input.value = "pylnt";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(numbers()).toEqual(["#11", "#10"]);
  const names = [...target.querySelectorAll(".tf-run-nm")];
  for (const name of names) expect([...name.querySelectorAll("mark")].map((m) => m.textContent).join("").toLowerCase()).toBe("pylnt");
});

test("an older page follows from the last page's cursor", async () => {
  const rest = { made: "2026-08-22 10:20:00+00", entity_id: "tc:build:10" };
  const drawn = draw({}, { first: { ...PAGE, next: rest } });
  await settle();
  // The first read's rest came back as the same page: nothing new, and its cursor is where *Older runs* reads from.
  expect(drawn.asked.map((one) => one.limit)).toEqual([60, 140]);
  drawn.next = { runs: [at(LINT, run(9, "ok", today(0, 10)))], pipelines: [LINT], next: null };
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === "Older runs")!.click();
  await settle();
  expect(drawn.asked.at(-1)!.before).toEqual(rest);
  expect(drawn.asked.at(-1)!.limit).toBe(200);
  expect(numbers()).toEqual(["#12", "#11", "#10", "#9"]);
  expect(target.querySelector(".tf-older")?.textContent).toContain("Every run knobas holds.");
});

test("each CI source is asked for its run once its last ended a minute ago; never one by hand, running or off", async () => {
  const ago = (s: number) => new Date(Date.now() - s * 1000).toISOString();
  const source = (id: string, extra: Partial<SourceSummary> = {}) => ({ id, enabled: true, sync_by_hand: false, ...extra }) as SourceSummary;
  const state = (id: string, extra: Partial<SourceSyncStatus> = {}): SourceSyncStatus => ({
    source_id: id,
    running: false,
    run_id: null,
    started_at: null,
    last_finished_at: ago(120),
    last_outcome: null,
    next_run_at: null,
    backoff_until: null,
    last_changed: null,
    ...extra,
  });
  const pipes = ["tc", "fresh", "hand", "busy", "off", "elsewhere"].map((id) => ({ ...LINT, entity_id: `${id}:p`, source_id: id }));
  const drawn = draw(
    {
      sources: () => Promise.resolve([source("tc"), source("fresh"), source("hand", { sync_by_hand: true }), source("busy"), source("off", { enabled: false }), source("docs")]),
      status: () => Promise.resolve([state("tc"), state("fresh", { last_finished_at: ago(20) }), state("hand"), state("busy", { running: true }), state("off"), state("docs")]),
    },
    { first: { runs: pipes.map((p, n) => at(p, run(n, "ok", today(0, n)))), pipelines: pipes, next: null } },
  );
  await settle();
  expect(drawn.started).toEqual(["tc"]);
});

test("a failed read says so", async () => {
  draw({}, { first: new Error("the database is not up") as unknown as RecentRuns });
  await settle();
  expect(target.textContent).toContain("Runs could not be read");
});

test("Mark all as read at a folder whose pipelines are still read is held: it marks nothing, never every pipeline (#2575, the review's must-fix 1)", async () => {
  const scopes: unknown[] = [];
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async (scope) => (scopes.push(scope), { read: [], while_running: [] }),
    open: async () => false,
  };
  await runsRead.load();
  draw({}, { title: "Payout", pipelines: null });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("button[aria-label='Mark all as read']")!;
  expect(button.title).toBe("Mark all as read: the pipelines in Payout are still being read");
  expect(button.getAttribute("aria-disabled"), "held, so focus stays on it").toBe("true");
  button.click();
  await settle();
  expect(scopes, "nothing marked, never every pipeline").toEqual([]);
});
