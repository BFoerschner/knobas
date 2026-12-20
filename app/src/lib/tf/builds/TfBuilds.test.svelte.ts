/**
 * Builds (#848) over the IPC mirror: the pipeline list on the left with its
 * filter and chips, the selected pipeline's runs on the right, and the
 * source's word in one header line only.
 */
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { RailPipeline, RunRow } from "../../ipc/entity";
import * as entityIpc from "../../ipc/entity";
import { windowListen } from "../../ipc/shared-listen";
import { sessionFilter, sessionValue } from "../filter/filter-state.svelte";
import TfBuilds, { type BuildsPorts } from "./TfBuilds.svelte";
import { runsRead } from "./runs-read.svelte";
import { railOf } from "./builds";
import { echoEvents } from "../echo-events.fixture";
import { echoWrite, forgetEchoes } from "../queued.svelte";
import { QUEUED_RUN } from "./pipeline";
import { waitFor } from "../../shell/test-wait";

// Only the default *This job* read (#1537) reaches these; the other tests pass `ports.jobPipelines`.
vi.mock("../../ipc/sources", async (original) => ({
  ...(await original<typeof import("../../ipc/sources")>()),
  listSources: vi.fn(async () => [{ id: "jira" }, { id: "tidewater" }]),
  refreshEntity: vi.fn(async () => ({ outcome: "refreshed" })),
}));
vi.mock("../../ipc/entity", async (original) => ({
  ...(await original<typeof import("../../ipc/entity")>()),
  // The run and pipeline pages read their own item too, for *Refresh* (#2137).
  // A run's id answers a run (`build`), a pipeline's a pipeline (`build_config`), any other the ticket *This job* resolves.
  getEntity: vi.fn(async (id: string) =>
    (await import("../refresh.fixture")).detailOf(id, {}, id.includes(":build:") ? "build" : id.includes(":buildType:") ? "build_config" : "ticket"),
  ),
  jobPipelines: vi.fn(async () => []),
  // The run page in Builds reads through the bridge: its view and the ticket dialog's projects, where a test says.
  entityView: vi.fn((await original<typeof import("../../ipc/entity")>()).entityView),
  listProjects: vi.fn((await original<typeof import("../../ipc/entity")>()).listProjects),
}));
vi.mock("../../ipc/shared-listen", async (original) => {
  const real = await original<typeof import("../../ipc/shared-listen")>();
  return { ...real, windowListen: vi.fn(real.windowListen) };
});

let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;

const QUIET_RECENT = {
  recent: () => Promise.resolve({ runs: [], pipelines: [], next: null }),
  listen: () => Promise.resolve(() => {}),
  focused: () => false,
};

/** Frames asked for, run by `settle` (as `TfRecent`'s tests do): jsdom's own come on a 16 ms timer a loaded machine misses. */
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
  runsRead.forget();
  // A new session: a bare #/builds opens *All pipelines* again (#2570).
  sessionValue("builds-place").value = null;
  sessionFilter("builds-group").scope = null;
  sessionValue("builds-group").value = null;
  vi.unstubAllGlobals();
  for (const mocked of [entityIpc.entityView, entityIpc.listProjects, windowListen]) vi.mocked(mocked).mockReset();
});

