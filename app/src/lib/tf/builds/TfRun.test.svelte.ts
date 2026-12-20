/**
 * The run page (#853) over the IPC mirror and the run's view: the header and
 * its writes, the Overview leading with the first failed test, the Run and
 * Artifacts panels, and the Changes and Parameters tabs.
 */
import { createRawSnippet, flushSync, mount, unmount, type Snippet } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { DownloadTarget, PipelineRow, Project, PipelineSettings, RunLog, RunRow, SourceView } from "../../ipc/entity";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { toastLine, toasts } from "../../shell/toasts.svelte";

import { drafts } from "../drafts.svelte";
import { askAgain, forgetEchoes, echoesOn } from "../queued.svelte";
import type { RunPorts } from "./pipeline-ports";

import TfRun from "./TfRun.svelte";
import { runsRead } from "./runs-read.svelte";
import { detailOf } from "../refresh.fixture";
import { waitFor } from "../../shell/test-wait";

let target: HTMLElement;
let page: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  toasts.items = [];
  drafts.reset();
});

afterEach(() => {
  if (page) unmount(page);
  page = null;
  target.remove();
  forgetEchoes();
  runsRead.forget();
});

async function settle() {
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

const FEATURE = "feature/PAY-231-sepa-retry";
const PIPE = "teamcity:buildType:Payout_IntegrationTests";

function run(no: number, tone: "ok" | "err" | null, branch: string, extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: `teamcity:build:${no}`,
    number: String(no),
    state: tone === null ? { text: "running", tone: "info" } : { text: tone === "err" ? "FAILURE" : "SUCCESS", tone },
    branch,
    started: "2026-10-16T08:01:00Z",
    finished: tone === null ? null : "2026-10-16T08:05:12Z",
    duration_seconds: tone === null ? null : 252,
    updated_at: "2026-10-16T08:05:12Z",
    web_url: `http://ci.example/build/${no}`,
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
  run(1188, null, FEATURE, { agent: "linux-agent-01", current_step: "Step 3 of 5 is running." }),
  run(1187, "err", FEATURE, {
    trigger: "change",
    revision: "a41f2c0e9b8d7c6a",
    commit_id: "gitea:commit:a41f2c",
    agent: "linux-agent-03",
  }),
  run(1186, "ok", "main", { duration_seconds: 241 }),
  run(1185, "err", FEATURE, { duration_seconds: 268 }),
];

const PIPELINE: PipelineRow = {
  entity_id: PIPE,
  source_id: "teamcity",
  source_name: "TeamCity",
  name: "Payout_IntegrationTests",
  group: "Payouts",
  path: ["Payments", "Payouts"],
  pinned: false,
  web_url: null,
  recent: RUNS,
};

const SETTINGS: PipelineSettings = {
  repositories: [{ name: "payout-service", url: null, default_branch: "refs/heads/main", entity_id: "gitea:repo:payout-service" }],
  triggers: [],
  parameters: [
    { name: "env", value: "staging", inherited: false, secret: false, editable: true, description: null },
    { name: "test.filter", value: "", inherited: false, secret: false, editable: true, description: null },
  ],
  parameter_write_op: "set_parameter",
  parameter_specs: [],
  chain: [],
  steps: [],
};

function viewOf(running: boolean): SourceView {
  return {
    actions: [],
    sections: [
      {
        id: "overview",
        title: "Overview",
        count: null,
        deferred: false,
        blocks: [
          {
            type: "facts",
            facts: [
              // The source's own facts and commit row, which the shell no
              // longer reads: who started a run, its agent, what it is doing
              // now and its commit are the run's declared fields (#961, #1004).
              { label: "Triggered by", value: "the view's own words", tone: null },
              ...(running ? [{ label: "Now", value: "the view's own step", tone: null }] : []),
              { label: "Agent", value: "the view's own agent", tone: null },
            ],
          },
          { type: "entities", title: "Configuration", rows: [{ entity_id: PIPE, title: "Payouts / X", meta: null, tone: null, chip: null, url: null }] },
          { type: "entities", title: "Revision", rows: [{ entity_id: "gitea:commit:view", title: "payout-service", meta: null, tone: null, chip: "view-sha", url: null }] },
        ],
      },
      {
        id: "changes",
        title: "Changes",
        count: 1,
        deferred: false,
        blocks: [
          { type: "entities", title: null, rows: [{ entity_id: "gitea:commit:a41f2c", title: "PAY-231 backoff jitter", meta: "mara", tone: null, chip: "a41f2c", url: null }] },
        ],
      },
      { id: "tests", title: "Tests", count: running ? 0 : 1, deferred: true, blocks: [] },
      {
        id: "artifacts",
        title: "Artifacts",
        count: 5,
        deferred: false,
        blocks: [
          {
            type: "entities",
            title: null,
            rows: ["a.xml", "b.html", "c.log", "d.log", "e.info"].map((name) => ({ entity_id: null, title: name, meta: "1 KB", tone: null, chip: null, url: `http://ci.example/a/${name}` })),
          },
        ],
      },
      {
        id: "parameters",
        title: "Parameters",
        count: 2,
        deferred: false,
        blocks: [
          {
            type: "settings",
            title: null,
            entity: "teamcity:build:1187",
            write_op: "",
            values: [
              { name: "env", value: "prod-dryrun", inherited: false, secret: false, editable: false, description: null },
              { name: "test.filter", value: "", inherited: false, secret: false, editable: false, description: null },
            ],
          },
        ],
      },
    ],
  };
}

const TESTS: SourceView = {
  actions: [],
  sections: [
    {
      id: "tests",
      title: "Tests",
      count: 1,
      deferred: false,
      blocks: [
        { type: "entities", title: null, rows: [{ entity_id: null, title: "sepa::retry::gives_up_after_max_attempts", meta: null, tone: "err", chip: "new", url: null }] },
        { type: "text", markdown: false, text: "assertion `left == right` failed\n  left: 6\n right: 5\n  at tests/sepa_retry.rs:14:5" },
      ],
    },
  ],
};

interface Drawn {
  downloads: DownloadTarget[];
  writes: WriteOpPayload[];
  opened: string[];
  views: string[];
  /** Moves the page to another tab of the same run, as the address does. */
  go: (tab?: string) => void;
  /** Moves the page to another run of the pipeline. */
  goRun: (runId: string) => void;
  /** How many times the pipeline's runs were read. */
  reads: number;
  /** What the next runs read answers; a code and its words refuse it. */
  next: RunRow[] | { code: string; message: string } | Promise<RunRow[]>;
  /** Fire `sync:state` as the shell hears it, to every listener the page holds. */
  sync: (payload: unknown) => void;
  /** Fire another event the page hears: `view:fresh` (ADR-0042), `item:refreshed`. */
  fire: (event: string, payload: unknown) => void;
  /** How many `sync:state` listeners the page holds. */
  listening: () => number;
}

function draw(
  runId = "teamcity:build:1187",
  tab?: string,
  overrides: Partial<RunPorts> = {},
  runs: RunRow[] = RUNS,
  sync?: Snippet,
): Drawn {
  const props = $state({ rest: [PIPE, runId, ...(tab ? [tab] : [])] });
  const handlers = new Set<(event: { payload: unknown }) => void>();
  const others = new Set<{ event: string; handler: (event: { payload: unknown }) => void }>();
  const drawn: Drawn = {
    downloads: [],
    writes: [],
    opened: [],
    views: [],
    go: (to) => (props.rest = [PIPE, props.rest[1]!, ...(to ? [to] : [])]),
    goRun: (to) => (props.rest = [PIPE, to]),
    reads: 0,
    next: runs,
    sync: (payload) => {
      for (const handler of [...handlers]) handler({ payload });
    },
    fire: (event, payload) => {
      for (const one of [...others]) if (one.event === event) one.handler({ payload });
    },
    listening: () => handlers.size,
  };
  const ports: RunPorts = {
    older: () => Promise.resolve([]),
    settings: () => Promise.resolve(SETTINGS),
    adapters: () => Promise.resolve([]),
    sources: () => Promise.resolve([]),
    syncStatus: () => Promise.resolve([]),
    jobBranches: () => Promise.resolve([FEATURE]),
    submitWrite: (payload) => {
      drawn.writes.push(payload);
      return Promise.resolve({ id: 9 } as QueuedWrite);
    },
    openExternal: (url) => {
      drawn.opened.push(url);
      return Promise.resolve();
    },
    presets: () => Promise.resolve([]),
    savePreset: (preset) => Promise.resolve(preset),
    deletePreset: () => Promise.resolve(),
    repoBranches: () => Promise.resolve(["main", FEATURE]),
    runParameters: () => Promise.resolve([{ name: "env", value: "prod-dryrun" }]),
    log: () => Promise.resolve(null),
    tests: () => Promise.resolve(null),
    history: () => Promise.resolve(null),
    artifacts: () => Promise.resolve([]),
    bytes: () => Promise.resolve(null),
    preview: () => Promise.resolve(null),
    download: (_runId, target) => {
      drawn.downloads.push(target);
      return Promise.resolve(`/Users/mara/Downloads/${target.kind === "file" ? target.path : target.kind}`);
    },
    view: (id, section) => {
      drawn.views.push(section ?? "");
      if (section === "tests") return Promise.resolve(TESTS);
      return Promise.resolve(viewOf(id === "teamcity:build:1188"));
    },
    listen: (event, handler) => {
      if (event !== "sync:state") {
        const other = { event, handler };
        others.add(other);
        return Promise.resolve(() => void others.delete(other));
      }
      const mine = (e: { payload: unknown }) => handler(e);
      handlers.add(mine);
      return Promise.resolve(() => void handlers.delete(mine));
    },
    follower: () => ({ follow: () => () => {} }),
    projects: () => Promise.resolve(PROJECTS),
    links: () => Promise.resolve([]),
    owedTickets: () => Promise.resolve([]),
    refusedWrites: () => Promise.resolve([]),
    getEntity: (id) => Promise.resolve(detailOf(id)),
    ...overrides,
  };
  const crumbs = createRawSnippet((parts: () => { name: string }[]) => ({
    render: () => `<nav class="tf-crumbs"></nav>`,
    setup: (nav) => {
      $effect(() => {
        nav.textContent = parts()
          .map((p) => p.name)
          .join(" › ");
      });
    },
  }));
  page = mount(TfRun, {
    target,
    props: {
      pipeline: PIPELINE,
      get rest() {
        return props.rest;
      },
      job: "PAY-231",
      runs: () => {
        drawn.reads += 1;
        return "code" in drawn.next ? Promise.reject({ ...drawn.next, source_id: null }) : Promise.resolve(drawn.next);
      },
      crumbs,
      ports,
      sync,
    },
  });
  return drawn;
}

function button(name: string): HTMLButtonElement | undefined {
  return [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name);
}

// -- the header (R-9.9) --------------------------------------------------------

// -- Overview (R-9.11) ---------------------------------------------------------

// The problem block is a shared part (#2791): this is the run page's own use of it, its actions the run page's.
test("a failed run's Overview leads with a problem block: the first failed test, its assertion, its actions, and how the runs before it went", async () => {
  draw();
  await settle();
  const problem = target.querySelector(".tf-problem")!;
  expect(problem.querySelector("h3")?.textContent).toBe("1 test failed: sepa::retry::gives_up_after_max_attempts");
  expect(problem.querySelector("pre")?.textContent).toBe("assertion `left == right` failed\n  left: 6\n right: 5\n  at tests/sepa_retry.rs:14:5");
  const acts = [...problem.querySelectorAll(".tf-acts > *")].map((el) => [el.textContent?.trim(), el.getAttribute("href")]);
  expect(acts).toEqual([
    ["Show in log", "#/build/teamcity%3AbuildType%3APayout_IntegrationTests/teamcity%3Abuild%3A1187/log"],
    ["Open the test file", "#/repo/gitea%3Arepo%3Apayout-service/files/tests/sepa_retry.rs"],
    ["Create ticket…", null],
  ]);
  expect(problem.querySelector(".tf-dim")?.textContent).toBe("Also failed in #1185 on this branch. #1186 on main passed.");
  // Heading, detail, actions, then the context line: the order the README's `build` shot draws.
  expect([...problem.children].map((el) => el.tagName.toLowerCase())).toEqual(["h3", "pre", "div", "span"]);
});

// -- Changes and Parameters (R-9.11) ------------------------------------------

// -- the steps bar (#1003, R-9.10) ---------------------------------------------

// The steps bar is a shared part (#2791): this is the run page's own use of it, a press opening its Log tab.
const STEPPED: RunLog = {
  total: 9,
  steps: [
    { name: "Checkout", first: 1, last: 2, seconds: 12, tone: null },
    { name: "cargo build --tests", first: 3, last: 5, seconds: 130, tone: "warn" },
    { name: "cargo test --test sepa_retry", first: 6, last: 9, seconds: 82, tone: "err" },
  ],
  lines: Array.from({ length: 9 }, (_, i) => ({
    number: i + 1,
    time: "10:06:00",
    text: i === 8 ? "Process exited with code 101" : `line ${i + 1}`,
    tone: i === 8 ? ("err" as const) : null,
    step: i < 2 ? 0 : i < 5 ? 1 : 2,
  })),
};

const steps = () => [...target.querySelectorAll<SVGAElement>('.tf-stepsbar [aria-label="Steps"] a')];

test("under the header, the steps bar draws a segment per step, the failed one toned, and a press opens the Log tab at that step", async () => {
  const scrolled: string[] = [];
  Element.prototype.scrollIntoView = function (this: Element) {
    scrolled.push(this.getAttribute("data-s") ?? "");
  };
  const drawn = draw("teamcity:build:1187", undefined, { log: () => Promise.resolve(STEPPED) });
  await settle();
  const segments = steps();
  expect(segments.map((a) => a.querySelector("text")?.textContent)).toEqual(["Checkout", "cargo build --tests", "cargo test --test sepa_retry"]);
  expect(segments.map((a) => a.querySelector("text")?.getAttribute("class") ?? "")).toEqual(["", "tf-sbcmd", "tf-sbcmd"]);
  expect(segments.map((a) => a.querySelector("title")?.textContent)).toEqual(["Checkout, 12s", "cargo build --tests, 2m 10s", "cargo test --test sepa_retry, 1m 22s"]);
  expect(segments.map((a) => a.getAttribute("aria-label"))).toEqual(["Checkout, 12s", "cargo build --tests, 2m 10s", "cargo test --test sepa_retry, 1m 22s"]);
  expect(segments.map((a) => a.querySelector("rect")?.getAttribute("class"))).toEqual(["tf-sbseg tf-ok", "tf-sbseg tf-ok", "tf-sbseg tf-err"]);
  // As wide as its time where the bar has no width to fit names to: 130 s of 224 s.
  expect(parseFloat(segments[1]!.querySelector("svg")!.getAttribute("width")!)).toBeCloseTo(58.04, 1);
  expect(segments.map((a) => a.querySelectorAll(".tf-sbgap").length)).toEqual([0, 1, 1]);
  expect(segments.every((a) => a.getAttribute("href") === `#/build/${encodeURIComponent(PIPE)}/${encodeURIComponent("teamcity:build:1187")}/log`)).toBe(true);

  segments[1]!.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
  drawn.go("log");
  await settle();
  expect(target.querySelector<HTMLDetailsElement>('details[data-s="1"]')!.open).toBe(true);
  expect(scrolled).toEqual(["1"]);
});

test("the steps bar keeps its room while the log is read, then says a run has no log, or a log no steps", async () => {
  let answer!: () => void;
  const late = new Promise<void>((resolve) => (answer = resolve));
  draw("teamcity:build:1187", undefined, { log: async () => (await late, null) });
  await settle();
  const room = () => target.querySelector(".tf-stepsbar");
  expect(room()?.classList.contains("tf-sbnone"), "the bar's room while the log is read").toBe(true);
  expect(room()!.textContent?.trim()).toBe("");
  answer();
  await settle();
  expect(room()!.textContent?.trim()).toBe("No log");
  expect(target.querySelector('[aria-label="Steps"]')).toBeNull();
  unmount(page!);
  page = null;
  draw("teamcity:build:1187", undefined, { log: () => Promise.resolve({ ...STEPPED, steps: [] }) });
  await settle();
  expect(room()?.classList.contains("tf-sbnone")).toBe(true);
  expect(room()!.textContent?.trim()).toBe("No steps in the log");
  expect(target.querySelector('[aria-label="Steps"]')).toBeNull();
});

// -- a sync finishing reads again (#1450) ---------------------------------------

// -- a run queued here shows on the pipeline page (#1449) -----------------------

// -- Create ticket (R-9.11, #1451) ---------------------------------------------

const PROJECTS: Project[] = [
  { source_id: "jira", key: "PAY", name: "Payments" },
  { source_id: "jira", key: "WEB", name: "Web" },
] as Project[];

const FILED_TITLE = "sepa::retry::gives_up_after_max_attempts fails in Payout_IntegrationTests #1187";

const dialogButton = (name: string) =>
  [...document.querySelectorAll<HTMLButtonElement>(".tf-dialog button")].find((b) => b.textContent?.trim() === name);

test("filing queues a CreateTicket in the picked project, linked to the run, and the problem block says it is queued", async () => {
  const linked: (string | undefined)[] = [];
  const drawn = draw("teamcity:build:1187", undefined, {
    submitWrite: (payload, linkTo) => {
      drawn.writes.push(payload);
      linked.push(linkTo);
      return Promise.resolve({ id: 41 } as QueuedWrite);
    },
  });
  await settle();
  button("Create ticket…")!.click();
  await settle();
  const select = document.querySelector<HTMLSelectElement>(".tf-dialog select[aria-label='Project the ticket goes in']")!;
  select.value = "jira:WEB";
  select.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(drawn.writes).toHaveLength(1);
  const create = (drawn.writes[0] as { CreateTicket: Record<string, string> }).CreateTicket;
  expect(create.entity).toBe("jira:WEB");
  expect(create.title).toBe(FILED_TITLE);
  expect(create.ticket_type).toBe("Task");
  expect(create.body).toContain("assertion `left == right` failed");
  expect(linked).toEqual(["teamcity:build:1187"]);
  expect(document.querySelector(".tf-dialog")).toBeNull();
  expect(toasts.items.at(-1)!.text).toBe(`Queued: ticket ${FILED_TITLE}.`);
  expect(button("Create ticket…")).toBeUndefined();
  expect(target.querySelector(".tf-problem .tf-acts")?.textContent).toContain("Ticket queued");
  expect(echoesOn("teamcity:build:1187", "ticket").map((m) => m.text)).toEqual([FILED_TITLE]);
});

// -- a ticket the queue refuses, and a run knobas no longer holds (#3154) --------

const RUN = "teamcity:build:1187";
const DRAFT = `run-ticket:${RUN}`;
const TYPED = { project: "jira:WEB", type: "Bug", title: "Retries give up one too early", body: "Seen since the backoff change." };

const field = (label: string) => document.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>(`.tf-dialog [aria-label='${label}']`)!;

function typeIn(label: string, words: string) {
  const at = field(label);
  at.value = words;
  at.dispatchEvent(new Event(at instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  flushSync();
}

/** *Create ticket…*, and every field of the dialog changed from what the failing test filled in. */
async function openAndType() {
  button("Create ticket…")!.click();
  await settle();
  typeIn("Project the ticket goes in", TYPED.project);
  typeIn("Ticket type", TYPED.type);
  typeIn("Ticket title", TYPED.title);
  typeIn("Ticket description", TYPED.body);
}

const inDialog = () => ({
  project: field("Project the ticket goes in").value,
  type: field("Ticket type").value,
  title: field("Ticket title").value,
  body: field("Ticket description").value,
});

const dialogOpen = () => document.querySelector(".tf-dialog") !== null;

function pressEscape() {
  document.querySelector(".tf-dialog")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  flushSync();
}

/** Every send `submit_write` was asked, answered in turn by `answers`, the last one again once they run out. */
function sends(...answers: (() => Promise<QueuedWrite>)[]) {
  const asked: { payload: WriteOpPayload; linkTo: string | undefined }[] = [];
  const submitWrite: RunPorts["submitWrite"] = (payload, linkTo) => {
    asked.push({ payload, linkTo });
    return (answers[asked.length - 1] ?? answers.at(-1)!)();
  };
  return { asked, submitWrite };
}

const queuedAs = (id: number) => () => Promise.resolve({ id } as QueuedWrite);
const refusedWith = (code: string, message: string) => () => Promise.reject({ code, message, source_id: null });

test("a ticket the queue refuses leaves the dialog open with what was typed, and Esc keeps it for the next Create ticket…", async () => {
  const { submitWrite } = sends(refusedWith("invalid", "jira offers no create_ticket"));
  draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(dialogOpen()).toBe(true);
  expect(inDialog()).toEqual(TYPED);
  expect(drafts.has(DRAFT)).toBe(true);
  expect(toasts.items.map((toast) => toast.text)).toEqual(["Could not queue the ticket: jira offers no create_ticket"]);
  expect(dialogButton("Create ticket")!.disabled).toBe(false);
  pressEscape();
  expect(dialogOpen()).toBe(false);
  button("Create ticket…")!.click();
  await settle();
  expect(inDialog()).toEqual(TYPED);
});

test("a run knobas no longer holds: the ticket is sent once more without the link, and its one toast says so, queued and sent", async () => {
  const { asked, submitWrite } = sends(refusedWith("not_found", `${RUN} is not in the mirror, so nothing can be linked to it`), queuedAs(41));
  const hears: ((row: QueuedWrite | undefined) => void)[] = [];
  draw(RUN, undefined, { submitWrite, follower: () => ({ follow: (_id, hear) => (hears.push(hear), () => {}) }) });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  const payload = { CreateTicket: { entity: TYPED.project, title: TYPED.title, body: TYPED.body, ticket_type: TYPED.type } };
  expect(asked).toEqual([
    { payload, linkTo: RUN },
    { payload, linkTo: undefined },
  ]);
  expect(toasts.items.map((toast) => toast.text)).toEqual([
    "Queued without its link: ticket Retries give up one too early. This run is no longer in knobas.",
  ]);
  expect(target.querySelector(".tf-problem .tf-acts")?.textContent).toContain("Ticket queued");
  for (const hear of hears) hear(undefined);
  await settle();
  expect(toasts.items.map((toast) => toast.text)).toEqual([
    "Sent without its link: ticket Retries give up one too early. This run is no longer in knobas.",
  ]);
  expect(target.querySelector(".tf-problem .tf-acts")?.textContent).toContain("Ticket sent");
});

test("the lost link is said at the start of the toast, which a long title's cut leaves whole, and the reason at its end", async () => {
  const { submitWrite } = sends(refusedWith("not_found", `${RUN} is not in the mirror`), queuedAs(41));
  draw(RUN, undefined, { submitWrite });
  await settle();
  button("Create ticket…")!.click();
  await settle();
  typeIn("Project the ticket goes in", "jira:WEB");
  dialogButton("Create ticket")!.click();
  await settle();
  expect(toastLine(toasts.items[0]!.text)).toEqual({
    head: `Queued without its link: ticket ${FILED_TITLE}. `,
    tail: "This run is no longer in knobas.",
  });
});

test("a refusal that may come after the write was queued is not sent again", async () => {
  const { asked, submitWrite } = sends(refusedWith("internal", "the queue could not be written"));
  draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(asked).toHaveLength(1);
  expect(toasts.items.map((toast) => [toast.tone, toast.text])).toEqual([["err", "Could not queue the ticket: the queue could not be written"]]);
  expect(dialogOpen()).toBe(true);
});

test("the ticket refused without the link too says that refusal alone, and the dialog stays with what was typed", async () => {
  const { asked, submitWrite } = sends(refusedWith("not_found", `${RUN} is not in the mirror`), refusedWith("not_found", "no source jira"));
  draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(asked).toHaveLength(2);
  expect(toasts.items.map((toast) => [toast.tone, toast.text])).toEqual([["err", "Could not queue the ticket: no source jira"]]);
  expect(inDialog()).toEqual(TYPED);
  expect(drafts.has(DRAFT)).toBe(true);
});

test("a queued ticket ends its draft, as Cancel does, and Esc keeps it", async () => {
  draw(RUN, undefined, { submitWrite: sends(queuedAs(41)).submitWrite });
  await settle();
  await openAndType();
  pressEscape();
  expect(drafts.has(DRAFT)).toBe(true);
  button("Create ticket…")!.click();
  await settle();
  dialogButton("Cancel")!.click();
  await settle();
  expect(dialogOpen()).toBe(false);
  expect(drafts.has(DRAFT)).toBe(false);
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(dialogOpen()).toBe(false);
  expect(drafts.has(DRAFT)).toBe(false);
});

/** A send whose answer waits for `answer`. */
function heldSend() {
  let answer = (_: QueuedWrite) => {};
  const waiting = new Promise<QueuedWrite>((resolve) => (answer = resolve));
  return { ...sends(() => waiting), answer: () => answer({ id: 41 } as QueuedWrite) };
}

test("while the answer is out Create ticket is off, in the dialog opened again too, and the queued ticket closes that one", async () => {
  const { asked, submitWrite, answer } = heldSend();
  draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(dialogButton("Create ticket")!.disabled).toBe(true);
  dialogButton("Create ticket")!.click();
  pressEscape();
  expect(drafts.has(DRAFT)).toBe(true);
  button("Create ticket…")!.click();
  await settle();
  expect(inDialog()).toEqual(TYPED);
  expect(dialogButton("Create ticket")!.disabled).toBe(true);
  dialogButton("Create ticket")!.click();
  await settle();
  expect(asked).toHaveLength(1);
  answer();
  await settle();
  expect(dialogOpen()).toBe(false);
  expect(drafts.has(DRAFT)).toBe(false);
});

test("a ticket queued after the page was left forgets its draft", async () => {
  const { submitWrite, answer } = heldSend();
  draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  await settle();
  unmount(page!);
  page = null;
  expect(drafts.has(DRAFT)).toBe(true);
  answer();
  await settle();
  expect(drafts.has(DRAFT)).toBe(false);
});

test("a dialog opened again after a look at another tab waits for the same answer, and the queued ticket closes it", async () => {
  const { asked, submitWrite, answer } = heldSend();
  const drawn = draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  pressEscape();
  drawn.go("changes");
  await settle();
  drawn.go();
  await settle();
  button("Create ticket…")!.click();
  await settle();
  expect(inDialog()).toEqual(TYPED);
  expect(dialogButton("Create ticket")!.disabled).toBe(true);
  answer();
  await settle();
  expect(dialogOpen()).toBe(false);
  expect(drafts.has(DRAFT)).toBe(false);
  expect(asked).toHaveLength(1);
});

test("Edit and resend over an open dialog brings the queue's words, and the open one's stay its draft", async () => {
  draw(RUN);
  await settle();
  await openAndType();
  const queued = { project: "jira:PAY", type: "Task", title: "Filed earlier", body: "As it was filed." };
  askAgain(RUN, "ticket", queued);
  await settle();
  expect(inDialog()).toEqual(queued);
  expect(JSON.parse(drafts.get(DRAFT))).toEqual(TYPED);
});

test("a ticket queued once the page shows another run leaves that run's dialog and draft alone", async () => {
  const { submitWrite, answer } = heldSend();
  const drawn = draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  dialogButton("Create ticket")!.click();
  pressEscape();
  drawn.goRun("teamcity:build:1185");
  await settle();
  await openAndType();
  answer();
  await settle();
  expect(inDialog()).toEqual(TYPED);
  expect(drafts.has("run-ticket:teamcity:build:1185")).toBe(true);
  expect(drafts.has(DRAFT)).toBe(false);
  expect(echoesOn(RUN, "ticket")).toHaveLength(1);
});

test("Edit and resend refused again keeps its dialog and its words, and writes none under the run's draft", async () => {
  draw(RUN, undefined, { submitWrite: sends(refusedWith("invalid", "jira offers no create_ticket")).submitWrite });
  await settle();
  askAgain(RUN, "ticket", TYPED);
  await settle();
  dialogButton("Create ticket")!.click();
  await settle();
  expect(toasts.items).toHaveLength(1);
  expect(inDialog()).toEqual(TYPED);
  typeIn("Ticket title", "Retries give up early");
  expect(drafts.has(DRAFT)).toBe(false);
});

// -- a run that leaves knobas while its page is open (#3156) ---------------------

const WITHOUT = RUNS.filter((one) => one.entity_id !== RUN);
const NO_LONGER = "knobas no longer holds this run. This is how it was last read.";
const NOT_HELD = "knobas does not hold this run. It may not have synced yet.";

/** A sync of the run's source ends, and the read again of the runs answers `next`. */
async function syncEnds(drawn: Drawn, next: Drawn["next"]) {
  drawn.next = next;
  drawn.sync({ source_id: "teamcity", running: false });
  await settle();
}

const banners = () => [...target.querySelectorAll(".tf-banner")].map((one) => one.textContent?.trim());
const heading = () => target.querySelector("h1")?.textContent?.replace(/\s+/g, " ").trim();

test("a run that leaves under Create ticket's dialog keeps its page and the dialog, and the ticket goes without the link", async () => {
  const { asked, submitWrite } = sends(refusedWith("not_found", `${RUN} is not in the mirror`), queuedAs(41));
  const drawn = draw(RUN, undefined, { submitWrite });
  await settle();
  await openAndType();
  await syncEnds(drawn, WITHOUT);
  expect(heading()).toContain("Payout_IntegrationTests #1187");
  expect(banners()).toEqual([NO_LONGER]);
  expect(inDialog()).toEqual(TYPED);
  expect(drafts.has(DRAFT)).toBe(true);
  dialogButton("Create ticket")!.click();
  await settle();
  expect(asked.map((one) => one.linkTo)).toEqual([RUN, undefined]);
  expect(toasts.items.map((toast) => toast.text)).toEqual([`Queued without its link: ticket ${TYPED.title}. This run is no longer in knobas.`]);
  expect(dialogOpen()).toBe(false);
  expect(drafts.has(DRAFT)).toBe(false);
});

test("the page of a run that left stays once the dialog is closed, and Create ticket… opens on the typed words", async () => {
  const drawn = draw(RUN);
  await settle();
  await openAndType();
  await syncEnds(drawn, WITHOUT);
  pressEscape();
  expect(heading()).toContain("#1187");
  expect(banners()).toEqual([NO_LONGER]);
  button("Create ticket…")!.click();
  await settle();
  expect(inDialog()).toEqual(TYPED);
});

test("Run again with changes… keeps its branch when the run leaves, and runs it", async () => {
  const drawn = draw(RUN);
  await settle();
  button("Run again with changes…")!.click();
  await settle();
  const branch = () => document.querySelector<HTMLInputElement>(".tf-dialog [role=combobox]")!;
  branch().value = "release/2026-10";
  branch().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  await syncEnds(drawn, WITHOUT);
  expect(branch()?.value).toBe("release/2026-10");
  dialogButton("Run")!.click();
  await settle();
  expect(drawn.writes).toHaveLength(1);
  expect((drawn.writes[0] as { RunBuild: { branch: string } }).RunBuild.branch).toBe("release/2026-10");
});

test("the last read is kept for the address and the page it was drawn on, and nothing else", async () => {
  const drawn = draw(RUN);
  await settle();
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  drawn.goRun("teamcity:build:1185");
  await settle();
  expect(heading()).toContain("#1185");
  expect(banners()).toEqual([]);
  drawn.goRun(RUN);
  await settle();
  expect(target.textContent).toContain(NOT_HELD);
  expect(banners()).toEqual([]);
  // From the state straight to a run knobas doesn't hold.
  await syncEnds(drawn, RUNS);
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  drawn.goRun("teamcity:build:1");
  await settle();
  expect(target.textContent).toContain(NOT_HELD);
  expect(banners()).toEqual([]);
  // A page opened on a run knobas doesn't hold has no last read to keep.
  unmount(page!);
  page = null;
  draw(RUN, undefined, {}, WITHOUT);
  await settle();
  expect(target.textContent).toContain(NOT_HELD);
  expect(banners()).toEqual([]);
});

test("the last read of one run stands for no other: one that left with it is not drawn from it, also while the runs are still being read", async () => {
  const drawn = draw(RUN);
  await settle();
  const left = WITHOUT.filter((one) => one.entity_id !== "teamcity:build:1185");
  await syncEnds(drawn, left);
  expect(banners()).toEqual([NO_LONGER]);
  let answer = (_: RunRow[]) => {};
  drawn.next = new Promise<RunRow[]>((resolve) => (answer = resolve));
  drawn.goRun("teamcity:build:1185");
  await settle();
  expect(banners()).toEqual([]);
  expect(heading()).toBeUndefined();
  answer(left);
  await settle();
  expect(target.textContent).toContain(NOT_HELD);
  expect(banners()).toEqual([]);
});

test("a run a later read finds again is drawn as that read says, without the line", async () => {
  const drawn = draw(RUN);
  await settle();
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  await syncEnds(drawn, RUNS.map((one) => (one.entity_id === RUN ? run(1187, "ok", FEATURE) : one)));
  expect(banners()).toEqual([]);
  expect(target.querySelector(".tf-run-chip")?.textContent?.trim()).toBe("Passed");
});

test("a run found again drops what was said of it while it was gone at once, not when its slow reads answer", async () => {
  let gone = false;
  let back = false;
  const never = new Promise<never>(() => {});
  const drawn = draw(RUN, undefined, {
    getEntity: (id) => (back ? never : Promise.resolve(detailOf(id, gone ? { deleted_at: "2026-10-16T09:00:00Z" } : {}))),
    view: (_id, section) =>
      back ? never : gone ? Promise.reject({ code: "not_found", message: "no such build", source_id: null }) : Promise.resolve(section === "tests" ? TESTS : viewOf(false)),
  });
  await settle();
  gone = true;
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  back = true;
  await syncEnds(drawn, RUNS);
  expect(heading()).toContain("#1187");
  expect(banners()).toEqual([]);
  expect(target.textContent).not.toContain("could not be read");
});

test("a run in flight that left and that a refresh finds again is read whole, as one that moved on", async () => {
  const IN_FLIGHT = "teamcity:build:1188";
  let gone = false;
  const drawn = draw(IN_FLIGHT, undefined, {
    view: () => {
      drawn.views.push("");
      return gone ? Promise.reject({ code: "not_found", message: "no such build", source_id: null }) : Promise.resolve(viewOf(true));
    },
  });
  await settle();
  gone = true;
  await syncEnds(drawn, RUNS.slice(1));
  expect(banners()).toEqual([NO_LONGER]);
  gone = false;
  drawn.next = RUNS;
  const views = drawn.views.length;
  drawn.fire("item:refreshed", { entity_id: IN_FLIGHT, write_id: null, ended: "refreshed" });
  await settle();
  expect(banners()).toEqual([]);
  expect(drawn.views.length).toBe(views + 1);
  expect(target.textContent).not.toContain("could not be read");
});

test("a read of the runs that fails is no run gone: the last answer stays, and the page says the read failed", async () => {
  const drawn = draw(RUN);
  await settle();
  await syncEnds(drawn, { code: "internal", message: "the database is not up yet" });
  expect(heading()).toContain("#1187");
  expect(banners()).toEqual([]);
  expect(target.textContent).toContain("Runs could not be read: the database is not up yet");
});

test("a run whose pipeline left is gone too: the runs read answers not_found for a pipeline knobas doesn't hold", async () => {
  const drawn = draw(RUN);
  await settle();
  await syncEnds(drawn, { code: "not_found", message: `${PIPE} is not a pipeline in the mirror` });
  expect(heading()).toContain("#1187");
  expect(banners()).toEqual([NO_LONGER]);
  expect(target.textContent).not.toContain("could not be read");
});

test("older runs that can't be read leave it open whether the run is gone, whatever the source calls it", async () => {
  const drawn = draw(RUN, undefined, { older: () => Promise.reject({ code: "not_found", message: "no such build type", source_id: "teamcity" }) });
  await settle();
  await syncEnds(drawn, WITHOUT);
  expect(heading()).toContain("#1187");
  expect(banners()).toEqual([]);
  expect(target.textContent).toContain("Runs could not be read: no such build type");
});

test("what knobas held of the view keeps its own note beside the line, with the source's answer", async () => {
  const heldAt = new Date(Date.now() - 10 * 60_000).toISOString();
  const drawn = draw(RUN, undefined, {
    view: (_id, section) => Promise.resolve(section === "tests" ? TESTS : { ...viewOf(false), held_at: heldAt }),
  });
  await settle();
  await syncEnds(drawn, WITHOUT);
  drawn.fire("view:fresh", { entity_id: RUN, section: null, failed: "no such build" });
  await settle();
  expect(banners()).toEqual([NO_LONGER]);
  expect(target.querySelector(".tf-heldnote")?.textContent).toBe("As knobas read it 10 min ago. TeamCity did not answer: no such build");
});

test("a run that left before its view was ever read says both, and claims nothing about its changes or parameters", async () => {
  const drawn = draw(RUN, "changes", { view: () => Promise.reject({ code: "unreachable", message: "connection refused", source_id: "teamcity" }) });
  await settle();
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  expect(target.textContent).toContain("The run could not be read from TeamCity: connection refused");
  expect(target.textContent).not.toContain("No changes in this run.");
  drawn.go("params");
  await settle();
  expect(target.querySelector("table[aria-label='Parameters']")).toBeNull();
});

test("a run that left is said once: no withdrawn banner and no failed view beside the line, also while the runs are still being read", async () => {
  let gone = false;
  const drawn = draw(RUN, "params", {
    getEntity: (id) => Promise.resolve(detailOf(id, gone ? { deleted_at: "2026-10-16T09:00:00Z" } : {})),
    view: (_id, section) =>
      gone ? Promise.reject({ code: "not_found", message: "no such build", source_id: null }) : Promise.resolve(section === "tests" ? TESTS : viewOf(false)),
  });
  await settle();
  const table = () => target.querySelector("table[aria-label='Parameters']")?.textContent;
  const before = table();
  expect(before).toContain("prod-dryrun");
  gone = true;
  let answer = (_: RunRow[]) => {};
  await syncEnds(drawn, new Promise<RunRow[]>((resolve) => (answer = resolve)));
  expect(banners()).toEqual([]);
  expect(target.textContent).not.toContain("could not be read");
  answer(WITHOUT);
  await settle();
  expect(banners()).toEqual([NO_LONGER]);
  expect(target.textContent).not.toContain("could not be read");
  expect(table()).toBe(before);
});

test("the header's buttons stay as they were when the run leaves, and Re-run queues", async () => {
  const drawn = draw(RUN);
  await settle();
  const buttons = () =>
    [...target.querySelectorAll<HTMLButtonElement>("header.tf-fhead button")].map((b) => [b.textContent?.trim(), b.disabled, b.getAttribute("aria-disabled")]);
  const before = buttons();
  expect(before.length).toBeGreaterThan(3);
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  expect(buttons()).toEqual(before);
  button("Re-run")!.click();
  await settle();
  expect(drawn.writes.map((write) => Object.keys(write)[0])).toEqual(["RunBuild"]);
});

test("an open Log tab keeps its lines when the run leaves and its log can't be read", async () => {
  let gone = false;
  const drawn = draw(RUN, "log", { log: () => (gone ? Promise.reject({ code: "not_found", message: "no such build", source_id: null }) : Promise.resolve(STEPPED)) });
  await settle();
  expect(target.textContent).toContain("Process exited with code 101");
  gone = true;
  await syncEnds(drawn, WITHOUT);
  expect(banners()).toEqual([NO_LONGER]);
  expect(target.textContent).toContain("Process exited with code 101");
});

// Which runs are in flight, so that a finished one is not refreshed, is `inFlight`'s, held in `runs-in-flight.test.ts`.
test("a run in flight is refreshed at the source once the page has drawn", async () => {
  const asked: string[] = [];
  draw("teamcity:build:1188", undefined, { follow: (id) => (asked.push(id), Promise.resolve({ outcome: "refreshed" })) });
  await settle();
  await waitFor(() => expect(asked, "the run in flight refreshed at its source").toEqual(["teamcity:build:1188"]));
});

// -- A reload before the ticket's sync (#1953) ---------------------------------

// -- the echo's one lifecycle: queued, sent, gone on the refresh's read (#2104) --

// -- Refresh (#2137) -----------------------------------------------------------

// -- what knobas held (ADR-0042) -----------------------------------------------

// -- Mark builds as read (ux18) -----------------------------------------------

// -- a run in flight moves on (the TeamCity run fix, 2026-11-25) ------------------

