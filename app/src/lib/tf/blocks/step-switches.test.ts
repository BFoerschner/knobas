import { describe, expect, it } from "vitest";
import type { ValueColumn } from "../../ipc/entity";
import { clockWords, stepRows, walk } from "./step-by-step";

describe("Step by step's switches (#2944)", () => {
  it("Clock times says when a step began on the clock, to the millisecond, in the reader's zone", () => {
    // Tests run in Europe/Berlin (`vite.config.ts`): 11:59:40.5 UTC is 12:59:40.500 there.
    expect(clockWords(Date.parse("2026-12-01T11:59:40.5Z"))).toBe("12:59:40.500");
    expect(clockWords(Date.parse("2026-12-01T23:00:00.007Z"))).toBe("00:00:00.007");
  });

  it("with every step open, J and K walk every row drawn: each loop's passes after it", () => {
    const columns: ValueColumn[] = [
      { label: "Pick", tone: "ok", first: 0, last: 1 },
      { label: "Weigh", tone: "ok", first: 2, last: 5, passes: [{ label: "box 1", tone: "ok", first: 2, last: 3 }, { label: "box 2", tone: "ok", first: 4, last: 5 }] },
      { label: "Sail", tone: "ok", first: 6, last: 7 },
    ];
    const rows = stepRows({ columns });
    const path: string[] = [];
    for (let at: string | null = null; ; ) {
      const next = walk(rows, at, 1, undefined, true);
      if (next === null) break;
      path.push((at = next.key));
    }
    expect(path).toEqual(["0", "2", "2/2", "2/4", "6"]);
    expect(walk(rows, "6", -1, undefined, true)?.key).toBe("2/4");
    expect(walk(rows, "6", -1, undefined)?.key, "folded, K from the step after a loop opens the loop").toBe("2");
  });

  it("J and K step over a row not drawn: a pass of a loop closed, a row Only problems hides, also from one", () => {
    const columns: ValueColumn[] = [
      { label: "Pick", tone: "ok", first: 0, last: 1 },
      { label: "Weigh", tone: "warn", first: 2, last: 5, passes: [{ label: "box 1", tone: "ok", first: 2, last: 3 }, { label: "box 2", tone: "warn", first: 4, last: 5 }] },
      { label: "Sail", tone: "err", first: 6, last: 7 },
    ];
    const rows = stepRows({ columns });
    // Every step open, the loop closed: its passes aren't drawn.
    const loopClosed = (row: { pass: unknown }, loop: { key: string }) => row.pass === null || loop.key !== "2";
    expect(walk(rows, "2", 1, undefined, true, loopClosed)?.key).toBe("6");
    expect(walk(rows, "6", -1, undefined, true, loopClosed)?.key).toBe("2");
    // Only problems: Pick and box 1 hidden. From the hidden Pick, J still moves on.
    const problems = (row: { column: ValueColumn }) => row.column.tone !== "ok";
    expect(walk(rows, "0", 1, undefined, true, problems)?.key, "from a hidden row").toBe("2");
    expect(walk(rows, "2", 1, undefined, true, problems)?.key, "over box 1").toBe("2/4");
    expect(walk(rows, null, 1, undefined, true, problems)?.key, "none open: the first drawn").toBe("2");
    expect(walk(rows, "2", -1, undefined, true, problems), "nothing drawn before").toBeNull();
  });
});
