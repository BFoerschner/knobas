/**
 * The Builds list's rules (#848, R-9.1, R-9.4a), over the rows `pipelines`
 * answers: what a row says and which rows the filter and chips keep.
 */
import { expect, test } from "vitest";

import type { PipelineReason, PipelineRow, RunRow } from "../../ipc/entity";
import {
  failedBuildLine,
  testsWords,
  foldOpen,
  pinnedOf,
  reasonsLine,
  treeOf,
  foldChain,
  isFailing,
  isRunning,
  keptPipelines,
  latestTime,
  pipelineHash,
  runHash,
  runTone,
  sharedPrefix,
  railTime,
  railGlyph,
  listRows,
  repoTreeOf,
  newestFirst,
  recentNewestFirst,
  railOf,
  railRuns,
  relaid,
  RAIL_RUNS,
  asksAttention,
  failedRun,
  unreadRun,
  unreadRunsOf,
  foldSums,
  railCells,
  railTitle,
  readAllOf,
} from "./builds";
import twin from "./rail-twin.json";

function run(extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: "teamcity:build:1",
    number: "1",
    state: { text: "SUCCESS", tone: "ok" },
    branch: "main",
    started: "2026-08-22T10:00:00Z",
    finished: "2026-08-22T10:04:00Z",
    duration_seconds: 240,
    updated_at: "2026-08-22T10:04:00Z",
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

function pipeline(name: string, recent: RunRow[], extra: Partial<PipelineRow> = {}): PipelineRow {
  return {
    entity_id: `teamcity:buildType:${name}`,
    source_id: "teamcity",
    source_name: "TeamCity",
    name,
    group: "Payout",
    path: [],
    pinned: false,
    web_url: null,
    recent,
    unread: [],
    ...extra,
  };
}

const failed = run({ state: { text: "FAILURE", tone: "err" } });
const running = run({ state: { text: "running", tone: "info" }, finished: null, duration_seconds: null });
const queued = run({ state: { text: "queued", tone: "info" }, started: null, finished: null, number: null });

test("a pipeline fails when its latest run failed, not an older one", () => {
  expect(isFailing(pipeline("A", [failed, run()]))).toBe(true);
  expect(isFailing(pipeline("B", [run(), failed]))).toBe(false);
  expect(isFailing(pipeline("C", []))).toBe(false);
});

test("a pipeline is running while one of its runs started and has not finished", () => {
  expect(isRunning(pipeline("A", [running, failed]))).toBe(true);
  expect(isRunning(pipeline("B", [queued, run()]))).toBe(false);
});

test("a run's block tone: finished by its declared tone, in flight as running or queued", () => {
  expect(runTone(failed)).toBe("err");
  expect(runTone(run())).toBe("ok");
  expect(runTone(running)).toBe("run");
  expect(runTone(queued)).toBe("q");
  expect(runTone(run({ state: { text: "UNKNOWN", tone: "muted" } }))).toBe("muted");
  expect(runTone(run({ state: null }))).toBe("muted");
});

test("a rail row's glyph is its latest run's tone, and says it in words", () => {
  expect(railGlyph(pipeline("A", [failed, run()]))).toEqual({ tone: "err", word: "Failed" });
  expect(railGlyph(pipeline("B", [running]))).toEqual({ tone: "run", word: "Running" });
  expect(railGlyph(pipeline("C", [queued]))).toEqual({ tone: "q", word: "Queued" });
  // The run's own state, as its chip says it; a finished run that declares none says only that.
  expect(railGlyph(pipeline("D", [run({ state: { text: "WARNING", tone: "warn" } })]))).toEqual({ tone: "warn", word: "Warning" });
  expect(railGlyph(pipeline("E", [run({ state: { text: "cancelled", tone: "muted" } })]))).toEqual({ tone: "muted", word: "Cancelled" });
  expect(railGlyph(pipeline("G", [run({ state: null })]))).toEqual({ tone: "muted", word: "Finished" });
  expect(railGlyph(pipeline("F", []))).toEqual({ tone: "none", word: "No runs" });
});

test("the latest time reads as prototype-6 writes it: a time today, yesterday and a time, else the date", () => {
  const now = new Date(2026, 7, 22, 14, 32);
  const at = (d: Date) => pipeline("A", [run({ started: d.toISOString(), updated_at: d.toISOString() })]);
  expect(latestTime(at(new Date(2026, 7, 22, 11, 45)), now)).toBe("11:45");
  expect(latestTime(at(new Date(2026, 7, 21, 16, 20)), now)).toBe("yesterday 16:20");
  expect(latestTime(at(new Date(2026, 7, 19, 9, 0)), now)).toBe("Wed 09:00");
  expect(latestTime(pipeline("B", []), now)).toBe("");
  // A queued run has not started: its time is when the source last touched it.
  const waiting = run({ started: null, finished: null, updated_at: new Date(2026, 7, 22, 14, 20).toISOString() });
  expect(latestTime(pipeline("C", [waiting]), now)).toBe("14:20");
});

test("the chips keep the failing or the running ones, and both together keep what is both", () => {
  const list = [
    pipeline("Payout_IntegrationTests", [failed]),
    pipeline("Payout_Build", [running]),
    pipeline("Ledger_Build", [run()], { group: "Ledger" }),
  ];
  const names = (kept: PipelineRow[]) => kept.map((p) => p.name);
  expect(names(keptPipelines(list, []))).toHaveLength(3);
  expect(names(keptPipelines(list, ["Failing"]))).toEqual(["Payout_IntegrationTests"]);
  expect(names(keptPipelines(list, ["Running"]))).toEqual(["Payout_Build"]);
  expect(names(keptPipelines(list, ["Failing", "Running"]))).toEqual([]);
});

test("the address carries the entity id", () => {
  expect(pipelineHash("teamcity:buildType:B")).toBe("#/builds/teamcity%3AbuildType%3AB");
});

test("a run's address carries its pipeline's entity id and its own", () => {
  expect(runHash("teamcity:buildType:A", "teamcity:build:7")).toBe("#/build/teamcity%3AbuildType%3AA/teamcity%3Abuild%3A7");
});

// -- the project tree and pins (#849), *This job* (#850) ----------------------

function at(name: string, path: string[], failing = false, extra: Partial<PipelineRow> = {}): PipelineRow {
  return pipeline(name, [run(failing ? { state: { text: "FAILURE", tone: "err" } } : {})], { path, ...extra });
}

test("the tree is as deep as the source's: a pipeline under its chain of groups, folds by name, own pipelines first", () => {
  const [tree] = treeOf([
    at("Payout_Build", ["Payments", "Payouts"]),
    at("Payout_Deploy_Prod", ["Payments", "Payouts", "Deploy"], true),
    at("Dbt_Test", ["Data"], true),
    at("Ledger_Build", ["Payments", "Ledger"]),
    at("Loose", [], false, { group: null }),
  ]);
  expect(tree!.source).toBe("TeamCity");
  expect(tree!.pipelines.map((p) => p.name)).toEqual(["Loose"]);
  expect(tree!.folds.map((f) => f.name)).toEqual(["Data", "Payments"]);
  const payments = tree!.folds[1]!;
  expect([payments.count, payments.asking]).toEqual([3, 1]);
  expect(payments.pipelines).toEqual([]);
  expect(payments.folds.map((f) => f.name)).toEqual(["Ledger", "Payouts"]);
  const payouts = payments.folds[1]!;
  expect(payouts.pipelines.map((p) => p.name)).toEqual(["Payout_Build"]);
  expect(payouts.folds.map((f) => f.name)).toEqual(["Deploy"]);
  expect(payouts.key).toBe("teamcity/Payments/Payouts");
});

test("a group holding only one subgroup is one row with it, as far as the chain of single children goes", () => {
  const [tree] = treeOf([at("Deep", ["A", "B", "C"]), at("Beside", ["A", "B", "C", "D"])]);
  expect(tree!.folds.map((f) => f.name)).toEqual(["A › B › C"]);
  expect(tree!.folds[0]!.pipelines.map((p) => p.name)).toEqual(["Deep"]);
  expect(tree!.folds[0]!.folds.map((f) => f.name)).toEqual(["D"]);
  // Its place is one segment a group, whatever the chain joined: the folder's address (#2570).
  expect(tree!.folds[0]!.path).toEqual(["teamcity", "A", "B", "C"]);
  expect(tree!.folds[0]!.folds[0]!.path).toEqual(["teamcity", "A", "B", "C", "D"]);
});

test("a pipeline with no declared chain sits under its group; one sources' tree each", () => {
  const trees = treeOf([
    at("Old", [], false, { group: "Payout" }),
    at("Other", ["X"], false, { source_id: "tc2", source_name: "Second" }),
  ]);
  expect(trees.map((t) => t.source)).toEqual(["TeamCity", "Second"]);
  expect(trees[0]!.folds.map((f) => f.name)).toEqual(["Payout"]);
});

test("a fold opens as the reader left it, else when something narrows, it holds a failure or the selection", () => {
  const [tree] = treeOf([at("Fine", ["Calm"]), at("Bad", ["Loud"], true)]);
  const [calm, loud] = [tree!.folds[0]!, tree!.folds[1]!];
  expect(foldOpen(undefined, calm, null, false)).toBe(false);
  expect(foldOpen(undefined, loud, null, false)).toBe(true);
  expect(foldOpen(undefined, calm, "teamcity:buildType:Fine", false)).toBe(true);
  expect(foldOpen(undefined, calm, null, true)).toBe(true);
  expect(foldOpen(false, loud, null, true)).toBe(false);
  expect(foldOpen(true, calm, null, false)).toBe(true);
});

test("pinned pipelines, in the list's order", () => {
  const list = [at("A", [], false, { pinned: true }), at("B", []), at("C", [], false, { pinned: true })];
  expect(pinnedOf(list).map((p) => p.name)).toEqual(["A", "C"]);
});

test("a reason reads in prototype-6's words, each once", () => {
  const reasons: PipelineReason[] = [
    { kind: "branch", branch: "feature/PAY-231-sepa-retry" },
    { kind: "branch", branch: "feature/PAY-231-temp" },
    { kind: "pr_check", pr: "gitea:svc#142" },
    { kind: "linked", step: "jira:PAY-230", origin: { kind: "parent", ticket: "jira:PAY-230" } },
    { kind: "linked", step: "teamcity:buildType:X", origin: { kind: "own" } },
  ];
  expect(reasonsLine(reasons, "PAY-231")).toBe("your branch, PR check, Parent PAY-230, linked to PAY-231");
});

test("the rail's time climbs the one ladder at every width (F-049): the clock today, yesterday, the weekday this past week, else the date", () => {
  const now = new Date(2026, 7, 22, 15, 0);
  const at = (d: Date) => pipeline("A", [run({ started: d.toISOString(), updated_at: d.toISOString() })]);
  expect(latestTime(at(new Date(2026, 7, 22, 11, 45)), now)).toBe("11:45");
  expect(latestTime(at(new Date(2026, 7, 21, 16, 20)), now)).toBe("yesterday 16:20");
  expect(latestTime(at(new Date(2026, 7, 16, 9, 0)), now)).toBe("Sun 09:00");
  expect(latestTime(at(new Date(2026, 7, 15, 9, 0)), now)).toBe("15 Aug");
  expect(latestTime(pipeline("B", []), now)).toBe("");
});

test("a run's tests read one way, and only TeamCity's own failed-build line is read as counts (F-010)", () => {
  expect(testsWords({ failed: 1, passed: 41, ignored: 0 })).toBe("1 failed, 41 passed");
  expect(testsWords({ failed: 0, passed: 41, ignored: 2 })).toBe("41 passed, 2 ignored");
  expect(testsWords({ failed: 0, passed: 0, ignored: 0 })).toBe("0 passed");
  expect(failedBuildLine("Tests failed: 3 (3 new), passed: 212")).toBe("3 failed, 212 passed");
  expect(failedBuildLine("Tests failed: 3")).toBe("3 failed");
  expect(failedBuildLine("Tests failed: 1, passed: 9, ignored: 2")).toBe("1 failed, 9 passed, 2 ignored");
  expect(failedBuildLine("Tests failed: 1, passed: 9, muted: 2"), "a shape it doesn't know stays the source's").toBe("Tests failed: 1, passed: 9, muted: 2");
  expect(failedBuildLine("Compilation error")).toBe("Compilation error");
});

test("runs sort newest first by when they started, a queued one by its queue time, the read's order between equals", () => {
  const a = run({ entity_id: "a", started: "2026-08-22T10:00:00Z", finished: "2026-08-22T11:00:00Z", updated_at: "2026-08-22T11:00:00Z" });
  const b = run({ entity_id: "b", started: "2026-08-22T10:30:00Z", finished: "2026-08-22T10:35:00Z", updated_at: "2026-08-22T10:35:00Z" });
  const q = run({ entity_id: "q", started: null, finished: null, updated_at: "2026-08-22T10:50:00Z" });
  const same = run({ entity_id: "same", started: "2026-08-22T10:30:00Z" });
  const undated = run({ entity_id: "u", started: null, finished: null, updated_at: null });
  expect(newestFirst([undated, a, b, same, q]).map((r) => r.entity_id)).toEqual(["q", "b", "same", "a", "u"]);
});

test("the Builds list's latest run reads the recent runs newest first", () => {
  const older = run({ entity_id: "older", started: "2026-08-22T09:00:00Z", finished: "2026-08-22T12:00:00Z", state: { text: "FAILURE", tone: "err" } });
  const newer = run({ entity_id: "newer", started: "2026-08-22T10:00:00Z", finished: "2026-08-22T10:05:00Z" });
  const row = recentNewestFirst(pipeline("Payout", [older, newer]));
  expect(row.recent.map((r) => r.entity_id)).toEqual(["newer", "older"]);
  expect(isFailing(row)).toBe(false);
  expect(railGlyph(row)).toEqual({ tone: "ok", word: "Passed" });
});

test("the rail's read draws what the strip drew: glyph, time, Failing, Running and the attention, over the same runs (#2571)", () => {
  const at = (h: number, m = 0) => `2026-08-22T${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:00Z`;
  const ran = (id: string, h: number, tone: "ok" | "err" | "warn", extra: Partial<RunRow> = {}) =>
    run({ entity_id: id, started: at(h), finished: at(h, 30), updated_at: at(h, 30), state: { text: tone, tone }, ...extra });
  const now = new Date(at(20));
  const strips: RunRow[][] = [
    [],
    [ran("pass", 9, "ok")],
    // A long failure that finished after a newer pass: the pass is the latest.
    [ran("long", 6, "err", { finished: at(12), updated_at: at(12) }), ran("short", 10, "ok")],
    // A run in flight under a newer pass, and one under a newer failure.
    [ran("fresh", 11, "ok"), run({ entity_id: "stuck", started: at(5), finished: null, updated_at: at(5), state: { text: "running", tone: "info" } })],
    [ran("broke", 11, "err"), run({ entity_id: "slow", started: at(8), finished: null, updated_at: at(8), state: { text: "running", tone: "info" } })],
    // Queued after the rest started, and a warning beneath it.
    [run({ entity_id: "waits", started: null, finished: null, updated_at: at(13), state: { text: "queued", tone: "info" } }), ran("warned", 12, "warn")],
    // Fourteen alternating: twelve are read.
    Array.from({ length: 14 }, (_, i) => ran(`n${i}`, 19 - i, i % 2 === 0 ? "err" : "ok")),
  ];
  for (const [i, recent] of strips.entries()) {
    const full = recentNewestFirst(pipeline(`P${i}`, recent));
    const rail = recentNewestFirst(railOf(pipeline(`P${i}`, recent)));
    for (const read of [null, new Set<string>(), new Set(recent.map((r) => r.entity_id))]) {
      expect([i, asksAttention(rail, read), railTime(rail, now, read)]).toEqual([i, asksAttention(full, read), railTime(full, now, read)]);
    }
    expect([i, railGlyph(rail), latestTime(rail, now), isFailing(rail), isRunning(rail)]).toEqual([i, railGlyph(full), latestTime(full, now), isFailing(full), isRunning(full)]);
    expect(rail.recent.length).toBeLessThanOrEqual(1 + full.recent.filter((r) => r.started !== null && r.finished === null).length);
  }
  // The running one under a newer pass: the latest first, then the one in flight, nothing else of the strip.
  expect(railOf(pipeline("P", strips[3]!)).recent.map((r) => r.entity_id)).toEqual(["fresh", "stuck"]);
  expect(railOf(pipeline("P", strips[6]!)).recent.map((r) => r.entity_id)).toEqual(["n0"]);
});

test("the rail's read names the commits a pipeline's last twelve runs built, each once, newest first (#2571)", () => {
  const built = (id: string, h: number, commit: string | null) =>
    run({ entity_id: id, started: `2026-08-22T${String(h).padStart(2, "0")}:00:00Z`, commit_id: commit });
  const runs = [built("a", 10, "c2"), built("b", 11, "c1"), built("c", 9, "c2"), built("d", 8, null)];
  expect(railRuns(runs).commits).toEqual(["c1", "c2"]);
  // The thirteenth run's commit is past what the read looks at.
  const thirteen = [...Array.from({ length: RAIL_RUNS }, (_, i) => built(`r${i}`, 20 - i, "same")), built("old", 1, "older")];
  expect(railRuns(thirteen).commits).toEqual(["same"]);
  expect(railRuns([])).toEqual({ recent: [], commits: [] });
});

test("the twin holds to the Rust: the shared cases of rail-twin.json (#2571)", () => {
  expect(RAIL_RUNS).toBe(twin.rail_runs);
  for (const c of twin.cases) {
    const runs = c.runs.map((r) => run({ entity_id: r.id, started: r.started, finished: r.finished, updated_at: r.updated, commit_id: r.commit }));
    const laid = railRuns(runs);
    expect(laid.recent.map((r) => r.entity_id), c.name).toEqual(c.recent);
    expect(laid.commits, c.name).toEqual(c.commits);
  }
});

test("a run's refresh lays the rail's runs into the row and keeps its failures for the right-click (#2571)", () => {
  const at = (h: number) => `2026-08-22T${String(h).padStart(2, "0")}:00:00Z`;
  const listed = railOf(
    pipeline("P", [
      run({ entity_id: "newer", started: at(11), finished: at(11), updated_at: at(11) }),
      run({ entity_id: "stuck", started: at(9), finished: null, updated_at: at(9), state: { text: "running", tone: "info" } }),
    ], { unread: ["old-failure"] }),
  );
  // The run in flight failed after the list was read, under a newer pass: no longer the latest, still unread.
  const reread = [
    run({ entity_id: "newer", started: at(11), finished: at(11), updated_at: at(11) }),
    run({ entity_id: "stuck", started: at(9), finished: at(10), updated_at: at(10), state: { text: "FAILURE", tone: "err" } }),
  ];
  const row = relaid(listed, reread);
  expect(row.recent.map((r) => r.entity_id)).toEqual(["newer"]);
  expect(row.unread).toEqual(["stuck", "old-failure"]);
  expect(unreadRunsOf([row], new Set())).toEqual(["stuck", "old-failure"]);
  expect(unreadRunsOf([row], new Set(["stuck"])), "a mark keeps it out").toEqual(["old-failure"]);
  expect(relaid(row, reread).unread, "read again, each once").toEqual(["stuck", "old-failure"]);
});

test("a folder's pipelines share the prefix they all start with, cut at a separator, never a whole name", () => {
  expect(sharedPrefix(["Payout_Build", "Payout_Lint", "Payout_Docker"])).toBe("Payout_");
  expect(sharedPrefix(["Payout_Deploy_Staging", "Payout_Deploy_Prod"])).toBe("Payout_Deploy_");
  expect(sharedPrefix(["web.build", "web.e2e"])).toBe("web.");
  expect(sharedPrefix(["api - build", "api - lint"])).toBe("api - ");
  // No separator after the common letters: nothing is shared.
  expect(sharedPrefix(["BookingApi_Build", "BookingWeb_Build"])).toBe("");
  // A lone pipeline, and one that would be left with nothing, keep their whole names.
  expect(sharedPrefix(["Payout_Build"])).toBe("");
  expect(sharedPrefix(["Payout_", "Payout_Build"])).toBe("");
  expect(sharedPrefix([])).toBe("");
});

test("a rail row shows a time only where it says something: when it failed, when it started running, or that it is queued", () => {
  const now = new Date(2026, 7, 22, 14, 32);
  const t = (h: number, m: number) => new Date(2026, 7, 22, h, m).toISOString();
  const latest = (extra: Partial<RunRow>) => pipeline("A", [run({ started: t(10, 5), finished: t(10, 9), updated_at: t(10, 9), ...extra })]);
  // A failure says when it failed: when the run finished, not when it started.
  expect(railTime(latest({ state: { text: "FAILURE", tone: "err" } }), now)).toEqual({ text: "10:09", tone: "err" });
  expect(railTime(latest({ state: { text: "running", tone: "info" }, finished: null }), now)).toEqual({ text: "10:05", tone: "info" });
  expect(railTime(latest({ state: { text: "queued", tone: "info" }, started: null, finished: null }), now)).toEqual({ text: "queued", tone: null });
  // A pass, a warning, a cancelled run and no run at all leave the row quiet: its title has the time.
  expect(railTime(latest({}), now)).toBeNull();
  expect(railTime(latest({ state: { text: "WARNING", tone: "warn" } }), now)).toBeNull();
  expect(railTime(latest({ state: { text: "cancelled", tone: "muted" } }), now)).toBeNull();
  expect(railTime(pipeline("B", []), now)).toBeNull();
  // Only the latest run counts: an older failure under a newer pass says nothing.
  const recovered = pipeline("C", [run({ started: t(11, 0) }), run({ started: t(10, 0), state: { text: "FAILURE", tone: "err" } })]);
  expect(railTime(recovered, now)).toBeNull();
});

test("a rail row's title says the time the row shows, so the time can give way at 1240 px (#2573)", () => {
  const now = new Date(2026, 7, 22, 14, 32);
  const t = (h: number, m: number) => new Date(2026, 7, 22, h, m).toISOString();
  const latest = (extra: Partial<RunRow>) => pipeline("A", [run({ started: t(10, 5), finished: t(10, 9), updated_at: t(10, 9), ...extra })]);
  // A failure's row says when it failed: so does its title, not when it started.
  expect(railTitle(latest({ state: { text: "FAILURE", tone: "err" } }), now)).toBe("Failed 10:09");
  expect(railTitle(latest({ state: { text: "running", tone: "info" }, finished: null }), now)).toBe("Running 10:05");
  expect(railTitle(latest({ state: { text: "queued", tone: "info" }, started: null, finished: null }), now)).toBe("Queued 10:09");
  // A quiet row's title has its latest run's time, as before.
  expect(railTitle(latest({}), now)).toBe("Passed 10:05");
  expect(railTitle(pipeline("B", []), now)).toBe("No runs");
});

test("a folder's bubbles are the sums of its pipelines' at any depth, and a pipeline with none adds nothing (#2573)", () => {
  const [tree] = treeOf([at("A_Build", ["Payments", "Payouts"]), at("B_Build", ["Payments", "Ledger"]), at("C_Build", ["Payments"]), at("D_Build", ["Data"])]);
  const counts: Record<string, { blue: number; green: number; yellow: number; red: number; grey: number }> = {
    A_Build: { blue: 1, green: 2, yellow: 0, red: 3, grey: 0 },
    B_Build: { blue: 0, green: 5, yellow: 1, red: 0, grey: 2 },
  };
  const none = { blue: 0, green: 0, yellow: 0, red: 0, grey: 0 };
  const sums = foldSums([tree!], (id) => counts[id.replace("teamcity:buildType:", "")] ?? none);
  const [data, payments] = tree!.folds;
  expect(sums.get(payments!.key)).toEqual({ blue: 1, green: 7, yellow: 1, red: 3, grey: 2 });
  expect(payments!.folds.map((f) => sums.get(f.key))).toEqual([counts["B_Build"], counts["A_Build"]]);
  expect(sums.get(data!.key)).toEqual(none);
});

test("the rail's cells stand in the top bar's order, one place per state, a zero saying nothing and a count past 99 saying 99 (#2573)", () => {
  expect(railCells({ blue: 4, green: 0, yellow: 120, red: 1, grey: 0 })).toEqual([
    { bubble: "red", n: 1, text: "1" },
    { bubble: "yellow", n: 120, text: "99" },
    { bubble: "green", n: 0, text: "" },
    { bubble: "grey", n: 0, text: "" },
    { bubble: "blue", n: 4, text: "4" },
  ]);
  expect(railCells(null).map((cell) => cell.text)).toEqual(["", "", "", "", ""]);
});

test("a rail row carries the prefix its folder's own pipelines share; a pinned row and a lone one carry none", () => {
  const list = [
    at("Payout_Build", ["Payments", "Payouts"], false, { pinned: true }),
    at("Payout_Lint", ["Payments", "Payouts"]),
    at("Payout_Deploy_Prod", ["Payments", "Payouts", "Deploy"]),
    at("Ledger_Build", ["Payments"]),
  ];
  const rows = listRows(pinnedOf(list), treeOf(list), "all", () => true);
  const pre = rows.flatMap((row) => (row.kind === "pipeline" ? [[row.key, row.pre]] : []));
  expect(pre).toEqual([
    ["pin:teamcity:buildType:Payout_Build", ""],
    ["tree:teamcity:buildType:Ledger_Build", ""],
    ["tree:teamcity:buildType:Payout_Build", "Payout_"],
    ["tree:teamcity:buildType:Payout_Lint", "Payout_"],
    ["tree:teamcity:buildType:Payout_Deploy_Prod", ""],
  ]);
});

test("by repository: a fold for each repository a pipeline's runs built, by name, then the pipelines that built none", () => {
  const list = [at("Payout_Build", ["Payments"]), at("Shared_Lint", ["Tools"], true), at("Nightly", ["Data"])];
  const repos: Record<string, { id: string; title: string }[]> = {
    Payout_Build: [{ id: "git:payout", title: "tidewater/payout-service" }],
    Shared_Lint: [
      { id: "git:payout", title: "tidewater/payout-service" },
      { id: "git:ledger", title: "tidewater/ledger-api" },
    ],
  };
  const [tree] = repoTreeOf(list, (p) => repos[p.name] ?? []);
  expect(tree!.folds.map((f) => [f.name, f.pipelines.map((p) => p.name), f.asking])).toEqual([
    ["tidewater/ledger-api", ["Shared_Lint"], 1],
    ["tidewater/payout-service", ["Payout_Build", "Shared_Lint"], 1],
    ["No repository", ["Nightly"], 0],
  ]);
  // A repository's place is its entity id; *No repository* has none (#2570).
  expect(tree!.folds.map((f) => f.path)).toEqual([["~repo", "git:ledger"], ["~repo", "git:payout"], ["~repo"]]);
  // A pipeline in two folds is two rows, each with a key of its own.
  const rows = listRows([], [tree!], "all", () => true);
  const keys = rows.filter((r) => r.kind === "pipeline").map((r) => r.key);
  expect(new Set(keys).size).toBe(keys.length);
});

test("in a fold two sources share, the rows of the fewer say their source", () => {
  const list = [
    at("CI", ["Repo"], false, { source_id: "gha", source_name: "GitHub Actions" }),
    at("E2E", ["Repo"], false, { source_id: "gha", source_name: "GitHub Actions" }),
    at("Web_Build", ["Repo"]),
  ];
  const rows = listRows([], treeOf(list).concat(), "all", () => true);
  const tags = rows.flatMap((r) => (r.kind === "pipeline" ? [[r.pipeline.name, r.tag]] : []));
  // By project each source is its own tree, so no fold is shared and no row says its source.
  expect(tags).toEqual([["CI", null], ["E2E", null], ["Web_Build", null]]);
  const [repo] = repoTreeOf(list, () => [{ id: "git:web", title: "tidewater/web" }]);
  const mixed = listRows([], [repo!], "all", () => true).flatMap((r) => (r.kind === "pipeline" ? [[r.pipeline.name, r.tag]] : []));
  expect(mixed).toEqual([["CI", null], ["E2E", null], ["Web_Build", "TeamCity"]]);
});

// -- Mark builds as read (ux18) -----------------------------------------------

test("only a finished failed run can be unread, and a mark reads it; before the marks are read every failure asks", () => {
  const red = run({ entity_id: "teamcity:build:7", state: { text: "FAILURE", tone: "err" } });
  const failingStill = run({ entity_id: "teamcity:build:8", state: { text: "FAILURE", tone: "err" }, finished: null });
  expect(failedRun(red)).toBe(true);
  expect(failedRun(run())).toBe(false);
  expect(failedRun(failingStill)).toBe(false);
  expect(unreadRun(red, new Set())).toBe(true);
  expect(unreadRun(red, new Set(["teamcity:build:7"]))).toBe(false);
  expect(unreadRun(red, null)).toBe(true);
  expect(unreadRun(run(), new Set())).toBe(false);
  expect(unreadRun(failingStill, null)).toBe(false);
});

test("a pipeline asks while its latest failure is unread; reading an older failure does not quiet it, a new one asks again", () => {
  const newest = run({ entity_id: "teamcity:build:2", state: { text: "FAILURE", tone: "err" } });
  const older = run({ entity_id: "teamcity:build:1", state: { text: "FAILURE", tone: "err" } });
  const p = pipeline("A", [newest, older]);
  expect(asksAttention(p, new Set())).toBe(true);
  expect(asksAttention(p, new Set(["teamcity:build:1"]))).toBe(true);
  expect(asksAttention(p, new Set(["teamcity:build:2"]))).toBe(false);
  expect(isFailing(p)).toBe(true);
  const again = pipeline("A", [run({ entity_id: "teamcity:build:3", state: { text: "FAILURE", tone: "err" } }), newest, older]);
  expect(asksAttention(again, new Set(["teamcity:build:2"]))).toBe(true);
  expect(asksAttention(pipeline("B", [run()]), new Set())).toBe(false);
});

test("a read failure keeps its time in the second ink, an unread one in err", () => {
  const now = new Date(2026, 7, 22, 14, 32);
  const t = (h: number, m: number) => new Date(2026, 7, 22, h, m).toISOString();
  const p = pipeline("A", [run({ entity_id: "teamcity:build:9", started: t(10, 5), finished: t(10, 9), updated_at: t(10, 9), state: { text: "FAILURE", tone: "err" } })]);
  expect(railTime(p, now, new Set())).toEqual({ text: "10:09", tone: "err" });
  expect(railTime(p, now, new Set(["teamcity:build:9"]))).toEqual({ text: "10:09", tone: null });
});

test("a fold opens by itself only for a failing pipeline that asks", () => {
  const red = (name: string, id: string) => pipeline(name, [run({ entity_id: id, state: { text: "FAILURE", tone: "err" } })], { path: ["Loud"] });
  const [tree] = treeOf([red("A", "teamcity:build:1"), red("B", "teamcity:build:2")], new Set(["teamcity:build:1"]));
  const loud = tree!.folds[0]!;
  expect(loud.count).toBe(2);
  expect(loud.asking).toBe(1);
  expect(foldOpen(undefined, loud, null, false)).toBe(true);
  const [quiet] = treeOf([red("A", "teamcity:build:1"), red("B", "teamcity:build:2")], new Set(["teamcity:build:1", "teamcity:build:2"]));
  expect(quiet!.folds[0]!.count).toBe(2);
  expect(quiet!.folds[0]!.asking).toBe(0);
  expect(foldOpen(undefined, quiet!.folds[0]!, null, false)).toBe(false);
  const [byRepo] = repoTreeOf([red("A", "teamcity:build:1")], () => [], new Set(["teamcity:build:1"]));
  expect(byRepo!.folds[0]!.asking).toBe(0);
});



test("the folds from a tree's root down to a folder's place, or none where no fold stands there (#2572)", () => {
  const trees = treeOf([at("Payout_Build", ["Payments", "Payouts"]), at("Deploy", ["Payments", "Payouts", "Deploy"]), at("Ledger", ["Payments", "Ledger"]), at("Deep", ["A", "B", "C"])]);
  expect(foldChain(trees, ["teamcity", "Payments", "Payouts", "Deploy"])?.map((f) => f.key)).toEqual([
    "teamcity/Payments",
    "teamcity/Payments/Payouts",
    "teamcity/Payments/Payouts/Deploy",
  ]);
  expect(foldChain(trees, ["teamcity", "A", "B", "C"])?.map((f) => f.name), "a joined chain is one fold").toEqual(["A › B › C"]);
  expect(foldChain(trees, ["teamcity", "A", "B"]), "inside a joined chain no fold stands").toBeNull();
  expect(foldChain(trees, ["teamcity", "Nowhere"])).toBeNull();
  expect(foldChain([], ["teamcity", "Payments"])).toBeNull();
});

// -- one *Mark all as read* (#2575) -------------------------------------------------------------------------------

test("Mark all as read at All pipelines marks everything and names no pipeline: it needs no list; the red and blue listed draw at once (#2575)", () => {
  const listed = [
    { id: "r:1", bubble: "red" as const },
    { id: "r:2", bubble: "green" as const },
    { id: "r:3", bubble: "blue" as const },
  ];
  expect(readAllOf({ kind: "all" }, false, listed)).toEqual({
    mark: { everything: true, pipelines: [], runs: ["r:1", "r:3"] },
    said: "Mark all as read: every unread run of every pipeline",
  });
});

test("Mark all as read at a folder marks its pipelines, its red and blue drawn at once; the green moves by the instant (#2575)", () => {
  const listed = [
    { id: "r:fail", bubble: "red" as const },
    { id: "r:pass", bubble: "green" as const },
    { id: "r:run", bubble: "blue" as const },
    { id: "r:read", bubble: null },
  ];
  expect(readAllOf({ kind: "folder", name: "Payments", pipelines: ["p:a", "p:b"] }, false, listed)).toEqual({
    mark: { everything: false, pipelines: ["p:a", "p:b"], runs: ["r:fail", "r:run"] },
    said: "Mark all as read: every unread run of the pipelines in Payments",
  });
});

test("Mark all as read at a pipeline marks that pipeline (#2575)", () => {
  expect(readAllOf({ kind: "pipeline", id: "p:a" }, false, [{ id: "r:fail", bubble: "red" }])).toEqual({
    mark: { everything: false, pipelines: ["p:a"], runs: ["r:fail"] },
    said: "Mark all as read: every unread run of this pipeline",
  });
});

test("Mark all as read with a filter on marks the runs listed in a bubble, whatever the scope, and its tip counts them (#2575)", () => {
  const listed = [
    { id: "r:fail", bubble: "red" as const },
    { id: "r:pass", bubble: "green" as const },
    { id: "r:read", bubble: null },
  ];
  const narrowed = { everything: false, pipelines: [], runs: ["r:fail", "r:pass"] };
  for (const scope of [{ kind: "all" }, { kind: "folder", name: "Payments", pipelines: ["p:a"] }, { kind: "pipeline", id: "p:a" }] as const) {
    expect(readAllOf(scope, true, listed)).toEqual({ mark: narrowed, said: "Mark all as read: the 2 unread runs listed" });
  }
  expect(readAllOf({ kind: "all" }, true, [listed[0]!]).said).toBe("Mark all as read: the 1 unread run listed");
});

test("Mark all as read at a folder whose pipelines are still read can't act, and never marks every pipeline (#2575)", () => {
  expect(readAllOf({ kind: "folder", name: "Payments", pipelines: null }, false, [])).toEqual({
    mark: null,
    said: "Mark all as read: the pipelines in Payments are still being read",
  });
  expect(readAllOf({ kind: "folder", name: "Payments", pipelines: null }, true, []).mark, "a filter changes nothing").toBeNull();
});
