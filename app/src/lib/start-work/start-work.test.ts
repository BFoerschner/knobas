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
 */
import { beforeEach, expect, test, vi } from "vitest";

import type { StartWorkStep } from "../ipc/entity";

let peeked: StartWorkStep[] = [];
let retried: () => Promise<StartWorkStep[]> = () => Promise.resolve([]);

vi.mock("../ipc/entity", () => ({
  startWorkFlow: () => Promise.resolve(peeked),
  startWorkRetry: () => retried(),
  startWorkSkip: () => Promise.resolve([]),
  startWorkAmend: () => Promise.resolve([]),
}));

const { createStartWork } = await import("./start-work.svelte");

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
