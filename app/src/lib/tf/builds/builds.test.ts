/**
 * The Builds list's rules (#848, R-9.1, R-9.4a), over the rows `pipelines`
 * answers: the TeamCity failed-build line, the newest-first order, the rail's
 * twin of the Rust, the folder's tree, and what *Mark all as read* may touch.
 */
import { expect, test } from "vitest";

import type { PipelineRow, RunRow } from "../../ipc/entity";
import { failedBuildLine, newestFirst, RAIL_RUNS, railRuns, readAllOf, testsWords, treeOf } from "./builds";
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
    ...extra,
  };
}

// -- the project tree and pins (#849), *This job* (#850) ----------------------

function at(name: string, path: string[], failing = false, extra: Partial<PipelineRow> = {}): PipelineRow {
  return pipeline(name, [run(failing ? { state: { text: "FAILURE", tone: "err" } } : {})], { path, ...extra });
}

test("a group holding only one subgroup is one row with it, as far as the chain of single children goes", () => {
  const [tree] = treeOf([at("Deep", ["A", "B", "C"]), at("Beside", ["A", "B", "C", "D"])]);
  expect(tree!.folds.map((f) => f.name)).toEqual(["A › B › C"]);
  expect(tree!.folds[0]!.pipelines.map((p) => p.name)).toEqual(["Deep"]);
  expect(tree!.folds[0]!.folds.map((f) => f.name)).toEqual(["D"]);
  // Its place is one segment a group, whatever the chain joined: the folder's address (#2570).
  expect(tree!.folds[0]!.path).toEqual(["teamcity", "A", "B", "C"]);
  expect(tree!.folds[0]!.folds[0]!.path).toEqual(["teamcity", "A", "B", "C", "D"]);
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

test("Mark all as read at a folder whose pipelines are still read can't act, and never marks every pipeline (#2575)", () => {
  expect(readAllOf({ kind: "folder", name: "Payments", pipelines: null }, false, [])).toEqual({
    mark: null,
    said: "Mark all as read: the pipelines in Payments are still being read",
  });
  expect(readAllOf({ kind: "folder", name: "Payments", pipelines: null }, true, []).mark, "a filter changes nothing").toBeNull();
});
