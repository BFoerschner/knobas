/** Where a ticket can go, kept by the window (ticket-edit decisions, section 5). */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { WriteAsk } from "../../ipc/entity";
import { credentialSaved } from "../../shell/credential-saved.svelte";
import { sourceRoles } from "../roles.svelte";
import { askReach, forgetReach, moveRefusal, reachOf, setReachClock, type ReachKey } from "./reach.svelte";
import { waitFor } from "../../shell/test-wait";

const ticket = (key: string, over: Partial<ReachKey> = {}): ReachKey => ({
  entity_id: `jira:${key}`,
  source_id: "jira",
  key,
  status: "To Do",
  issue_type: "Story",
  updated_at: "2026-11-20T10:00:00Z",
  ...over,
});

/** A port that answers from `workflow` by status, and records each ask. */
function port(workflow: Record<string, string[]> = { "To Do": ["In Progress"], Done: ["In Progress"] }) {
  const asked: { entity: string; behind: boolean }[] = [];
  const read = (entity: string, behind: boolean) => {
    asked.push({ entity, behind });
    const status = entity.endsWith("-9") ? "Done" : "To Do";
    return Promise.resolve(workflow[status] ?? []);
  };
  return { asked, read };
}

let clock = 1_000_000;
beforeEach(() => {
  forgetReach();
  setReachClock(() => clock);
  sourceRoles.take([
    { id: "jira", display_name: "Tidewater Jira", roles: [], role_misses: [], write_ops: ["transition"] },
  ]);
});
afterEach(() => sourceRoles.forget());

test("a like answer is served for a sibling, and replaced by the sibling's own", async () => {
  const { read } = port({ "To Do": ["In Progress"] });
  await askReach(ticket("PAY-1"), "press", read);
  expect(reachOf(ticket("PAY-2"))).toEqual({ statuses: ["In Progress"], standing: "like" });
  // The like key holds the status: a Done sibling is not served a To Do answer.
  expect(reachOf(ticket("PAY-9", { status: "Done" }))).toBeNull();
  // Nor one of another project.
  expect(reachOf(ticket("OPS-2"))).toBeNull();
  await askReach(ticket("PAY-2"), "press", () => Promise.resolve(["In Review", "In Progress"]));
  expect(reachOf(ticket("PAY-2"))).toEqual({ statuses: ["In Review", "In Progress"], standing: "exact" });
});

test("a saved credential asks a ticket's move grant again on its next ask (#2712)", async () => {
  let reason: string | null = "This Jira user cannot transition PAY-1";
  const grantsRead = vi.fn(async (asks: WriteAsk[]) => (reason === null ? [] : asks.map((ask) => ({ ...ask, reason: reason! }))));
  const { read } = port();
  await askReach(ticket("PAY-1"), "press", read, grantsRead);
  await waitFor(() => expect(moveRefusal("jira:PAY-1")).toBe(reason));
  await askReach(ticket("PAY-1"), "press", read, grantsRead);
  expect(grantsRead, "once a session while the credential stands").toHaveBeenCalledTimes(1);

  reason = null;
  credentialSaved();
  await askReach(ticket("PAY-1"), "press", read, grantsRead);
  expect(grantsRead).toHaveBeenCalledTimes(2);
  await waitFor(() => expect(moveRefusal("jira:PAY-1")).toBeNull());
});

test("a grant asked before a credential was saved and answered after the new one lands nothing (#2712)", async () => {
  const pending: ((answer: { entity: string; op: string; reason: string }[]) => void)[] = [];
  const grantsRead = vi.fn(() => new Promise<{ entity: string; op: string; reason: string }[]>((done) => pending.push(done)));
  const { read } = port();
  await askReach(ticket("PAY-1"), "press", read, grantsRead);
  credentialSaved();
  await askReach(ticket("PAY-1"), "press", read, grantsRead);
  expect(grantsRead).toHaveBeenCalledTimes(2);
  pending[1]!([]);
  await waitFor(() => expect(moveRefusal("jira:PAY-1")).toBeNull());
  pending[0]!([{ entity: "jira:PAY-1", op: "transition", reason: "No account" }]);
  await Promise.resolve();
  await Promise.resolve();
  expect(moveRefusal("jira:PAY-1"), "the old credential's late answer").toBeNull();
});
