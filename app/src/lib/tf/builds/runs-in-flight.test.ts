// Which runs in flight a page shows: the newest five queued or running ones, and never a row queued here that the backend has not read back.
import { afterEach, expect, test, vi } from "vitest";

import type { RunRow } from "../../ipc/entity";
import { forgetEchoes } from "../queued.svelte";
import { inFlight, phase, runsInFlight } from "./runs-in-flight";
import { queuedRunRows } from "./pipeline";

afterEach(() => {
  vi.useRealTimers();
  forgetEchoes();
});

function run(no: number, started: string | null, finished: string | null): RunRow {
  return {
    entity_id: `tc:build:${no}`,
    number: String(no),
    state: null,
    branch: "main",
    started,
    finished,
    duration_seconds: null,
    updated_at: started,
    web_url: null,
    trigger: "person",
    started_by: null,
    started_by_me: false,
    revision: null,
    commit_id: null,
    agent: null,
    current_step: null,
    tests: null,
  };
}

test("the runs in flight are the newest five queued or running ones, never a row queued here and not read back", () => {
  const echo = queuedRunRows([{ write: 3, kind: "run", text: "", base: null, state: "queued", surface: null, source: null }], null)[0]!;
  const rows = [echo, ...[9, 8, 7, 6, 5, 4].map((no) => run(no, no % 2 ? "2026-11-25T10:00:00Z" : null, null)), run(3, "a", "b")];
  expect(inFlight(echo)).toBe(false);
  expect(runsInFlight(rows)).toEqual(["tc:build:9", "tc:build:8", "tc:build:7", "tc:build:6", "tc:build:5"]);
  expect(runsInFlight(null)).toEqual([]);
  expect([phase(null), phase(run(1, null, null)), phase(run(1, "a", null)), phase(run(1, "a", "b"))]).toEqual(["none", "queued", "running", "finished"]);
});
