/** The marks a person's runs carry (`runs-read.svelte.ts`, ux18, ADR-0063): one store for the window, every mark drawn at once. */
import { beforeEach, expect, test, vi } from "vitest";

import type { BubbleCounts, MarkScope, RunCounts, RunMarks, RunRow } from "../../ipc/entity";
import { reset as resetToasts, toasts } from "../../shell/toasts.svelte";
import { noCounts } from "./builds";
import { RunsRead, type RunsReadPorts } from "./runs-read.svelte";

/** `run_counts`' answer over `by`, each pipeline's counts. */
function countsOf(by: Record<string, Partial<BubbleCounts>>, extra: Partial<RunCounts> = {}): RunCounts {
  const pipelines = Object.entries(by).map(([pipeline, counts]) => ({ pipeline, counts: { ...noCounts(), ...counts } }));
  const total = noCounts();
  for (const { counts } of pipelines) for (const key of Object.keys(total) as (keyof BubbleCounts)[]) total[key] += counts[key];
  return { pipelines, total, visiting: false, fresh: [], ...extra };
}

function failed(id: string, extra: Partial<RunRow> = {}): Pick<RunRow, "entity_id" | "started" | "finished" | "state"> {
  return { entity_id: id, started: "2026-08-22T10:00:00Z", finished: "2026-08-22T10:04:00Z", state: { text: "FAILURE", tone: "err" }, ...extra };
}

/** Marks that read their runs, none taken while running. */
const reading = (read: string[]): RunMarks => ({ read, while_running: [] });

function store(ports: Partial<RunsReadPorts> = {}): RunsRead {
  const runs = new RunsRead();
  runs.settleMs = 0;
  runs.ports = {
    read: vi.fn(async () => reading([])),
    mark: vi.fn(async (scope: MarkScope) => reading(scope.runs)),
    unmark: vi.fn(async (ids: string[]) => ids),
    open: vi.fn(async () => true),
    counts: vi.fn(async () => countsOf({})),
    moveSeen: vi.fn(async () => null),
    putBackSeen: vi.fn(async () => true),
    inFront: vi.fn(async () => true),
    ...ports,
  };
  return runs;
}

beforeEach(() => resetToasts());

test("a mark whose write fails is put back and said", async () => {
  const runs = store({ mark: vi.fn(async () => Promise.reject({ code: "internal", message: "down", source_id: null })) });
  await runs.markRead(["teamcity:build:8"]);
  expect(runs.unread(failed("teamcity:build:8"))).toBe(true);
  expect(toasts.items.map((t) => t.text)).toEqual(["Could not mark 1 run as read: down"]);
});

test("a mark the backend did not write over keeps the mark taken while the run ran", async () => {
  // Marked while it ran and still running: the backend writes nothing over it (`MARK_READ`'s `where not reads!`).
  const runs = store({ read: vi.fn(async () => ({ read: [], while_running: ["teamcity:build:9"] })), mark: vi.fn(async () => reading([])) });
  await runs.load();
  await runs.markRead(["teamcity:build:9"]);
  expect(runs.read?.has("teamcity:build:9"), "not read: it fails unread").toBe(false);
  expect(runs.whileRunning.has("teamcity:build:9")).toBe(true);
  await runs.markAll({ runs: ["teamcity:build:9"], pipelines: [] });
  expect(runs.read?.has("teamcity:build:9")).toBe(false);
  expect(runs.whileRunning.has("teamcity:build:9")).toBe(true);
});
