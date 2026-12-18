/** The syncs under way, read once for the window (#3004): joined as `sync:state` says one started, let go at its end. */
import { expect, test } from "vitest";

import type { SyncProgress } from "../ipc/sources";
import { createSyncRuns, runWords, walkOfAll, type JoinRun } from "./sync-runs.svelte";

const row = (source_id: string, running: boolean, run_id: number | null, last_finished_at: string | null = "2026-12-16T11:00:00Z") => ({ source_id, running, run_id, last_finished_at });
const message = (more: Partial<SyncProgress>): SyncProgress => ({ run_id: 7, source_id: "yard", phase: "fetching", items: 0, elapsed_ms: 0, message: null, ...more });

/** A reader over a join the test speaks through: each join's source, and what it said it to. */
function reader(answer: () => Promise<number | null> = () => Promise.resolve(7)) {
  const joins: { source: string; say: (message: SyncProgress) => void; stop: AbortSignal }[] = [];
  const join: JoinRun = (source, say, stop) => {
    joins.push({ source, say, stop });
    return answer();
  };
  let at = 0;
  return { joins, runs: createSyncRuns(join, () => at), tick: (ms: number) => (at += ms) };
}

test("a run that starts is joined once, and its counts are read until its end", () => {
  const { joins, runs } = reader();
  expect(runs.of("yard")).toBeUndefined();

  runs.heard(row("yard", true, 7));
  // The same run told again joins nothing.
  runs.heard(row("yard", true, 7));
  expect(joins.map((one) => one.source)).toEqual(["yard"]);
  expect(runs.of("yard")).toMatchObject({ run: 7, first: false, said: null });

  joins[0]!.say(message({ items: 1240, elapsed_ms: 83_000, walked: 120, of: 300, unit: "repositories" }));
  expect(runWords(runs.of("yard")!)).toBe("120 of 300 repositories · 1,240 items · 1m 23s");
  // A message with no walk keeps the last one.
  joins[0]!.say(message({ items: 1300, elapsed_ms: 84_000 }));
  expect(runWords(runs.of("yard")!)).toBe("120 of 300 repositories · 1,300 items · 1m 24s");

  runs.heard(row("yard", false, 7));
  expect(runs.of("yard")).toBeUndefined();
  expect(joins[0]!.stop.aborted).toBe(true);
  // What the channel still owes lands nowhere.
  joins[0]!.say(message({ items: 9999 }));
  expect(runs.of("yard")).toBeUndefined();
});

test("the channel's own ending lets the run go, before sync:state says so", () => {
  const { joins, runs } = reader();
  runs.heard(row("yard", true, 7));
  joins[0]!.say(message({ phase: "finished" }));
  expect(runs.of("yard")).toBeUndefined();
});

test("a newer run takes the older one's place, and the older one's end does not end it", () => {
  const { joins, runs } = reader();
  runs.heard(row("yard", true, 7));
  runs.heard(row("yard", true, 8));
  expect(joins).toHaveLength(2);
  expect(joins[0]!.stop.aborted).toBe(true);

  runs.heard(row("yard", false, 7));
  expect(runs.of("yard")?.run).toBe(8);
  runs.heard(row("yard", false, 8));
  expect(runs.of("yard")).toBeUndefined();
});

test("a source that never finished a sync is on its first, and a run it can't join still shows until its end", async () => {
  const { runs, tick } = reader(() => Promise.reject(new Error("the engine is starting")));
  tick(50);
  runs.heard(row("yard", true, 7, null));
  await Promise.resolve();
  expect(runs.of("yard")).toMatchObject({ first: true, since: 50, said: null });
  expect(runWords(runs.of("yard")!)).toBeNull();
  runs.heard(row("yard", false, 7));
  expect(runs.of("yard")).toBeUndefined();
});

test("a run that ended before it could be joined is let go", async () => {
  const { runs } = reader(() => Promise.resolve(null));
  runs.heard(row("yard", true, 7));
  expect(runs.of("yard")).toBeDefined();
  await Promise.resolve();
  expect(runs.of("yard")).toBeUndefined();
});

test("two sources at once are two runs, and one bar for the sum of their walks", () => {
  const { joins, runs } = reader();
  runs.heard(row("yard", true, 7));
  runs.heard(row("quay", true, 8));
  const both = () => [runs.of("yard")!, runs.of("quay")!];

  joins[0]!.say(message({ walked: 10, of: 40, unit: "lanes" }));
  // One of them has no total yet, so neither has the sum.
  expect(walkOfAll(both())).toEqual({ done: null, total: null });
  joins[1]!.say(message({ walked: 5, of: 20, unit: "projects" }));
  expect(walkOfAll(both())).toEqual({ done: 15, total: 60 });
  expect(walkOfAll([runs.of("yard")!])).toEqual({ done: 10, total: 40 });
  expect(walkOfAll([])).toEqual({ done: null, total: null });
});
