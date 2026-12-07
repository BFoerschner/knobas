/**
 * The run page's rules (#853, R-9.9 to R-9.11), on plain data: the previous run on the branch, the failure's location,
 * and what *Re-run* sends.
 */
import { expect, test } from "vitest";

import type { PipelineSettings, RunRow, SourceView } from "../../ipc/entity";
import { locationIn, previousOnBranch, rerunRequest } from "./run";

function run(no: number, tone: "ok" | "err" | null, branch = "main", extra: Partial<RunRow> = {}): RunRow {
  return {
    entity_id: `teamcity:build:${no}`,
    number: String(no),
    state: tone === null ? null : { text: tone === "err" ? "FAILURE" : "SUCCESS", tone },
    branch,
    started: "2026-10-16T08:00:00Z",
    finished: tone === null ? null : "2026-10-16T08:04:00Z",
    duration_seconds: tone === null ? null : 240,
    updated_at: "2026-10-16T08:04:00Z",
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

const FEATURE = "feature/PAY-231-sepa-retry";

// Newest first, as `pipeline_runs` answers.
const RUNS: RunRow[] = [
  run(1188, null, FEATURE),
  run(1187, "err", FEATURE, { duration_seconds: 252 }),
  run(1186, "ok", "main"),
  run(1185, "err", FEATURE, { duration_seconds: 268 }),
  run(1184, "ok", FEATURE),
];

test("the previous run on the branch is the next older finished one on the same branch", () => {
  expect(previousOnBranch(RUNS, RUNS[1]!)?.number).toBe("1185");
  expect(previousOnBranch(RUNS, RUNS[0]!)?.number).toBe("1187");
  expect(previousOnBranch(RUNS, RUNS[4]!)).toBeNull();
});

test("a location is a path with a directory and a line, never a bare class name", () => {
  expect(locationIn("panicked at tests/sepa_retry.rs:14:5:")).toEqual({ path: "tests/sepa_retry.rs", line: 14 });
  expect(locationIn("at src/main/java/a/B.java:31)")).toEqual({ path: "src/main/java/a/B.java", line: 31 });
  expect(locationIn("at com.example.B(B.java:31)")).toBeNull();
  expect(locationIn(null)).toBeNull();
});

/** The whole view of a run, as TeamCity's adapter answers it. */
const VIEW: SourceView = {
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
            { label: "Outcome", value: "failed", tone: "err" },
            { label: "Triggered by", value: "mara.lindqvist", tone: null },
            { label: "Agent", value: "agent-linux-03", tone: null },
          ],
        },
        {
          type: "entities",
          title: "Configuration",
          rows: [{ entity_id: "teamcity:buildType:A", title: "Payouts / A", meta: null, tone: null, chip: null, url: null }],
        },
        {
          type: "entities",
          title: "Revision",
          rows: [{ entity_id: "gitea:commit:a41f2c", title: "payout-service", meta: "main", tone: null, chip: "a41f2c0b9e11", url: null }],
        },
      ],
    },
    {
      id: "changes",
      title: "Changes",
      count: 2,
      deferred: false,
      blocks: [
        {
          type: "entities",
          title: null,
          rows: [
            { entity_id: null, title: "PAY-231 backoff jitter", meta: "mara · 2026-10-16 09:58 +00:00", tone: null, chip: "a41f2c0b9e11", url: null },
            { entity_id: null, title: "PAY-231: retry", meta: null, tone: null, chip: "7be0e4aa0000", url: null },
          ],
        },
      ],
    },
    {
      id: "artifacts",
      title: "Artifacts",
      count: 5,
      deferred: false,
      blocks: [
        {
          type: "entities",
          title: null,
          rows: ["a", "b", "c", "d", "e"].map((name) => ({ entity_id: null, title: name, meta: "1 KB", tone: null, chip: null, url: `http://ci.example/${name}` })),
        },
      ],
    },
    {
      id: "parameters",
      title: "Parameters",
      count: 3,
      deferred: false,
      blocks: [
        {
          type: "settings",
          title: null,
          entity: "teamcity:build:7",
          write_op: "",
          values: [
            { name: "env", value: "prod-dryrun", inherited: false, secret: false, editable: false, description: null },
            { name: "deploy.token", value: "", inherited: false, secret: true, editable: false, description: null },
            { name: "extra.flag", value: "on", inherited: false, secret: false, editable: false, description: null },
          ],
        },
      ],
    },
  ],
};

const SETTINGS: PipelineSettings = {
  repositories: [{ name: "payout-service", url: null, default_branch: "refs/heads/main", entity_id: "gitea:repo:p" }],
  triggers: [],
  parameters: [
    { name: "env", value: "staging", inherited: false, secret: false, editable: true, description: null },
    { name: "log.level", value: "info", inherited: false, secret: false, editable: true, description: null },
    { name: "deploy.token", value: "", inherited: true, secret: true, editable: true, description: null },
  ],
  parameter_write_op: "set_parameter",
  parameter_specs: [],
  chain: [],
  steps: [],
};

test("Re-run sends the run's branch and every value it ran with that is not a default", () => {
  const request = rerunRequest("teamcity:buildType:A", run(7, "err", FEATURE), SETTINGS, VIEW);
  expect(request.payload).toEqual({
    RunBuild: {
      entity: "teamcity:buildType:A",
      branch: FEATURE,
      parameters: [
        { name: "env", value: "prod-dryrun" },
        { name: "extra.flag", value: "on" },
      ],
      clean_checkout: false,
      first_in_queue: false,
    },
  });
  expect(request.summary).toBe("Re-run of #7, same settings");
  expect(request.preset).toBeNull();
  // The default branch runs as no branch, as the Run… dialog sends it (#852).
  const onMain = rerunRequest("teamcity:buildType:A", run(8, "ok", "main"), SETTINGS, null);
  expect(onMain.payload).toEqual({
    RunBuild: { entity: "teamcity:buildType:A", branch: null, parameters: [], clean_checkout: false, first_in_queue: false },
  });
});
