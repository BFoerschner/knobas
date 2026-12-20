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

  it("names the memory cap it was stopped at", () => {
    const [bar] = sourceReadings([source(run(7, "error", 'the external adapter "orchestra" was stopped at its memory cap of 64 MiB'))], [leftOut], [status(7, "error")], NOW);
    expect(bar!.text).toBe("Orchestra failed 3 min ago, stopped at its memory cap of 64 MiB");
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

  it("gives way to a hold, a sign-in failure, a running sync and an unreachable server", () => {
    const held: CredentialHealth = { ...leftOut, hold: { kind: "message", plural: "messages", tombstones: 90, live: 100, accepted: false } };
    const [hold] = sourceReadings([source(run(7, "error", DEADLINE))], [held], [status(7, "error")], NOW);
    expect(hold!.text).toBe("Orchestra: sync held, would remove 90 of 100 messages");
    const others = [{ kind: "run", plural: "runs", tombstones: 12, live: 15 }];
    const two: CredentialHealth = { ...held, hold: { ...held.hold!, others } };
    const [both] = sourceReadings([source(run(7, "error", DEADLINE))], [two], [status(7, "error")], NOW);
    expect(both!.text).toBe("Orchestra: sync held, would remove 90 of 100 messages and 12 of 15 runs");
    const agreed: CredentialHealth = { ...held, hold: { ...two.hold!, accepted: true } };
    const [accepted] = sourceReadings([source(run(7, "error", DEADLINE))], [agreed], [status(7, "error")], NOW);
    expect(accepted!.text).toBe("Orchestra: removal of 90 messages and 12 runs accepted");
    const away: CredentialHealth = { ...leftOut, state: "unreachable", detail: "connection refused" };
    const [unreachable] = sourceReadings([source(run(7, "error", DEADLINE))], [away], [status(7, "error")], NOW);
    expect(unreachable!.text).toBe("Orchestra unreachable, synced 3 min ago");
    const rejected: CredentialHealth = { ...leftOut, state: "unauthorized", detail: "401", checked_at: FINISHED };
    const [signIn] = sourceReadings([source(run(7, "error", DEADLINE))], [rejected], [status(7, "error")], NOW);
    expect(signIn!.text).toBe("Orchestra: sign-in failed 3 min ago (401)");
    const [going] = sourceReadings([source(run(7, "error", DEADLINE))], [leftOut], [{ ...status(7, "error"), running: true }], NOW);
    expect(going!.text).toBe("Orchestra syncing…");
  });

  it("leaves *synced* to the next source's reading, so that one does not read as failed too", () => {
    const other = (id: string) => ({ ...source(run(3, "ok", null)), id, display_name: id }) as SourceSummary;
    const synced = (id: string) => ({ ...status(3, "ok"), source_id: id });
    const readings = sourceReadings([source(run(7, "error", DEADLINE)), other("Wiki"), other("Docs")], [leftOut], [status(7, "error"), synced("Wiki"), synced("Docs")], NOW);
    expect(readings.map((reading) => reading.text)).toEqual(["Orchestra failed 3 min ago, stopped at its deadline of 600 s", "Wiki synced 3 min ago", "Docs 3 min ago"]);
  });
});

describe("an adapter's own words on a source's row and the bar (#2985)", () => {
  /** Ten long entries and *and 280 more*: 5,000 characters, as orchestra's line on rc9 ran to. */
  const LONG = `could not read ${Array.from({ length: 10 }, (_, i) => `queue/${i}/${"x".repeat(470)}`).join(", ")} and 280 more`.slice(0, 5000);
  const long: CredentialHealth = { ...leftOut, detail: LONG };

  it("cuts a long left-out line to its beginning, ending in an ellipsis, and keeps the whole for the page", () => {
    const row = sourceState(source(run(8, "ok", null)), long, status(8, "ok"), NOW);
    expect(row.text.length).toBeLessThan(260);
    expect(row.text.startsWith("Synced 3 min ago, could not read queue/0/xxx")).toBe(true);
    expect(row.text.endsWith("…")).toBe(true);
    expect(row.said).toBe(LONG);
  });

  it("cuts it on the bar too, whose title carries the reading's text", () => {
    const [bar] = sourceReadings([source(run(8, "ok", null))], [long], [status(8, "ok")], NOW);
    expect(bar!.text.length).toBeLessThan(260);
    expect(bar!.text.startsWith("Orchestra synced 3 min ago, could not read queue/0/xxx")).toBe(true);
    expect(bar!.text.endsWith("…")).toBe(true);
  });

  it("cuts at a word where one is near, so no word is left half", () => {
    const words: CredentialHealth = { ...leftOut, detail: Array.from({ length: 200 }, (_, i) => `entry${i}`).join(" ") };
    const row = sourceState(source(run(8, "ok", null)), words, status(8, "ok"), NOW);
    expect(row.text).toMatch(/ entry\d+…$/);
    const last = /entry(\d+)…$/.exec(row.text)![1]!;
    expect(words.detail!.split(" ")).toContain(`entry${last}`);
  });

  it("cuts the reason a source did not answer the same way", () => {
    const row = sourceState(source(run(8, "ok", null)), null, status(8, "ok"), NOW, LONG);
    expect(row.text.length).toBeLessThan(260);
    expect(row.text.startsWith("Did not answer: could not read")).toBe(true);
    expect(row.text.endsWith("…")).toBe(true);
    expect(row.said).toBeUndefined();
  });

  it("keeps a failed run's long reason off the row and the bar", () => {
    const row = sourceState(source(run(7, "error", LONG)), long, status(7, "error"), NOW);
    expect(row.text).toBe("Failed 3 min ago");
    expect(row.said).toBeUndefined();
    const [bar] = sourceReadings([source(run(7, "error", LONG))], [long], [status(7, "error")], NOW);
    expect(bar!.text).toBe("Orchestra failed 3 min ago");
  });

  it("leaves a short line as it was", () => {
    const row = sourceState(source(run(8, "ok", null)), leftOut, status(8, "ok"), NOW);
    expect(row.text).toBe("Synced 3 min ago, 1 message left out");
    expect(row.said).toBe("1 message left out");
    expect(sourceState(source(run(8, "ok", null)), null, status(8, "ok"), NOW).said).toBeUndefined();
  });
});
