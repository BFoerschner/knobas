import { expect, test } from "vitest";

import type { MonitorSample } from "../ipc/assets";
import { BAR_BUCKETS, BAR_WINDOW_MS, bar } from "./monitors";

/** Half an hour: the width of one bucket, and the unit these fixtures place. */
const BUCKET_MS = BAR_WINDOW_MS / BAR_BUCKETS;

/** The instant every fixture below is placed relative to. */
const NOW = Date.parse("2026-09-07T12:00:00Z");

/** A sample `minutes` before {@link NOW}. */
function at(minutes: number, state: string | null): MonitorSample {
  return { taken_at: new Date(NOW - minutes * 60_000).toISOString(), state };
}

/**
 * **The worst state in a bucket is the bucket's**, because a half hour holding
 * one `down` among twenty-nine `up`s is a half hour something was down — and a
 * bar that averaged it away would be a bar that never shows an outage shorter
 * than thirty minutes, which is most of them.
 */
test("a bucket reads as the worst thing that happened in it", () => {
  const half = BUCKET_MS / 60_000;
  const inLast = (offset: number, state: string | null) => at(half - offset, state);
  expect(bar([inLast(1, "up"), inLast(2, "down"), inLast(3, "up")], NOW).at(-1)?.state).toBe(
    "down",
  );
  expect(bar([inLast(1, "up"), inLast(2, "warn")], NOW).at(-1)?.state).toBe("warn");
  expect(bar([inLast(1, "up"), inLast(2, "pending")], NOW).at(-1)?.state).toBe("pending");
  expect(bar([inLast(1, "up"), inLast(2, "maintenance")], NOW).at(-1)?.state).toBe("maintenance");
  expect(bar([inLast(1, "warn"), inLast(2, "down")], NOW).at(-1)?.state).toBe("down");
});

/**
 * A poll whose state did not resolve is a gap and never a reading — the
 * failure direction `knobas_sync::samples` writes null for. Beside a real
 * reading in the same half hour, the reading wins: something was read.
 */
test("a sample with no state is a gap, and does not erase a reading beside it", () => {
  const half = BUCKET_MS / 60_000;
  expect(bar([at(half - 1, null)], NOW).at(-1)?.state).toBeNull();
  expect(bar([at(half - 1, null), at(half - 2, "up")], NOW).at(-1)?.state).toBe("up");
});

/**
 * A sample older than the window draws nothing. The backend already bounds the
 * list to a day on its own clock, so this is the reader's clock disagreeing by
 * however long the tab has been open — and an off-by-one that wrapped it to
 * the newest bucket would put yesterday's outage at the right-hand end.
 */
test("a sample older than the window is drawn nowhere at all", () => {
  const drawn = bar([at(25 * 60, "down"), at(10, "up")], NOW);
  expect(drawn.filter((bucket) => bucket.state !== null)).toHaveLength(1);
  expect(drawn.at(-1)?.state).toBe("up");
});
