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
import { toasts } from "../../shell/toasts.svelte";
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

test("a pipeline's place names its source first where two sources list runs", async () => {
  const other: RecentPipeline = { ...DEPLOY, entity_id: "gh:wf:Deploy", source_id: "gh", source_name: "Forgejo" };
  draw({}, { first: { runs: [at(other, run(13, "ok", today(0, 50))), ...PAGE.runs], pipelines: [LINT, DEPLOY, other], next: null } });
  await settle();
  expect(rows()[0]!.querySelector(".tf-run-path")?.textContent).toBe("Forgejo › Ops ›");
  expect(rows()[1]!.querySelector(".tf-run-path")?.textContent).toBe("TeamCity › Ops ›");
  // *Source* is offered with two sources.
  expect(target.querySelector('select[aria-label="Source"], .tf-fsel')).not.toBeNull();
});

test("a result chip asks the backend; typed words narrow what is held without a read", async () => {
  const drawn = draw();
  await settle();
  const failed = [...target.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === "Failed")!;
  failed.click();
  await settle();
  expect(drawn.asked.at(-1)!.filter.results).toEqual(["Failed"]);
  failed.click();
  await settle();
  const reads = drawn.asked.length;
  const input = target.querySelector<HTMLInputElement>("input[type=search], input")!;
  input.value = "deploy";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(drawn.asked.length).toBe(reads);
  expect(numbers()).toEqual(["#12"]);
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

test("Mine and This job are asked of the backend", async () => {
  const drawn = draw({}, { job: "PAY-231" });
  await settle();
  const press = (label: string) => [...target.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent?.startsWith(label))!.click();
  press("Mine");
  await settle();
  expect(drawn.asked.at(-1)!.filter).toMatchObject({ mine: true, branches: null });
  press("This job");
  await settle();
  expect(drawn.asked.at(-1)!.filter).toMatchObject({ mine: false, branches: ["feature/PAY-231"] });
});

test("a run a sync brings waits behind Show 1 new run while the pointer rests on the list, then takes the top", async () => {
  const drawn = draw();
  await settle();
  const list = target.querySelector<HTMLElement>(".tf-recent")!;
  list.dispatchEvent(new PointerEvent("pointerenter"));
  drawn.next = { ...PAGE, runs: [at(LINT, run(13, "ok", today(0, 50))), ...PAGE.runs] };
  drawn.revision(1);
  await settle();
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  expect(target.querySelector(".tf-newruns button")?.textContent).toBe("Show 1 new run");
  list.dispatchEvent(new PointerEvent("pointerleave"));
  await settle();
  expect(numbers()).toEqual(["#13", "#12", "#11", "#10"]);
  expect(target.querySelector(".tf-newruns")).toBeNull();
  expect(rows()[0]!.classList.contains("tf-run-new")).toBe(true);
});

test("the first read asks for the rows that fill the window and draws them; the rest of the page follows below them, the drawn rows kept in place (#2569)", async () => {
  const cursor = { made: "2026-08-22 10:20:00+00", entity_id: "tc:build:10" };
  let answer: (page: RecentRuns) => void = () => {};
  const asked: { before: RecentCursor | null; limit: number }[] = [];
  draw(
    {
      recent: (_filter, before, limit) => {
        asked.push({ before, limit });
        return asked.length === 1 ? Promise.resolve({ ...PAGE, next: cursor }) : new Promise((resolve) => (answer = resolve));
      },
    },
  );
  await settle();
  expect(asked[0]).toEqual({ before: null, limit: 60 });
  const first = rows();
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  // The rest of the 200, from the first answer's cursor.
  expect(asked[1]).toEqual({ before: cursor, limit: 140 });
  answer({ runs: [at(LINT, run(9, "ok", today(0, 10))), at(DEPLOY, run(8, "ok", today(0, 5)))], pipelines: [LINT, DEPLOY], next: null });
  await settle();
  expect(numbers()).toEqual(["#12", "#11", "#10", "#9", "#8"]);
  // The rows drawn first are the same rows, in the same places.
  expect(rows().slice(0, 3)).toEqual(first);
  first.forEach((row, i) => expect(rows()[i]).toBe(row));
  expect(asked).toHaveLength(2);
});

test("the rest of the first page is asked once the first rows have had their frame, so they paint before it is laid (#2569)", async () => {
  {
    const cursor = { made: "2026-08-22 10:20:00+00", entity_id: "tc:build:10" };
    const asked: number[] = [];
    draw({
      recent: (_filter, _before, limit) => {
        asked.push(limit);
        return Promise.resolve({ ...PAGE, next: asked.length === 1 ? cursor : null });
      },
    });
    await turns();
    expect(numbers()).toEqual(["#12", "#11", "#10"]);
    // Drawn, not yet painted: the rest waits for the frame.
    expect(asked).toEqual([60]);
    await settle();
    expect(asked).toEqual([60, 140]);
  }
});

test("the Builds list is told the first page drew once its rows have had their frame, not in the task that lays them (#2569b)", async () => {
  // The list's read (571 KB at Björn's scale) went out beside the first rows' render and could land before their frame.
  let told = 0;
  draw({}, { ondrawn: () => (told += 1) });
  await turns();
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  expect(told).toBe(0);
  await settle();
  expect(told).toBe(1);
});

test("a head read again while the rest of the first page is out leaves older pages readable, not stuck on Reading (#2569)", async () => {
  const cursor = { made: "2026-08-22 10:20:00+00", entity_id: "tc:build:10" };
  let answer: (page: RecentRuns) => void = () => {};
  const asked: { before: RecentCursor | null; limit: number }[] = [];
  const drawn = draw({
    recent: (_filter, before, limit) => {
      asked.push({ before, limit });
      return asked.length === 2 ? new Promise((resolve) => (answer = resolve)) : Promise.resolve({ ...PAGE, next: cursor });
    },
  });
  await settle();
  expect(asked.map((one) => one.limit)).toEqual([60, 140]);
  // A sync ends while the rest is out: the head is read again, and the rest's answer belongs to the read before it.
  drawn.revision(1);
  await settle();
  expect(asked.at(-1)).toEqual({ before: null, limit: 200 });
  answer({ runs: [at(LINT, run(9, "ok", today(0, 10)))], pipelines: [LINT], next: null });
  await settle();
  expect(target.querySelector(".tf-older")?.textContent).not.toContain("Reading older runs");
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === "Older runs")!.click();
  await settle();
  expect(asked.at(-1)).toEqual({ before: cursor, limit: 200 });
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

test("back from a run, it draws what it held at once and focuses the run that was opened", async () => {
  draw();
  await settle();
  rows()[1]!.querySelector<HTMLElement>(".tf-run-nm")!.click();
  expect(location.hash).toBe("#/build/tc%3AbuildType%3ALint/tc%3Abuild%3A11");
  unmount(page!);
  page = null;
  draw({ recent: () => new Promise<never>(() => {}) });
  flushSync();
  // Drawn before any answer.
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  await settle();
  expect(document.activeElement).toBe(rows()[1]!.querySelector(".tf-run-pno"));
});

/** Builds' scroller around the rows, the target the page mounts in; a set scroll is recorded, since jsdom lays nothing out. */
function scroller(): { sets: number[]; scrollTo: (to: number) => void } {
  const box = document.createElement("div");
  box.className = "tf-scroller";
  const sets: number[] = [];
  let top = 0;
  Object.defineProperty(box, "scrollTop", { get: () => top, set: (v: number) => (sets.push(v), (top = v)) });
  target.appendChild(box);
  target = box;
  return {
    sets,
    scrollTo: (to) => {
      top = to;
      box.dispatchEvent(new Event("scroll"));
    },
  };
}

/** Open the second row's run from *All pipelines* scrolled to 480, and leave: what *Recent* keeps. */
async function leaveFromAll(box: ReturnType<typeof scroller>) {
  draw();
  await settle();
  box.scrollTo(480);
  rows()[1]!.querySelector<HTMLElement>(".tf-run-nm")!.click();
  unmount(page!);
  page = null;
  box.sets.length = 0;
}

test("back at the same scope, its scroll comes back: kept as it scrolled, not read once the page is gone (#2566 review)", async () => {
  const outer = target;
  const box = scroller();
  await leaveFromAll(box);
  draw({ recent: () => new Promise<never>(() => {}) });
  await settle();
  expect(box.sets).toEqual([480]);
  target = outer;
});

test("back at another scope, it draws none of what it held and restores neither the scroll nor the focus (#2566 review)", async () => {
  const outer = target;
  const box = scroller();
  await leaveFromAll(box);
  // A folder whose pipelines are still read: All pipelines' rows are not its rows.
  const drawn = draw({}, { title: "Ops", pipelines: null });
  flushSync();
  expect(numbers(), "no rows of another scope under the folder's header").toEqual([]);
  drawn.next = { ...PAGE, runs: [at(DEPLOY, run(12, "ok", today(0, 40)))], pipelines: [DEPLOY] };
  drawn.scope("Ops", [DEPLOY.entity_id]);
  await settle();
  expect(numbers()).toEqual(["#12"]);
  expect(box.sets, "All pipelines' scroll is not laid on the folder").toEqual([]);
  expect(document.activeElement?.closest("tr[data-run]") ?? null).toBe(null);
  target = outer;
});

test("Up and Down step the runs by their numbers", async () => {
  draw();
  await settle();
  const first = rows()[0]!.querySelector<HTMLElement>(".tf-run-pno")!;
  first.focus();
  first.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
  expect(document.activeElement).toBe(rows()[1]!.querySelector(".tf-run-pno"));
  (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
  expect(document.activeElement).toBe(first);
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

test("nothing is asked while the window is in the background", async () => {
  const drawn = draw({
    sources: () => Promise.resolve([{ id: "tc", enabled: true, sync_by_hand: false } as SourceSummary]),
    status: () => Promise.resolve([{ source_id: "tc", running: false, last_finished_at: null, backoff_until: null } as SourceSyncStatus]),
    focused: () => false,
  });
  await settle();
  expect(drawn.started).toEqual([]);
});

test("a failed read says so", async () => {
  draw({}, { first: new Error("the database is not up") as unknown as RecentRuns });
  await settle();
  expect(target.textContent).toContain("Runs could not be read");
});

test("a CI source's run that changed something reads the head again; one that changed nothing, or another source's, does not", async () => {
  const heard: Record<string, (event: { payload: unknown }) => void> = {};
  const drawn = draw({
    listen: (event, handler) => {
      heard[event] = handler;
      return Promise.resolve(() => {});
    },
  });
  await settle();
  const reads = drawn.asked.length;
  const ended = (source_id: string, last_changed: boolean) =>
    heard["sync:state"]!({ payload: { source_id, running: false, last_changed, run_id: 2, started_at: null, last_finished_at: null, last_outcome: null, next_run_at: null, backoff_until: null } });
  ended("tc", false);
  ended("jira", true);
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(drawn.asked.length).toBe(reads);
  drawn.next = { ...PAGE, runs: [at(LINT, run(13, "ok", today(0, 50))), ...PAGE.runs] };
  ended("tc", true);
  await new Promise((resolve) => setTimeout(resolve, 20));
  await settle();
  expect(drawn.asked.length).toBe(reads + 1);
  expect(numbers()[0]).toBe("#13");
});

test("Mark all as read with nothing narrowing asks for every run, so a press before the pipeline list answers marks every failure (#2555)", async () => {
  const scopes: unknown[] = [];
  runsRead.ports = {
    // The counts and the instants as the bridge answers them (#2568): not what this case reads.
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async (scope) => (scopes.push(scope), { read: ["tc:build:11", "tc:build:3"], while_running: [] }),
    unmark: async (runs) => runs,
    open: async () => false,
  };
  await runsRead.load();
  draw();
  await settle();
  expect(rows()[1]!.querySelector(".tf-unread")).not.toBeNull();
  target.querySelector<HTMLButtonElement>("button[aria-label='Mark all as read']")!.click();
  flushSync();
  expect(rows()[1]!.querySelector(".tf-unread"), "the failure drawn read at once").toBeNull();
  await settle();
  expect(scopes).toEqual([{ everything: true, pipelines: [], runs: ["tc:build:11"] }]);
  expect(runsRead.read?.has("tc:build:3"), "and what the backend wrote past the page").toBe(true);
});

test("a folder's scope waits for its pipelines, asks for them alone, and its header names the folder (#2570)", async () => {
  const drawn = draw({}, { title: "Payout", pipelines: null });
  await settle();
  expect(drawn.asked, "nothing read while the folder's pipelines are read").toEqual([]);
  expect(target.querySelector("h1")?.textContent).toBe("Payout");
  expect(target.querySelector(".tf-runs .tf-dim")?.textContent).toBe("Reading runs…");
  drawn.next = { ...PAGE, runs: PAGE.runs.filter((one) => one.pipeline_id === LINT.entity_id), pipelines: [LINT] };
  drawn.scope("Payout", [LINT.entity_id]);
  await settle();
  expect(drawn.asked[0]).toEqual({ filter: { sources: [], results: [], mine: false, branches: null, pipelines: [LINT.entity_id] }, before: null, limit: 60 });
  expect(numbers()).toEqual(["#11", "#10"]);
});

test("another scope draws its own runs from the top, never laid over the last scope's (#2570)", async () => {
  const drawn = draw();
  await settle();
  expect(numbers()).toEqual(["#12", "#11", "#10"]);
  drawn.next = { ...PAGE, runs: [at(DEPLOY, run(12, "ok", today(0, 40)))], pipelines: [DEPLOY] };
  drawn.scope("Ops", [DEPLOY.entity_id]);
  await settle();
  expect(drawn.asked.at(-1)?.filter.pipelines).toEqual([DEPLOY.entity_id]);
  expect(drawn.asked.at(-1)?.limit, "a scope with nothing held reads its first rows first").toBe(60);
  expect(numbers()).toEqual(["#12"]);
  expect(target.querySelector("h1")?.textContent).toBe("Ops");
});

test("Mark all as read at a folder with nothing narrowing marks its pipelines (#2570)", async () => {
  const scopes: unknown[] = [];
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async (scope) => (scopes.push(scope), { read: ["tc:build:11"], while_running: [] }),
    unmark: async (runs) => runs,
    open: async () => false,
  };
  await runsRead.load();
  draw({}, { title: "Payout", pipelines: [LINT.entity_id] });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("button[aria-label='Mark all as read']")!;
  expect(button.title).toBe("Mark all as read: every unread run of the pipelines in Payout");
  button.click();
  await settle();
  expect(scopes).toEqual([{ everything: false, pipelines: [LINT.entity_id], runs: ["tc:build:11"] }]);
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

test("Mark all as read with a filter on marks the runs listed in a bubble, a running one too, and its tip counts them (#2575)", async () => {
  const scopes: unknown[] = [];
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async (scope) => (scopes.push(scope), { read: ["tc:build:11"], while_running: ["tc:build:14"] }),
    unmark: async (runs) => runs,
    open: async () => false,
  };
  await runsRead.load();
  const running = at(LINT, run(14, "ok", today(0, 50), { finished: null, state: { text: "running", tone: "info" } }));
  draw({}, { first: { ...PAGE, runs: [running, ...PAGE.runs] } });
  await settle();
  const input = target.querySelector<HTMLInputElement>("input[type=search], input")!;
  input.value = "pylnt";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(numbers()).toEqual(["#14", "#11", "#10"]);
  const button = target.querySelector<HTMLButtonElement>("button[aria-label='Mark all as read']")!;
  expect(button.title).toBe("Mark all as read: the 2 unread runs listed");
  button.click();
  await settle();
  expect(scopes).toEqual([{ everything: false, pipelines: [], runs: ["tc:build:14", "tc:build:11"] }]);
  expect(button.title, "nothing listed asks once they are marked").toBe("Mark all as read: the 0 unread runs listed");
});

test("Mark all as read at All pipelines takes the counts to zero at once and Undo brings the same numbers back (#2575)", async () => {
  const counts = (red: number, blue: number, green: number) => ({
    pipelines: [{ pipeline: LINT.entity_id, counts: { red, blue, green, yellow: 0, grey: 0 } }],
    total: { red, blue, green, yellow: 0, grey: 0 },
    visiting: true,
    fresh: [],
  });
  // What the backend holds: the rows' red and blue, the instant's green.
  let rows = { red: 1, blue: 1 };
  let green = 2;
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async () => ((rows = { red: 0, blue: 0 }), { read: ["tc:build:11"], while_running: ["tc:build:14"] }),
    moveSeen: async () => ((green = 0), { to: "2026-11-28T12:00:00Z", everything: true, at: null, pipelines: [] }),
    putBackSeen: async () => ((green = 2), true),
    unmark: async (runs) => ((rows = { red: 1, blue: 1 }), runs),
    counts: async () => counts(rows.red, rows.blue, green),
    open: async () => false,
  };
  await runsRead.load();
  await runsRead.readCounts();
  draw();
  await settle();
  target.querySelector<HTMLButtonElement>("button[aria-label='Mark all as read']")!.click();
  flushSync();
  expect(runsRead.counts?.total, "no number, at once").toEqual({ red: 0, blue: 0, green: 0, yellow: 0, grey: 0 });
  await settle();
  expect(runsRead.counts?.total).toEqual({ red: 0, blue: 0, green: 0, yellow: 0, grey: 0 });
  const undo = toasts.items.at(-1)!;
  expect(undo.text, "the two rows and the instant's two").toBe("Marked 4 runs as read");
  undo.action!.run();
  await settle();
  await vi.waitFor(() => expect(runsRead.counts?.total).toEqual({ red: 1, blue: 1, green: 2, yellow: 0, grey: 0 }));
});

test("a result chip draws the runs its read answers, never the rows the last filter held (the rows held under a new filter)", async () => {
  const drawn = draw();
  await settle();
  drawn.next = { ...PAGE, runs: [at(LINT, run(11, "err", today(0, 30)))], pipelines: [LINT] };
  const failed = [...target.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === "Failed")!;
  failed.click();
  await settle();
  expect(numbers()).toEqual(["#11"]);
});

test("Builds hears the first rows drew once they have painted, so the pipeline list it then reads lands in a later frame (#2570)", async () => {
  let drawnAt = 0;
  draw({}, { ondrawn: () => (drawnAt += 1) });
  await turns();
  expect(numbers(), "the first rows laid").toEqual(["#12", "#11", "#10"]);
  expect(drawnAt, "not before their frame").toBe(0);
  await settle();
  expect(drawnAt).toBe(1);
});

test("a row's folders end at one line and its name starts there: the folders a link to their folder, the whole path its title (#2572)", async () => {
  const long: RecentPipeline = { ...LINT, entity_id: "tc:buildType:Verify", name: "CarrierAdapters_Contract_Verification_Nightly", path: ["Platform", "Services", "Auth gateway"] };
  draw({}, { first: { runs: [at(long, run(14, "ok", today(0, 50))), ...PAGE.runs], pipelines: [LINT, DEPLOY, long], next: null } });
  await settle();
  expect(target.querySelector(".tf-runs")?.getAttribute("data-paths")).toBe("long");
  const row = rows()[0]!;
  const id = row.querySelector(".tf-run-id")!;
  expect(id.getAttribute("title")).toBe("Platform › Services › Auth gateway › CarrierAdapters_Contract_Verification_Nightly");
  // The folders, then the name and number: two children of one grid, so the line between them is the grid's.
  expect([...id.children].map((child) => child.className)).toEqual(["tf-run-path", "tf-run-who"]);
  const path = row.querySelector<HTMLAnchorElement>("a.tf-run-path")!;
  expect(path.textContent).toBe("Platform › Services › Auth gateway ›");
  expect(path.getAttribute("href")).toBe("#/builds/folder/tc/Platform/Services/Auth%20gateway");
  // Only the lead gives way; the last word and the number stand whole.
  expect(row.querySelector(".tf-run-nmh")?.textContent).toBe("CarrierAdapters_Contract_Verification_");
  expect(row.querySelector(".tf-run-nmt")?.textContent).toBe("Nightly");
  expect(row.querySelector(".tf-run-pno")?.textContent).toBe("#14");
  // A name of one word is all last word.
  expect(rows()[1]!.querySelector(".tf-run-nmh")).toBeNull();
  expect(rows()[1]!.querySelector(".tf-run-nmt")?.textContent).toBe("Deploy");
});

test("a press on a row's folders selects that folder; a press elsewhere on the row opens the run (#2572)", async () => {
  draw();
  await settle();
  location.hash = "#/builds/recent";
  const path = rows()[1]!.querySelector<HTMLAnchorElement>("a.tf-run-path")!;
  path.click();
  await settle();
  expect(location.hash).toBe("#/builds/folder/tc/Payments/Payout");
  rows()[1]!.querySelector<HTMLElement>(".tf-run-nmt")!.click();
  await settle();
  expect(location.hash).toBe("#/build/tc%3AbuildType%3ALint/tc%3Abuild%3A11");
});

test("at a folder the folders are said from it down, and none where the pipeline sits in it (#2572)", async () => {
  const nightly: RecentPipeline = { ...LINT, entity_id: "tc:buildType:Nightly", name: "Nightly", path: ["Payments", "Payout", "Deploy"] };
  draw({}, { title: "Payout", pipelines: [LINT.entity_id, nightly.entity_id], place: ["tc", "Payments", "Payout"], paths: "short", first: { runs: [at(nightly, run(15, "ok", today(0, 55))), at(LINT, run(11, "err", today(0, 30)))], pipelines: [LINT, nightly], next: null } });
  await settle();
  expect(target.querySelector(".tf-runs")?.getAttribute("data-paths")).toBe("short");
  expect(rows()[0]!.querySelector(".tf-run-path")?.textContent).toBe("Deploy ›");
  expect(rows()[0]!.querySelector(".tf-run-id")?.getAttribute("title"), "the title still says the whole path").toBe("Payments › Payout › Deploy › Nightly");
  // In the folder itself: no words, no link, but the folders' cell keeps its place in the grid.
  expect(rows()[1]!.querySelector("a.tf-run-path")).toBeNull();
  expect(rows()[1]!.querySelector(".tf-run-id")?.firstElementChild?.className).toBe("tf-run-path");
});

test("a row's dot is in the colour of the bubble that counts its run, with its words; a row in none has none (#2572)", async () => {
  draw({}, { first: { runs: [at(DEPLOY, run(16, "ok", today(0, 58), { state: { text: "running", tone: "info" }, finished: null, duration_seconds: null })), ...PAGE.runs], pipelines: [LINT, DEPLOY], next: null } });
  await settle();
  const dot = (at: number) => rows()[at]!.querySelector(".tf-unread");
  expect(dot(0)?.className).toContain("tf-u-blue");
  expect(dot(0)?.textContent).toBe("Running, not opened yet. M marks it read.");
  expect(dot(2)?.className).toContain("tf-u-red");
  expect(dot(1), "a pass seen before the visit is in no bubble").toBeNull();
});

test("a rail row's Mark N runs as read on one pipeline takes the red dots of its runs listed here at once, the mark still out, and no other pipeline's (#2630)", async () => {
  let answer: () => void = () => {};
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: (scope) => new Promise((resolve) => (answer = () => resolve({ read: scope.runs, while_running: [] }))),
    moveSeen: async () => null,
    counts: async () => ({ pipelines: [], total: { red: 0, blue: 0, green: 0, yellow: 0, grey: 0 }, visiting: true, fresh: [] }),
    open: async () => false,
  };
  await runsRead.load();
  draw({}, { title: "Payments", pipelines: [LINT.entity_id, DEPLOY.entity_id], first: { ...PAGE, runs: [at(DEPLOY, run(13, "err", today(0, 50))), ...PAGE.runs] } });
  await settle();
  const dot = (id: string) => target.querySelector(`tr[data-run="${id}"] .tf-unread`);
  expect(dot("tc:build:11")?.className).toContain("tf-u-red");
  expect(dot("tc:build:13")?.className).toContain("tf-u-red");
  // As the menu's press does (`TfContextMenu`, `runs-read`): the pipeline, nothing the rail names by id.
  void runsRead.markAll({ runs: [], pipelines: [LINT.entity_id] });
  flushSync();
  expect(dot("tc:build:11"), "drawn read in the press's own frame").toBeNull();
  expect(dot("tc:build:13")?.className, "another pipeline's stays").toContain("tf-u-red");
  answer();
  await settle();
  expect(dot("tc:build:11")).toBeNull();
});

test("a new scope keeps the count's room while it reads, so the bar's controls hold still (#2572, moves' builds-folder-link)", async () => {
  let reads = 0;
  // The first page answers; the folder's read is still out.
  const drawn = draw({ recent: () => (reads++ === 0 ? Promise.resolve(PAGE) : new Promise<RecentRuns>(() => {})) });
  await settle();
  const room = () => target.querySelector(".tf-fcount")?.getAttribute("data-room");
  const before = room();
  expect(before, "held for a page of 200 though the first brought three: the next page lands in it").toBe("199 of 200 runs");
  drawn.scope("Payout", [LINT.entity_id]);
  await settle();
  expect(reads).toBe(2);
  expect(room(), "the folder's runs still read: the count says nothing, in the room it had").toBe(before);
});

// -- live rows (#2574) ---------------------------------------------------------

/** A run of `LINT` queued at `queued`, not started: the source gives it no number yet. */
const queued = (queuedAt: string): RunRow =>
  run(14, "ok", null, { entity_id: "tc:build:q14", number: null, state: { text: "queued", tone: null }, finished: null, duration_seconds: null, updated_at: queuedAt });

test("a queued run that starts keeps its row and its place, with the pointer off the runs too; a new run then takes the top (#2574)", async () => {
  const waiting = queued(today(0, 35));
  const drawn = draw({}, { first: { ...PAGE, runs: [PAGE.runs[0]!, at(LINT, waiting), ...PAGE.runs.slice(1)] } });
  await settle();
  const ids = () => rows().map((row) => row.dataset["run"]);
  expect(ids()).toEqual(["tc:build:12", "tc:build:q14", "tc:build:11", "tc:build:10"]);
  // It starts after #12 did, so the backend now sorts it first: the list holds its order, only its chip and number change.
  const started = { ...waiting, number: "14", state: { text: "RUNNING", tone: null }, started: today(0, 45), updated_at: today(0, 45) } as RunRow;
  drawn.next = { ...PAGE, runs: [at(LINT, started), ...PAGE.runs] };
  drawn.revision(1);
  await settle();
  expect(ids()).toEqual(["tc:build:12", "tc:build:q14", "tc:build:11", "tc:build:10"]);
  expect(rows()[1]!.querySelector(".tf-run-pno")?.textContent).toBe("#14");
  // A new run, the pointer off the runs: it takes the top, lit once, and the started run stays where it stood.
  drawn.next = { ...PAGE, runs: [at(DEPLOY, run(15, "ok", today(0, 50))), at(LINT, started), ...PAGE.runs] };
  drawn.revision(2);
  await settle();
  expect(ids()).toEqual(["tc:build:15", "tc:build:12", "tc:build:q14", "tc:build:11", "tc:build:10"]);
  expect(rows()[0]!.classList.contains("tf-run-new")).toBe(true);
  expect(rows()[2]!.classList.contains("tf-run-new")).toBe(false);
});

test("m takes a running run out of the blue and puts it back, as the row's mark does; on a passed run it does nothing (#2574)", async () => {
  const marked: unknown[] = [];
  const unmarked: unknown[] = [];
  runsRead.ports = {
    ...runsRead.ports,
    read: async () => ({ read: [], while_running: [] }),
    mark: async (scope) => (marked.push(scope.runs), { read: [], while_running: scope.runs }),
    unmark: async (runs) => (unmarked.push(runs), runs),
    open: async () => false,
  };
  await runsRead.load();
  const live = run(16, "ok", today(0, 58), { state: { text: "RUNNING", tone: null }, finished: null, duration_seconds: null });
  draw({}, { first: { runs: [at(DEPLOY, live), ...PAGE.runs], pipelines: [LINT, DEPLOY], next: null } });
  await settle();
  const press = (at: number) => rows()[at]!.querySelector(".tf-run-pno")!.dispatchEvent(new KeyboardEvent("keydown", { key: "m", bubbles: true, cancelable: true }));
  const dot = () => rows()[0]!.querySelector(".tf-unread");
  const mark = () => rows()[0]!.querySelector<HTMLButtonElement>(".tf-rowacts .tf-iconbtn");
  expect(dot()?.className).toContain("tf-u-blue");
  expect(mark()?.getAttribute("aria-label")).toBe("Mark as read");
  press(0);
  flushSync();
  expect(dot(), "out of the blue at once").toBeNull();
  expect(mark()?.getAttribute("aria-label")).toBe("Mark as unread");
  await settle();
  expect(marked).toEqual([["tc:build:16"]]);
  mark()!.click();
  flushSync();
  expect(dot()?.className, "the row's mark puts it back").toContain("tf-u-blue");
  await settle();
  expect(unmarked).toEqual([["tc:build:16"]]);
  // #12 passed: nothing to mark, by key or on hover.
  press(1);
  await settle();
  expect(marked).toHaveLength(1);
  expect(unmarked).toHaveLength(1);
  expect(rows()[1]!.querySelector(".tf-rowacts .tf-iconbtn")).toBeNull();
  expect([...rows()[1]!.querySelectorAll(".tf-rowacts .tf-btn")].map((one) => one.textContent?.trim())).toEqual(["Log", "Run again…"]);
});

test("a run that ends while the table is in front: a pass turns its blue off and adds no green, a failure turns it red (#2574)", async () => {
  runsRead.ports = { ...runsRead.ports, read: async () => ({ read: [], while_running: [] }) };
  await runsRead.load();
  const live = (no: number) => run(no, "ok", today(0, 50 + no - 16), { state: { text: "RUNNING", tone: null }, finished: null, duration_seconds: null });
  const drawn = draw({}, { first: { runs: [at(DEPLOY, live(17)), at(LINT, live(16)), ...PAGE.runs], pipelines: [LINT, DEPLOY], next: null } });
  await settle();
  const dot = (at: number) => rows()[at]!.querySelector(".tf-unread")?.className ?? null;
  expect([dot(0), dot(1)]).toEqual(["tf-unread tf-u-blue", "tf-unread tf-u-blue"]);
  const ended = (no: number, tone: "ok" | "err") => ({ ...live(no), finished: today(1, 0), duration_seconds: 300, state: { text: tone === "ok" ? "SUCCESS" : "FAILURE", tone } });
  drawn.next = { runs: [at(DEPLOY, ended(17, "ok")), at(LINT, ended(16, "err")), ...PAGE.runs], pipelines: [LINT, DEPLOY], next: null };
  drawn.revision(1);
  await settle();
  expect([dot(0), dot(1)]).toEqual([null, "tf-unread tf-u-red"]);
});

test("at a folder a new run of its pipelines waits behind Show 1 new run under the pointer; a run outside it never shows (#2574)", async () => {
  // The backend answers a folder's read with its pipelines' runs alone (`RecentFilter.pipelines`).
  let all: RecentRun[] = PAGE.runs;
  const drawn = draw(
    { recent: (filter) => Promise.resolve({ runs: all.filter((one) => filter.pipelines.length === 0 || filter.pipelines.includes(one.pipeline_id)), pipelines: [LINT, DEPLOY], next: null }) },
    { title: "Payout", pipelines: [LINT.entity_id], place: ["tc", "Payments", "Payout"], paths: "none" },
  );
  await settle();
  expect(numbers()).toEqual(["#11", "#10"]);
  const list = target.querySelector<HTMLElement>(".tf-recent")!;
  list.dispatchEvent(new PointerEvent("pointerenter"));
  all = [at(DEPLOY, run(19, "ok", today(0, 59))), at(LINT, run(18, "ok", today(0, 55))), ...PAGE.runs];
  drawn.revision(1);
  await settle();
  expect(numbers()).toEqual(["#11", "#10"]);
  expect(target.querySelector(".tf-newruns button")?.textContent).toBe("Show 1 new run");
  list.dispatchEvent(new PointerEvent("pointerleave"));
  await settle();
  expect(numbers()).toEqual(["#18", "#11", "#10"]);
  expect(rows()[0]!.classList.contains("tf-run-new")).toBe(true);
});
