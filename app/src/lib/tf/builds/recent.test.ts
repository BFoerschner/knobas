/**
 * Builds' *Recent* rules (2026-11-25): its order, what a read again of its head keeps, the run laid in once read again,
 * and the folder's pipelines.
 */
import { expect, test } from "vitest";

import type { RecentRun, RunRow } from "../../ipc/entity";
import { folderPipelines, recentOrder, withHead, withRun } from "./recent";

function run(id: string, started: string | null, extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: id,
    number: id.split(":").at(-1) ?? null,
    state: { text: "SUCCESS", tone: "ok" },
    branch: "main",
    started,
    finished: started,
    duration_seconds: 60,
    updated_at: "2026-08-22T00:00:00Z",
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

const at = (id: string, hour: number, pipeline = "tc:buildType:Lint"): RecentRun => ({
  pipeline_id: pipeline,
  run: run(`tc:build:${id}`, `2026-08-22T${String(hour).padStart(2, "0")}:00:00Z`),
});

const ids = (runs: readonly RecentRun[]) => runs.map((one) => one.run.entity_id.split(":").at(-1));

test("newest first by when a run started, a queued one by when it was queued, the greater id on a tie", () => {
  const long = run("tc:build:1", "2026-08-22T08:00:00Z", { finished: "2026-08-22T12:00:00Z", updated_at: "2026-08-22T12:00:00Z" });
  const short = run("tc:build:2", "2026-08-22T09:00:00Z");
  const queued = run("tc:build:3", null, { finished: null, updated_at: "2026-08-22T10:00:00Z" });
  const twin = run("tc:build:4", "2026-08-22T09:00:00Z");
  expect([long, short, queued, twin].sort(recentOrder).map((one) => one.entity_id)).toEqual(["tc:build:3", "tc:build:4", "tc:build:2", "tc:build:1"]);
  expect(recentOrder(short, short)).toBe(0);
});

test("a head read again keeps the older runs it held, and drops what left inside its span", () => {
  const held = [at("9", 9), at("8", 8), at("7", 7), at("6", 6), at("5", 5)];
  // The head of two: a new run at 10, 9 as it was; 8 is no longer in it, but past its span it stays held.
  const head = [at("10", 10), at("9", 9)];
  expect(ids(withHead(held, head, false))).toEqual(["10", "9", "8", "7", "6", "5"]);
  // 9 left within the head's span: it goes.
  expect(ids(withHead(held, [at("10", 10), at("8", 8)], false))).toEqual(["10", "8", "7", "6", "5"]);
  // A whole answer holds alone.
  expect(ids(withHead(held, head, true))).toEqual(["10", "9"]);
  expect(withHead(held, [], false)).toEqual([]);
});

test("a run read again at its source is laid in where it is held", () => {
  const moved = run("tc:build:8", "2026-08-22T08:00:00Z", { state: { text: "FAILURE", tone: "err" } });
  const after = withRun([at("9", 9), at("8", 8)], moved);
  expect(after[1]!.run.state?.tone).toBe("err");
  expect(after[0]!.run.state?.tone).toBe("ok");
});

test("a folder lists every pipeline under it, by project from its source's groups, by repository from what its runs built", () => {
  const at = (id: string, source: string, path: string[]) => ({ entity_id: id, source_id: source, path, group: path.at(-1) ?? null });
  const list = [
    at("tc:a", "tc", ["Payments", "Payout"]),
    at("tc:b", "tc", ["Payments", "Payout", "Deploy"]),
    at("tc:c", "tc", ["Payments", "Payroll"]),
    at("tc:d", "tc", []),
    at("other:e", "other", ["Payments", "Payout"]),
  ];
  const repos = (p: { entity_id: string }) => (p.entity_id === "tc:a" ? [{ id: "git:pay" }] : p.entity_id === "tc:c" ? [{ id: "git:pay" }, { id: "git:roll" }] : []);
  expect(folderPipelines(list, ["tc", "Payments", "Payout"], repos)).toEqual(["tc:a", "tc:b"]);
  expect(folderPipelines(list, ["tc", "Payments"], repos)).toEqual(["tc:a", "tc:b", "tc:c"]);
  expect(folderPipelines(list, ["tc", "Pay"], repos), "a group, not a prefix of its name").toEqual([]);
  expect(folderPipelines(list, ["~repo", "git:pay"], repos)).toEqual(["tc:a", "tc:c"]);
  expect(folderPipelines(list, ["~repo"], repos), "No repository").toEqual(["tc:b", "tc:d", "other:e"]);
});
