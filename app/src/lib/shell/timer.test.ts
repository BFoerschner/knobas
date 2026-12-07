/**
 * The two timer rules with content in them: what may be a target, and what the
 * elapsed reading says (issue #278).
 *
 * Pure, so they are driven without a bridge, a clock or a mounted component —
 * `timer.svelte.ts` owns the state and `TimerPicker.svelte` owns the drawing,
 * and both read these.
 */
import { expect, test } from "vitest";

import { elapsedReading } from "./timer";

test("the elapsed reading counts up, and grows an hours field only when there is one", () => {
  const started = "2026-09-03T09:00:00Z";
  const at = (iso: string) => elapsedReading(started, new Date(iso));

  expect(at("2026-09-03T09:00:00Z")).toBe("0:00");
  expect(at("2026-09-03T09:00:07Z")).toBe("0:07");
  expect(at("2026-09-03T09:45:12Z")).toBe("45:12");
  // The boundary, from both sides: 59:59 is still minutes, 1:00:00 is hours.
  expect(at("2026-09-03T09:59:59Z")).toBe("59:59");
  expect(at("2026-09-03T10:00:00Z")).toBe("1:00:00");
  // ...and the seconds keep moving past the hour, which is the difference from
  // the sync countdown: this is the value story 16 asks to read as live.
  expect(at("2026-09-03T12:20:07Z")).toBe("3:20:07");
});

/**
 * A start in the future reads `0:00`, never a negative.
 *
 * `started_at` is the database's clock and `now` is the webview's; they
 * disagree by fractions of a second routinely, and `-0:01` is a fact about two
 * clocks that looks like a bug in knobas. The same decision `time.ts`'s `ago`
 * makes.
 */
test("a start in the future reads zero rather than a negative", () => {
  expect(elapsedReading("2026-09-03T09:00:05Z", new Date("2026-09-03T09:00:00Z"))).toBe("0:00");
});
