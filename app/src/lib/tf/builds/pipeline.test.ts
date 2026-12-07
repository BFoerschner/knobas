/**
 * The pipeline page's rules (#851) on plain data: the run history's
 * arithmetic, the day groups, and the queue of runs started here.
 */
import { expect, test } from "vitest";

import type { RunRow } from "../../ipc/entity";
import { byDay, echoRun, historyFacts, QUEUED_RUN, runLanded } from "./pipeline";
import { forgetEchoes, echoesOn, type Echo } from "../queued.svelte";

function run(no: number, tone: "ok" | "err" | "info", extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: `teamcity:build:${no}`,
    number: String(no),
    state: { text: tone === "err" ? "FAILURE" : tone === "ok" ? "SUCCESS" : "running", tone },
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

const running = (no: number) => run(no, "info", { finished: null, duration_seconds: null });
const queued = (no: number) => run(no, "info", { number: null, started: null, finished: null, duration_seconds: null });

test("Passed counts the finished runs that passed, Usual duration is their median, Last passing the newest that passed", () => {
  const facts = historyFacts([
    running(1190),
    run(1189, "err", { duration_seconds: 300 }),
    run(1188, "ok", { duration_seconds: 100 }),
    run(1187, "ok", { duration_seconds: 200 }),
    queued(1186),
  ]);
  expect(facts.passed).toBe(2);
  expect(facts.finished).toBe(3);
  expect(facts.usual).toBe(200);
  expect(facts.lastPassing?.number).toBe("1188");
  expect(historyFacts([run(1, "err")]).lastPassing).toBeNull();
  expect(historyFacts([]).usual).toBeNull();
});

test("runs group by the local day they started, Today and Yesterday by name", () => {
  const now = new Date(2026, 7, 22, 14, 0);
  const at = (d: number, h: number) => new Date(2026, 7, d, h, 0).toISOString();
  const groups = byDay(
    [
      queued(1191),
      run(1190, "ok", { started: at(22, 11) }),
      run(1189, "ok", { started: at(21, 18) }),
      run(1188, "ok", { started: at(21, 9) }),
      run(1187, "ok", { started: at(19, 9) }),
    ],
    now,
  );
  expect(groups.map((g) => [g.label, g.runs.map((r) => r.entity_id.split(":").at(-1))])).toEqual([
    ["Today", ["1191", "1190"]],
    ["Yesterday", ["1189", "1188"]],
    ["Wed 19 Aug", ["1187"]],
  ]);
});

// -- runs queued this session (#1449) -------------------------------------------

const mark = (write: number, branch: string, base: string | null): Echo => ({ write, kind: "run", text: branch, base, state: "queued", surface: null, source: null });

test("a read holds a queued run once a run newer than the newest held then, started by a person, is on its branch", () => {
  const held = [run(10, "ok"), run(9, "ok")];
  const queued = mark(4, "feature/x", "teamcity:build:10");
  // Nothing newer: still queued.
  expect(runLanded(held)(queued)).toBe(false);
  // A newer run a change started, or one on another branch, is not it.
  expect(runLanded([run(11, "ok", { branch: "feature/x", trigger: "change" }), ...held])(queued)).toBe(false);
  expect(runLanded([run(11, "ok", { branch: "main", trigger: "person" }), ...held])(queued)).toBe(false);
  // A newer run on its branch, by a person or saying nothing of how: it.
  expect(runLanded([run(11, "info", { branch: "refs/heads/feature/x", trigger: "person" }), ...held])(queued)).toBe(true);
  expect(runLanded([run(11, "info", { branch: "feature/x" }), ...held])(queued)).toBe(true);
  // Queued on the default branch, whose name the page may not know: a newer run on any branch.
  expect(runLanded([run(11, "info", { branch: "release" }), ...held])(mark(4, "", "teamcity:build:10"))).toBe(true);
  // Queued on an empty pipeline: every run read is newer.
  expect(runLanded(held)(mark(4, "main", null))).toBe(true);
});

test("each newer run holds one queued run, the oldest first", () => {
  const first = mark(4, "main", "teamcity:build:10");
  const second = mark(5, "main", "teamcity:build:10");
  const landed = runLanded([run(11, "info"), run(10, "ok")]);
  expect([first, second].filter(landed)).toEqual([first]);
});

test("a run queued before the page's read arrives is based on the pipeline's own recent runs", () => {
  const follower = { follow: () => () => {} };
  const pipeline = { entity_id: "teamcity:buildType:X", name: "X", source_id: "teamcity", recent: [run(7, "ok"), run(6, "ok")] };
  echoRun(pipeline, { id: 3 }, null, null, follower);
  echoRun(pipeline, { id: 4 }, "feature/x", [run(8, "ok")], follower);
  expect(echoesOn("teamcity:buildType:X", QUEUED_RUN)).toMatchObject([
    { write: 3, kind: QUEUED_RUN, text: "", base: "teamcity:build:7", state: "queued" },
    { write: 4, kind: QUEUED_RUN, text: "feature/x", base: "teamcity:build:8", state: "queued" },
  ]);
  forgetEchoes();
});
