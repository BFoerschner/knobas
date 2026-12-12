import { describe, expect, it } from "vitest";

import type { CredentialHealth, SourceSummary, SourceSyncStatus, SyncRunRow } from "../ipc/sources";

import { sourceState } from "./settings/settings";
import { sourceReadings } from "./status";

const NOW = new Date("2026-12-12T12:00:00Z");
const FINISHED = "2026-12-12T11:57:00Z";
const DEADLINE = 'the external adapter "orchestra" was stopped at its deadline of 600 s';

/** The `ok` health an earlier good run left, with what that run left out (#2374). */
const leftOut: CredentialHealth = {
  source_id: "orchestra",
  state: "ok",
  checked_at: "2026-12-12T09:00:00Z",
  detail: "1 message left out",
  secret_expires_at: null,
};

function run(id: number, outcome: SyncRunRow["outcome"], error: string | null): SyncRunRow {
  return { id, source_id: "orchestra", trigger: "schedule", started_at: "2026-12-12T10:00:00Z", finished_at: FINISHED, outcome, upserted: 0, deleted: 0, swept: 0, error, cursor_after: null };
}

function status(runId: number, outcome: SourceSyncStatus["last_outcome"]): SourceSyncStatus {
  return { source_id: "orchestra", running: false, run_id: runId, started_at: null, last_finished_at: FINISHED, last_outcome: outcome, next_run_at: null, backoff_until: null, last_changed: false };
}

function source(lastRun: SyncRunRow | null) {
  return { id: "orchestra", display_name: "Orchestra", enabled: true, auth_kind: "token", sync_by_hand: false, role_misses: [], last_run: lastRun } as unknown as SourceSummary;
}

describe("a source whose last run failed (#2929)", () => {
  it("reads as failed on the bar, naming the deadline it was stopped at, not the left-out line of an earlier run", () => {
    const [reading] = sourceReadings([source(run(7, "error", DEADLINE))], [leftOut], [status(7, "error")], NOW);
    expect(reading!.text).toBe("Orchestra failed 3 min ago, stopped at its deadline of 600 s");
    expect(reading!.tone).toBe("warn");
  });

  it("reads the same on the bar as on its Settings row, for a run stopped at a limit and for any other error", () => {
    for (const error of [DEADLINE, 'the external adapter "orchestra" was stopped at its memory cap of 64 MiB', "the adapter answered a malformed page"]) {
      const listed = source(run(7, "error", error));
      const row = sourceState(listed, leftOut, status(7, "error"), NOW);
      const [bar] = sourceReadings([listed], [leftOut], [status(7, "error")], NOW);
      expect(row.text.startsWith("Failed 3 min ago")).toBe(true);
      expect(bar!.text).toBe(`Orchestra ${row.text.charAt(0).toLowerCase()}${row.text.slice(1)}`);
      expect(bar!.tone).toBe(row.tone);
    }
  });

  it("names no limit while the listed run is the one before the run that failed", () => {
    const [bar] = sourceReadings([source(run(6, "error", DEADLINE))], [leftOut], [status(7, "error")], NOW);
    expect(bar!.text).toBe("Orchestra failed 3 min ago");
    expect(sourceState(source(run(6, "error", DEADLINE)), leftOut, status(7, "error"), NOW).text).toBe("Failed 3 min ago");
  });

  it("reads as synced again once a later run goes right, with that run's own left-out line", () => {
    const [bar] = sourceReadings([source(run(8, "ok", null))], [leftOut], [status(8, "ok")], NOW);
    expect(bar!.text).toBe("Orchestra synced 3 min ago, 1 message left out");
  });

  it("gives way to a sign-in failure and to a running sync", () => {
    const rejected: CredentialHealth = { ...leftOut, state: "unauthorized", detail: "401", checked_at: FINISHED };
    const [signIn] = sourceReadings([source(run(7, "error", DEADLINE))], [rejected], [status(7, "error")], NOW);
    expect(signIn!.text).toBe("Orchestra: sign-in failed 3 min ago (401)");
    const [going] = sourceReadings([source(run(7, "error", DEADLINE))], [leftOut], [{ ...status(7, "error"), running: true }], NOW);
    expect(going!.text).toBe("Orchestra syncing…");
  });
});