async function settle() {
  for (let round = 0; round < 3; round += 1) {
    for (let turn = 0; turn < 5; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    // *All pipelines* hears its first rows painted a frame later, and the rail's list is read then (#2570).
    frames.splice(0).forEach((run) => run(0));
  }
  flushSync();
}

function run(id: string, tone: "ok" | "err", extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: id,
    number: id.split(":").at(-1) ?? null,
    state: { text: tone === "err" ? "FAILURE" : "SUCCESS", tone },
    branch: "main",
    started: "2026-08-22T10:05:00Z",
    finished: "2026-08-22T10:09:12Z",
    duration_seconds: 252,
    updated_at: "2026-08-22T10:09:12Z",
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

/** Each fixture pipeline's whole runs, by entity id: what its page reads (`pipeline_runs`), not what the rail does. */
const RUNS = new Map<string, RunRow[]>();
const runsOf = (id: string): RunRow[] => RUNS.get(id) ?? [];

/** A pipeline as the rail's read answers it (#2571): `recent` the runs of its last twelve the rail reads, `commits` what they built. */
function pipeline(id: string, name: string, recent: RunRow[]): RailPipeline {
  RUNS.set(`teamcity:buildType:${id}`, recent);
  return railOf({
    entity_id: `teamcity:buildType:${id}`,
    source_id: "teamcity",
    source_name: "TeamCity",
    name,
    group: "Payout",
    path: [],
    pinned: false,
    web_url: null,
    recent,
  });
}

const LIST: RailPipeline[] = [
  pipeline("Payout_Build", "Payout_Build", [
    run("teamcity:build:1188", "ok", { finished: null, duration_seconds: null, state: { text: "running", tone: "info" } }),
  ]),
  pipeline(
    "Payout_IntegrationTests",
    "Payout_IntegrationTests",
    Array.from({ length: 14 }, (_, i) => run(`teamcity:build:${1187 - i}`, i % 2 === 0 ? "err" : "ok")),
  ),
  pipeline("Payout_Lint", "Payout_Lint", [run("teamcity:build:904", "ok")]),
];

/** The role frame's *Sync now* (#2106), as `TfKeptPage` hands it. */
const syncNow = createRawSnippet(() => ({ render: () => '<button type="button" class="tf-btn tf-syncnow">Sync now</button>' }));

function draw(rest: string[], head = "builds", asked: string[] = [], extra: Partial<BuildsPorts> = {}, sync = false) {
  const ports: BuildsPorts = {
    // *All pipelines*' table answers nothing unless a test says (#2570): a bare #/builds draws it.
    recent: QUIET_RECENT,
    ...extra,
    pipelines: extra.pipelines ?? (() => Promise.resolve(LIST)),
    runs: (id) => {
      asked.push(id);
      return Promise.resolve(runsOf(id));
    },
  };
  page = mount(TfBuilds, { target, props: { ready: true, head, rest, job: null, ports, ...(sync ? { sync: syncNow } : {}) } });
}

const rows = () => [...target.querySelectorAll<HTMLAnchorElement>(".tf-pl-rows .tf-pi")];
const names = () => rows().map((row) => row.querySelector(".tf-pi-nm")?.textContent);

test("a pipeline's address selects it and lists its runs newest first", async () => {
  const asked: string[] = [];
  draw(["teamcity:buildType:Payout_IntegrationTests"], "builds", asked);
  await settle();
  const current = target.querySelector('.tf-pi[aria-current="true"]');
  expect(current?.querySelector(".tf-pi-nm")?.textContent).toBe("Payout_IntegrationTests");
  expect(asked).toEqual(["teamcity:buildType:Payout_IntegrationTests"]);
  expect(target.querySelector(".tf-bmain h1")?.textContent).toBe("Payout_IntegrationTests");
  const first = target.querySelector(".tf-runs tbody tr");
  expect(first?.textContent).toContain("#1187");
  expect(first?.textContent).toContain("Failed");
  expect(first?.textContent).toContain("4m 12s");
  expect(target.querySelectorAll(".tf-runs tbody tr")).toHaveLength(14);
});

test("a run's address no pipeline ran says so", async () => {
  draw(["teamcity:build:1"], "build", [], { view: () => Promise.resolve(null) });
  await settle();
  expect(target.querySelector(".tf-bmain .tf-empty")?.textContent).toContain("knobas does not hold this run.");
});

test("a run page stays up with its open ticket dialog when its pipeline leaves the list, and goes with its address (#3156)", async () => {
  const id = "teamcity:buildType:Payout_IntegrationTests";
  const view = (section?: string | null) => ({
    actions: [],
    sections: [
      {
        id: "tests",
        title: "Tests",
        count: 1,
        deferred: false,
        blocks: section === "tests" ? [{ type: "entities", title: null, rows: [{ entity_id: null, title: "gives_up_after_max_attempts", meta: null, tone: "err", chip: "new", url: null }] }] : [],
      },
    ],
  });
  vi.mocked(entityIpc.entityView).mockImplementation(((_id: string, section?: string | null) => Promise.resolve(view(section))) as unknown as typeof entityIpc.entityView);
  vi.mocked(entityIpc.listProjects).mockResolvedValue([{ source_id: "jira", key: "WEB", name: "Web" }] as never);
  const synced = new Set<(event: never) => void>();
  vi.mocked(windowListen).mockImplementation(((event: string, handler: (event: never) => void) => {
    if (event === "sync:state") synced.add(handler);
    return Promise.resolve(() => void synced.delete(handler));
  }) as unknown as typeof windowListen);
  let left = false;
  const props = $state({ rest: [id, "teamcity:build:1187"], syncRevision: 0 });
  const ports: BuildsPorts = {
    recent: QUIET_RECENT,
    pipelines: () => Promise.resolve(left ? LIST.filter((p) => p.entity_id !== id) : LIST),
    runs: (pipelineId) => (left ? Promise.reject({ code: "not_found", message: `${pipelineId} is not a pipeline in the mirror`, source_id: null }) : Promise.resolve(runsOf(pipelineId))),
  };
  page = mount(TfBuilds, {
    target,
    props: {
      ready: true,
      head: "build",
      job: null,
      ports,
      get rest() {
        return props.rest;
      },
      get syncRevision() {
        return props.syncRevision;
      },
    },
  });
  const title = () => document.querySelector<HTMLInputElement>(".tf-dialog [aria-label='Ticket title']");
  await settle();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Create ticket…")!.click();
  await settle();
  title()!.value = "Retries give up one too early";
  title()!.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  left = true;
  props.syncRevision += 1;
  for (const hear of [...synced]) hear({ payload: { source_id: "teamcity", running: false } } as never);
  await settle();
  expect(names()).not.toContain("Payout_IntegrationTests");
  expect(target.querySelector(".tf-bmain h1")?.textContent).toContain("Payout_IntegrationTests #1187");
  expect(title()?.value).toBe("Retries give up one too early");
  expect([...target.querySelectorAll(".tf-bmain .tf-banner")].map((b) => b.textContent)).toEqual(["knobas no longer holds this run. This is how it was last read."]);
  // Another address of the pipeline that left, and then the first one again: nothing is kept for either.
  for (const runId of ["teamcity:build:1186", "teamcity:build:1187"]) {
    props.rest = [id, runId];
    await settle();
    expect(target.querySelector(".tf-bmain .tf-empty")?.textContent).toContain("knobas does not hold this run.");
    expect(title()).toBeNull();
  }
});

test("a run page that never drew its run isn't kept when its pipeline leaves the list (#3156)", async () => {
  let left = false;
  const props = $state({ syncRevision: 0 });
  const ports: BuildsPorts = {
    recent: QUIET_RECENT,
    pipelines: () => Promise.resolve(left ? LIST.slice(0, 1) : LIST),
    runs: (id) => Promise.resolve(runsOf(id)),
  };
  page = mount(TfBuilds, {
    target,
    props: {
      ready: true,
      head: "build",
      job: null,
      ports,
      rest: ["teamcity:buildType:Payout_IntegrationTests", "teamcity:build:1"],
      get syncRevision() {
        return props.syncRevision;
      },
    },
  });
  await settle();
  const empty = () => target.querySelector(".tf-bmain .tf-empty");
  expect(empty()?.textContent).toContain("This pipeline's runs could not be read");
  left = true;
  props.syncRevision += 1;
  await settle();
  expect(empty()?.textContent).toContain("knobas does not hold this run.");
  expect(empty()?.querySelector("a")?.getAttribute("href")).toBe("#/builds");
});

test("Builds draws every pipeline the read answers and drops none by the source list (#1295)", async () => {
  const relay: RailPipeline = {
    ...pipeline("Rocket_Build", "Rocket_Build", [run("relay:run:7", "ok")]),
    entity_id: "relay:pipeline:Rocket_Build",
    source_id: "relay",
    source_name: "Relay CI",
  };
  const ports: BuildsPorts = {
    pipelines: () => Promise.resolve([...LIST, relay]),
    runs: (id) => Promise.resolve(runsOf(id)),
  };
  page = mount(TfBuilds, { target, props: { ready: true, head: "builds", rest: [], job: null, ports } });
  await settle();

  // Relay's one pipeline sits in its closed *Payout* fold, drawn once opened.
  expect([...target.querySelectorAll(".tf-pl h3")].map((h) => h.textContent)).toContain("Relay CI");
  const relayFold = [...target.querySelectorAll<HTMLDetailsElement>(".tf-pl-fold")].at(-1)!;
  relayFold.open = true;
  relayFold.dispatchEvent(new Event("toggle"));
  flushSync();
  expect(names()).toHaveLength(LIST.length + 1);
  expect(names()).toContain("Rocket_Build");
});

test("This job reads the pipelines of the ticket the reader opened, not the first source's same key (#1537)", async () => {
  page = mount(TfBuilds, {
    target,
    props: {
      ready: true,
      head: "builds",
      rest: [],
      job: "PAY-231",
      jobAt: "tidewater:PAY-231",
      ports: { pipelines: () => Promise.resolve(LIST), runs: () => Promise.resolve([]) },
    },
  });
  await settle();
  expect(entityIpc.jobPipelines).toHaveBeenCalledWith("tidewater:PAY-231");
  expect(entityIpc.jobPipelines).not.toHaveBeenCalledWith("jira:PAY-231");
});

test("a run queued here says queued on the rail at once; its row is read again when its read-back or a drawn run's refresh lands", async () => {
  const events = echoEvents(settle);
  /** The rail's own `item:refreshed` handler, which the test calls as the follow's refresh event would. */
  const heard: ((event: { payload: unknown }) => void)[] = [];
  let list = LIST;
  let reads = 0;
  const ports: BuildsPorts = {
    pipelines: () => Promise.resolve(list),
    // Payout_Lint's runs are read only for its rail row: the page on the right is Payout_IntegrationTests'.
    runs: (id) => (id === "teamcity:buildType:Payout_Lint" && reads++, Promise.resolve(list.find((p) => p.entity_id === id)?.recent ?? [])),
    listen: (event, handler) => {
      if (event === "item:refreshed") heard.push(handler);
      return events.listen(event, handler);
    },
  };
  page = mount(TfBuilds, { target, props: { ready: true, head: "builds", rest: [], job: null, ports } });
  await settle();
  const lint = () => rows().find((row) => row.querySelector(".tf-pi-nm")?.textContent === "Payout_Lint")!;
  expect(lint().querySelector(".tf-rg")?.getAttribute("aria-label")).toBe("Passed");
  // *Run* on Payout_Lint (its page, or a run page): the queue's answer draws it queued on the rail.
  echoWrite("teamcity:buildType:Payout_Lint", QUEUED_RUN, "", { write: { id: 51 }, base: "teamcity:build:904", many: true });
  flushSync();
  expect(lint().querySelector(".tf-rg")?.getAttribute("aria-label")).toBe("Queued");
  expect(lint().querySelector(".tf-pi-when")?.textContent).toBe("queued");
  // Its read-back names the write: its row's runs again, at once (not the whole list).
  const queued = run("teamcity:build:905", "ok", { started: null, finished: null, duration_seconds: null, trigger: "person", state: { text: "queued", tone: "info" } });
  list = LIST.map((p) => (p.name === "Payout_Lint" ? { ...p, recent: [queued, ...p.recent] } : p));
  await events.refreshed("teamcity:build:905", 51);
  expect(reads).toBe(1);
  expect(lint().querySelector(".tf-rg")?.getAttribute("aria-label")).toBe("Queued");
  // The follow reads it running: the rail reads its row again, once the wait from the last read allows (how long that
  // is, is `runs-in-flight`'s), and draws it running.
  list = LIST.map((p) => (p.name === "Payout_Lint" ? { ...p, recent: [{ ...queued, started: "2026-08-22T10:06:00Z", state: { text: "running", tone: "info" } }, ...p.recent] } : p));
  heard.forEach((handler) => handler({ payload: { entity_id: "teamcity:build:905", write_id: null, ended: "refreshed" } }));
  await waitFor(() => expect(lint().querySelector(".tf-rg")?.getAttribute("aria-label"), "the row read again, running").toBe("Running"));
  expect(reads).toBe(2);
  forgetEchoes();
});


test("a press on a folder's row selects it and toggles its fold, picked or not; its chevron folds it alone (#2971)", async () => {
  draw(["recent"]);
  await settle();
  const fold = () => target.querySelector<HTMLDetailsElement>(".tf-pl-fold")!;
  const summary = () => fold().querySelector("summary")!;
  const name = () => fold().querySelector<HTMLElement>(".tf-fold-nm")!;
  // The name stands 40 px in: a press left of it is on the chevron.
  const left = (el: HTMLElement) => vi.spyOn(el, "getBoundingClientRect").mockReturnValue(new DOMRect(40, 0, 80, 26));
  const press = (on: Element, init: MouseEventInit = {}) => {
    on.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, detail: 1, clientX: 60, ...init }));
    flushSync();
  };
  const was = fold().open;

  left(name());
  press(name());
  await settle();
  expect(location.hash).toBe("#/builds/folder/teamcity/Payout");
  expect(fold().open, "the first press toggles the fold, whether it stood open or shut").toBe(!was);

  left(name());
  press(name());
  await settle();
  expect(location.hash).toBe("#/builds/folder/teamcity/Payout");
  expect(fold().open, "a second press on the picked folder toggles it back").toBe(was);

  // On its count, beside the name, as on the name.
  location.hash = "#/builds/recent";
  await settle();
  left(name());
  press(fold().querySelector(".tf-fold-n")!, { clientX: 130 });
  await settle();
  expect(location.hash).toBe("#/builds/folder/teamcity/Payout");
  expect(fold().open).toBe(!was);

  // On the chevron, left of the name: it folds alone and selects nothing.
  location.hash = "#/builds/recent";
  await settle();
  left(name());
  press(summary(), { clientX: 10 });
  await settle();
  expect(location.hash).toBe("#/builds/recent");
  expect(fold().open).toBe(was);

  // Ctrl, ⌘ or ⇧ held: nothing.
  for (const key of ["ctrlKey", "metaKey", "shiftKey"] as const) {
    left(name());
    press(name(), { [key]: true });
    await settle();
    expect(location.hash, key).toBe("#/builds/recent");
    expect(fold().open, key).toBe(was);
  }

  // `Enter` on the folder's row does as a press on it.
  summary().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await settle();
  expect(location.hash).toBe("#/builds/folder/teamcity/Payout");
  expect(fold().open).toBe(!was);
});
