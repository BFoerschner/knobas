/**
 * The flow store's polling (issue #44, story 11). Since #779 the run answers
 * at once, the steps run behind it, and the store follows the flow while it
 * moves.
 *
 * `startWorkRun` answers only when the whole sequence stops, but the rows move
 * underneath it — a step is marked `running` while its dispatch is out — and
 * the store re-reading the flow on an interval is the only way the stepper can
 * draw that. The two properties worth having: the peek's answer is drawn while
 * the run is out, and the run's own answer wins the moment it lands.
 *
 * The store reads on its own clock; a test waits for what it draws, never for
 * a time, and each wait fails within `PATIENCE` naming what never came.
 */
import { beforeEach, expect, test, vi } from "vitest";

import type { StartWorkStep } from "../ipc/entity";

let peeked: StartWorkStep[] = [];
let releaseRun: (steps: StartWorkStep[]) => void = () => {};
let retried: () => Promise<StartWorkStep[]> = () => Promise.resolve([]);

vi.mock("../ipc/entity", () => ({
  startWorkFlow: () => Promise.resolve(peeked),
  startWorkRun: () =>
    new Promise<StartWorkStep[]>((resolve) => {
      releaseRun = resolve;
    }),
  startWorkRetry: () => retried(),
  startWorkSkip: () => Promise.resolve([]),
  startWorkAmend: () => Promise.resolve([]),
}));

const { createStartWork } = await import("./start-work.svelte");

/** A hang guard: generous, and the wait names what never came. */
const PATIENCE = { timeout: 10_000, interval: 20 };

function one(id: number, outcome: StartWorkStep["outcome"]): StartWorkStep {
  return {
    id,
    ticket_id: "jira:PAY-231",
    step: "create_branch",
    position: 0,
    outcome,
    payload: { CreateBranch: { entity: "gitea:r", name: "b", from_ref: "main" } },
    write_id: null,
    detail: null,
    updated_at: "2026-08-29T09:00:00Z",
  };
}

beforeEach(() => {
  peeked = [];
  retried = () => Promise.resolve([]);
});

test("run answers at once, and the flow is re-read while it moves, each step drawn as it lands", async () => {
  const sw = createStartWork("jira:PAY-231");
  const outcomes = () => sw.steps.map((step) => step.outcome);
  const steps = [one(1, "pending"), { ...one(2, "pending"), position: 1 }];
  const running = sw.run();
  // The command answers while the first send is still held: the store does not wait for it.
  releaseRun(steps);
  await running;
  expect(sw.busy).toBe(false);
  expect(sw.following).toBe(true);

  peeked = [one(1, "running"), { ...one(2, "pending"), position: 1 }];
  await vi.waitFor(() => expect(outcomes(), "the first step drawn running").toEqual(["running", "pending"]), PATIENCE);

  // Between two steps: the first landed, the second is not started yet. Still moving.
  peeked = [one(1, "succeeded"), { ...one(2, "pending"), position: 1 }];
  await vi.waitFor(() => expect(outcomes(), "the first step drawn landed").toEqual(["succeeded", "pending"]), PATIENCE);
  expect(sw.following).toBe(true);

  // Both landed: the read that finds the flow done ends the following.
  peeked = [one(1, "succeeded"), { ...one(2, "succeeded"), position: 1 }];
  await vi.waitFor(() => expect(sw.following, "the following ends with the flow").toBe(false), PATIENCE);
  expect(outcomes()).toEqual(["succeeded", "succeeded"]);
});

test("a flow that stops on a failed or queued step is no longer followed", async () => {
  for (const stop of ["failed", "queued"] as const) {
    const sw = createStartWork("jira:PAY-231");
    const running = sw.run();
    releaseRun([one(1, "pending")]);
    await running;
    expect(sw.following).toBe(true);
    peeked = [one(1, stop)];
    await vi.waitFor(() => expect(sw.following, `a ${stop} step ends the following`).toBe(false), PATIENCE);
    expect(sw.steps.map((step) => step.outcome)).toEqual([stop]);
  }
});

test("a refusal of a step that moved on re-reads the flow, so the stale row is redrawn with the refusal (#1707)", async () => {
  const sw = createStartWork("jira:PAY-231");
  peeked = [one(1, "failed")];
  await sw.load(null);
  // The step landed underneath the stepper, which still draws it failed.
  peeked = [one(1, "succeeded")];
  retried = () =>
    Promise.reject({ code: "conflict", message: "the create_branch step is succeeded now, so it cannot be retried", source_id: null });
  await sw.retry(1);
  expect(sw.error).toBe("the create_branch step is succeeded now, so it cannot be retried");
  expect(sw.steps.map((step) => step.outcome)).toEqual(["succeeded"]);
  expect(sw.following).toBe(false);
});
